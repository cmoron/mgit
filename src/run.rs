use std::io::Read;
use std::path::Path;
use std::process::Command;

use portable_pty::{native_pty_system, CommandBuilder, PtySize};

/// Résultat de l'exécution d'une commande dans un repo.
///
/// `output` est le flux combiné. En mode pipe, c'est stdout suivi de stderr ; en
/// mode PTY, les deux sont déjà entrelacés par le terminal.
#[derive(Debug, Clone)]
pub struct RunResult {
    pub output: Vec<u8>,
    /// Code de sortie (`None` si tué par un signal).
    pub code: Option<i32>,
    /// Renseigné si le process n'a pas pu démarrer.
    pub spawn_error: Option<String>,
}

impl RunResult {
    #[must_use]
    pub fn success(&self) -> bool {
        self.spawn_error.is_none() && self.code == Some(0)
    }

    fn spawn_failed(msg: String) -> Self {
        Self {
            output: Vec::new(),
            code: None,
            spawn_error: Some(msg),
        }
    }
}

/// Options d'exécution d'une commande.
#[derive(Debug, Clone, Copy)]
pub struct RunOpts {
    /// Exécuter via le shell interactif de l'utilisateur (résout les alias).
    pub shell: bool,
    /// Attacher l'enfant à un pseudo-terminal : les outils voient un terminal,
    /// donc gardent leurs couleurs, et le shell interactif tourne proprement.
    pub pty: bool,
}

/// Exécute `argv` dans le répertoire `repo` selon `opts`.
#[must_use]
pub fn run_in(repo: &Path, argv: &[String], opts: RunOpts) -> RunResult {
    if argv.is_empty() {
        return RunResult::spawn_failed("commande vide".to_string());
    }
    let (program, cmd_args) = build_command(argv, opts.shell);
    if opts.pty {
        run_pty(repo, &program, &cmd_args)
    } else {
        run_piped(repo, &program, &cmd_args)
    }
}

/// Indique si une commande « nue » (sans `/`) est résolvable via le `PATH`.
///
/// Sert à détecter, avant de fan-out sur tous les repos, une commande introuvable
/// qui échouerait à l'identique partout (typiquement un alias shell).
#[must_use]
pub fn in_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

/// Construit `(programme, args)` à exécuter.
///
/// En mode shell, on passe par `$SHELL -ic "<commande>"` : `-i` charge les alias
/// et fonctions interactifs, `-c` exécute la commande.
fn build_command(argv: &[String], shell: bool) -> (String, Vec<String>) {
    if shell {
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        (sh, vec!["-ic".to_string(), argv.join(" ")])
    } else {
        (argv[0].clone(), argv[1..].to_vec())
    }
}

fn run_piped(repo: &Path, program: &str, args: &[String]) -> RunResult {
    match Command::new(program).args(args).current_dir(repo).output() {
        Ok(out) => {
            let mut output = out.stdout;
            output.extend_from_slice(&out.stderr);
            RunResult {
                output,
                code: out.status.code(),
                spawn_error: None,
            }
        }
        Err(err) => RunResult::spawn_failed(err.to_string()),
    }
}

fn run_pty(repo: &Path, program: &str, args: &[String]) -> RunResult {
    match run_pty_inner(repo, program, args) {
        Ok(res) => res,
        Err(err) => RunResult::spawn_failed(err.to_string()),
    }
}

fn run_pty_inner(repo: &Path, program: &str, args: &[String]) -> anyhow::Result<RunResult> {
    let pty = native_pty_system().openpty(PtySize {
        rows: 24,
        cols: 80,
        pixel_width: 0,
        pixel_height: 0,
    })?;

    let mut cmd = CommandBuilder::new(program);
    cmd.args(args);
    cmd.cwd(repo);
    // Un pagineur interactif (git log → less) bloquerait la capture et
    // attendrait une saisie. On le neutralise ; la couleur, elle, passe par le
    // PTY (les outils détectent un vrai terminal).
    cmd.env("GIT_PAGER", "cat");
    cmd.env("PAGER", "cat");

    // Message concis : portable-pty dumperait tout le PATH en cas d'introuvable.
    let mut child = pty
        .slave
        .spawn_command(cmd)
        .map_err(|_| anyhow::anyhow!("impossible de lancer « {program} »"))?;
    // Fermer le slave côté parent : la lecture verra EOF quand l'enfant se
    // termine (sinon `read_to_end` bloquerait indéfiniment).
    drop(pty.slave);

    let mut reader = pty.master.try_clone_reader()?;
    let mut output = Vec::new();
    reader.read_to_end(&mut output)?;
    let status = child.wait()?;
    drop(pty.master);

    Ok(RunResult {
        output,
        code: Some(i32::try_from(status.exit_code()).unwrap_or(-1)),
        spawn_error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIPED: RunOpts = RunOpts {
        shell: false,
        pty: false,
    };

    #[test]
    fn success_on_true() {
        let res = run_in(Path::new("."), &["true".to_string()], PIPED);
        assert!(res.success());
        assert_eq!(res.code, Some(0));
    }

    #[test]
    fn failure_on_false() {
        let res = run_in(Path::new("."), &["false".to_string()], PIPED);
        assert!(!res.success());
        assert_eq!(res.code, Some(1));
    }

    #[test]
    fn captures_output() {
        let res = run_in(
            Path::new("."),
            &["echo".to_string(), "hello".to_string()],
            PIPED,
        );
        assert!(res.success());
        assert_eq!(res.output, b"hello\n");
    }

    #[test]
    fn spawn_error_on_missing_binary() {
        let res = run_in(
            Path::new("."),
            &["mgit-no-such-binary-xyz".to_string()],
            PIPED,
        );
        assert!(!res.success());
        assert!(res.spawn_error.is_some());
    }

    #[test]
    fn empty_argv_is_an_error() {
        let res = run_in(Path::new("."), &[], PIPED);
        assert!(!res.success());
        assert!(res.spawn_error.is_some());
    }

    #[test]
    fn in_path_resolves_known_and_unknown() {
        assert!(in_path("sh"));
        assert!(!in_path("mgit-no-such-binary-xyz"));
    }

    #[test]
    fn build_command_passthrough() {
        let (program, args) = build_command(&["git".to_string(), "log".to_string()], false);
        assert_eq!(program, "git");
        assert_eq!(args, vec!["log".to_string()]);
    }

    #[test]
    fn build_command_shell_wraps_with_interactive_c() {
        let (_program, args) = build_command(&["ll".to_string()], true);
        assert_eq!(args, vec!["-ic".to_string(), "ll".to_string()]);
    }

    #[test]
    fn build_command_shell_joins_argv() {
        let (_program, args) = build_command(&["git".to_string(), "tree".to_string()], true);
        assert_eq!(args, vec!["-ic".to_string(), "git tree".to_string()]);
    }
}
