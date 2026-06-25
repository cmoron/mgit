use std::fmt::Write as _;
use std::io::{self, IsTerminal, Write};

use crate::run::RunResult;
use crate::status::{Branch, RepoStatus};

/// Couleurs ANSI, neutralisées quand la sortie n'est pas un terminal.
struct Style {
    tty: bool,
}

impl Style {
    fn new() -> Self {
        Self {
            tty: io::stdout().is_terminal(),
        }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.tty {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn green(&self, t: &str) -> String {
        self.paint("32", t)
    }
    fn red(&self, t: &str) -> String {
        self.paint("31", t)
    }
    fn yellow(&self, t: &str) -> String {
        self.paint("33", t)
    }
    fn dim(&self, t: &str) -> String {
        self.paint("2", t)
    }
}

fn branch_label(branch: &Branch) -> String {
    match branch {
        Branch::Named(name) => name.clone(),
        Branch::Detached(sha) => format!("({sha})"),
        Branch::Unknown => "?".to_string(),
    }
}

/// Affiche le tableau `status`, trié. Si `show_all` est faux, masque les repos
/// clean (ne garde que les sales et ceux en erreur).
pub fn print_status(rows: &[(String, RepoStatus)], show_all: bool) {
    let shown: Vec<&(String, RepoStatus)> = rows
        .iter()
        .filter(|(_, s)| show_all || s.dirty || s.error.is_some())
        .collect();

    let style = Style::new();
    let name_w = shown
        .iter()
        .map(|(n, _)| n.chars().count())
        .max()
        .unwrap_or(0);
    let branch_w = shown
        .iter()
        .map(|(_, s)| branch_label(&s.branch).chars().count())
        .max()
        .unwrap_or(0);

    let mut out = io::stdout().lock();
    for (name, status) in &shown {
        if let Some(err) = &status.error {
            let _ = writeln!(
                out,
                "  {name:<name_w$}  {}  {}",
                pad(&style.red("!"), branch_w),
                style.dim(err),
            );
            continue;
        }

        let branch = branch_label(&status.branch);
        let dirty = if status.dirty {
            style.red(&format!("✗ {}", status.changes))
        } else {
            style.green("✓")
        };
        let _ = writeln!(
            out,
            "  {name:<name_w$}  {branch:<branch_w$}  {dirty}  {}",
            ahead_behind_label(status, &style),
        );
    }

    let total = rows.len();
    let dirty = rows.iter().filter(|(_, s)| s.dirty).count();
    let errored = rows.iter().filter(|(_, s)| s.error.is_some()).count();
    let hidden = total - shown.len();

    let mut footer = format!("{total} repos, {dirty} dirty");
    if errored > 0 {
        let _ = write!(footer, ", {errored} en erreur");
    }
    if hidden > 0 {
        let _ = write!(footer, " · {hidden} clean masqués");
    }
    let _ = writeln!(out, "{}", style.dim(&footer));
}

fn ahead_behind_label(status: &RepoStatus, style: &Style) -> String {
    let a = status
        .ahead
        .map_or_else(|| "-".to_string(), |n| n.to_string());
    let b = status
        .behind
        .map_or_else(|| "-".to_string(), |n| n.to_string());
    if status.ahead == Some(0) && status.behind == Some(0) {
        return style.dim("↑0 ↓0");
    }
    style.yellow(&format!("↑{a} ↓{b}"))
}

/// Pad qui ignore les codes ANSI (longueur visible approximée par le texte brut
/// quand il n'y a pas de couleur). Utilisé seulement pour la colonne erreur.
fn pad(s: &str, width: usize) -> String {
    let visible = s.chars().count();
    if visible >= width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(width - visible))
    }
}

/// Affiche les sorties de `run`, groupées par repo (déjà triées par l'appelant).
pub fn print_run(rows: &[(String, RunResult)]) {
    let style = Style::new();
    let mut out = io::stdout().lock();

    for (i, (name, res)) in rows.iter().enumerate() {
        if i > 0 {
            let _ = writeln!(out);
        }
        let header = if let Some(err) = &res.spawn_error {
            format!("=== {name} ({}) ===", style.red(&format!("échec: {err}")))
        } else if res.success() {
            format!("=== {} ===", style.green(name))
        } else {
            let code = res
                .code
                .map_or_else(|| "signal".to_string(), |c| format!("exit {c}"));
            format!("=== {} ({}) ===", name, style.red(&code))
        };
        let _ = writeln!(out, "{header}");
        let _ = out.write_all(&res.output);
    }
}
