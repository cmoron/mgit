mod cli;
mod discovery;
mod output;
mod run;
mod status;

use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use rayon::prelude::*;

use cli::{Cli, Command};

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run_app(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("mgit: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run_app(cli: Cli) -> Result<ExitCode> {
    let root = match cli.dir {
        Some(dir) => dir,
        None => std::env::current_dir().context("lecture du répertoire courant")?,
    };
    let root = root
        .canonicalize()
        .with_context(|| format!("racine introuvable : {}", root.display()))?;

    if let Some(jobs) = cli.jobs {
        rayon::ThreadPoolBuilder::new()
            .num_threads(jobs)
            .build_global()
            .context("configuration du pool de threads")?;
    }

    let repos = discovery::find_repos(&root, cli.nested);
    if repos.is_empty() {
        eprintln!("mgit: aucun repo git trouvé sous {}", root.display());
        return Ok(ExitCode::FAILURE);
    }

    match cli.command {
        Command::Status { dirty } => {
            let mut rows: Vec<(String, status::RepoStatus)> = repos
                .par_iter()
                .map(|path| (rel_name(&root, path), status::repo_status(path)))
                .collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            output::print_status(&rows, !dirty);
            Ok(ExitCode::SUCCESS)
        }
        Command::Run { shell, argv } => {
            // Une commande « nue » introuvable dans le PATH échouerait à
            // l'identique dans tous les repos : on le dit une fois, avec le
            // rappel `-s` (cas typique d'un alias shell), au lieu de spammer.
            if !shell {
                if let Some(prog) = argv.first() {
                    if !prog.contains('/') && !run::in_path(prog) {
                        eprintln!("mgit: commande introuvable : {prog}");
                        eprintln!(
                            "      alias shell ? réessaie : mgit run -s {}",
                            argv.join(" ")
                        );
                        return Ok(ExitCode::FAILURE);
                    }
                }
            }

            // PTY seulement si notre propre sortie est un terminal : en pipe
            // (scripts), on garde une sortie propre sans couleurs.
            let opts = run::RunOpts {
                shell,
                pty: std::io::stdout().is_terminal(),
            };
            let mut rows: Vec<(String, run::RunResult)> = repos
                .par_iter()
                .map(|path| (rel_name(&root, path), run::run_in(path, &argv, opts)))
                .collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            let any_failure = rows.iter().any(|(_, res)| !res.success());
            output::print_run(&rows);
            Ok(if any_failure {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }
    }
}

/// Chemin du repo relatif à la racine, pour l'affichage. La racine elle-même
/// (cas d'un repo unique) s'affiche `.`.
fn rel_name(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}
