use std::path::Path;

use gix::bstr::ByteSlice;

/// État synthétique d'un repo, prêt à afficher.
#[derive(Debug, Clone)]
pub struct RepoStatus {
    pub branch: Branch,
    pub dirty: bool,
    pub changes: usize,
    /// Commits d'avance / de retard sur l'upstream. `None` si indéterminé
    /// (pas d'upstream, ou calcul indisponible) — affiché `-`.
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
    /// Renseigné si le repo n'a pas pu être lu ; les autres champs sont alors
    /// neutres.
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Branch {
    Named(String),
    /// HEAD détaché : short SHA.
    Detached(String),
    Unknown,
}

/// Calcule l'état d'un repo. Ne panique jamais : toute erreur d'ouverture/lecture
/// est capturée dans `RepoStatus::error`.
#[must_use]
pub fn repo_status(path: &Path) -> RepoStatus {
    match compute(path) {
        Ok(status) => status,
        Err(err) => RepoStatus {
            branch: Branch::Unknown,
            dirty: false,
            changes: 0,
            ahead: None,
            behind: None,
            error: Some(err),
        },
    }
}

fn compute(path: &Path) -> Result<RepoStatus, String> {
    let repo = gix::open(path).map_err(|e| e.to_string())?;
    let branch = branch_of(&repo);
    let changes = count_changes(&repo)?;
    let (ahead, behind) = match ahead_behind(&repo) {
        Some((a, b)) => (Some(a), Some(b)),
        None => (None, None),
    };
    Ok(RepoStatus {
        branch,
        dirty: changes > 0,
        changes,
        ahead,
        behind,
        error: None,
    })
}

fn branch_of(repo: &gix::Repository) -> Branch {
    match repo.head_name() {
        Ok(Some(name)) => Branch::Named(name.shorten().to_str_lossy().into_owned()),
        Ok(None) => match repo.head_id() {
            Ok(id) => Branch::Detached(id.to_hex_with_len(7).to_string()),
            Err(_) => Branch::Unknown,
        },
        Err(_) => Branch::Unknown,
    }
}

/// Compte les changements (staged + non-staged + untracked), à la `git status`.
fn count_changes(repo: &gix::Repository) -> Result<usize, String> {
    let platform = repo
        .status(gix::progress::Discard)
        .map_err(|e| e.to_string())?;
    let iter = platform
        .into_iter(None::<gix::bstr::BString>)
        .map_err(|e| e.to_string())?;

    let mut changes = 0usize;
    for item in iter {
        match item {
            Ok(_) => changes += 1,
            // Souci en cours d'itération : on garde le compte partiel plutôt que
            // d'échouer tout le repo.
            Err(_) => break,
        }
    }
    Ok(changes)
}

/// Avance/retard sur l'upstream de la branche courante. Best-effort : renvoie
/// `None` dès qu'un maillon manque (HEAD détaché, pas d'upstream, ref absente…).
fn ahead_behind(repo: &gix::Repository) -> Option<(usize, usize)> {
    let head_name = repo.head_name().ok().flatten()?;
    let upstream = repo
        .branch_remote_tracking_ref_name(head_name.as_ref(), gix::remote::Direction::Fetch)?
        .ok()?;
    let upstream_id = repo
        .find_reference(upstream.as_ref())
        .ok()?
        .into_fully_peeled_id()
        .ok()?
        .detach();
    let local_id = repo.head_id().ok()?.detach();

    if local_id == upstream_id {
        return Some((0, 0));
    }
    let ahead = count_walk(repo, local_id, upstream_id);
    let behind = count_walk(repo, upstream_id, local_id);
    Some((ahead, behind))
}

/// Nombre de commits accessibles depuis `from` mais pas depuis `hide`
/// (équivalent `git rev-list --count hide..from`).
fn count_walk(repo: &gix::Repository, from: gix::ObjectId, hide: gix::ObjectId) -> usize {
    repo.rev_walk(Some(from))
        .with_hidden(Some(hide))
        .all()
        .map_or(0, |walk| walk.flatten().count())
}
