use std::path::{Path, PathBuf};

/// Découvre les repos git sous `root`.
///
/// Un repo est un répertoire contenant une entrée `.git` (dossier pour un repo
/// standard, fichier pour un worktree ou un submodule).
///
/// Par défaut on s'arrête au premier `.git` rencontré : un repo trouvé n'est pas
/// re-fouillé. Avec `nested`, on continue de descendre pour trouver les
/// submodules et les repos imbriqués.
///
/// Les répertoires cachés (commençant par `.`, dont `.git`) ne sont jamais
/// explorés, et les liens symboliques ne sont pas suivis (évite les cycles).
#[must_use]
pub fn find_repos(root: &Path, nested: bool) -> Vec<PathBuf> {
    let mut repos = Vec::new();
    visit(root, nested, &mut repos);
    repos
}

fn visit(dir: &Path, nested: bool, out: &mut Vec<PathBuf>) {
    if dir.join(".git").exists() {
        out.push(dir.to_path_buf());
        if !nested {
            return;
        }
    }

    // Répertoire illisible (droits, course) : on l'ignore et on continue
    // ailleurs plutôt que de tout interrompre.
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        // `file_type()` ne suit pas les symlinks : un lien vers un dossier a
        // `is_dir() == false`, donc il est ignoré et aucun cycle n'est possible.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let path = entry.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.starts_with('.'))
        {
            continue;
        }
        visit(&path, nested, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Crée un faux repo (dossier `.git`) à `path`.
    fn make_repo(path: &Path) {
        fs::create_dir_all(path.join(".git")).unwrap();
    }

    fn sorted(mut v: Vec<PathBuf>) -> Vec<PathBuf> {
        v.sort();
        v
    }

    #[test]
    fn finds_repos_at_various_depths() {
        let tmp = tempdir();
        make_repo(&tmp.join("a"));
        make_repo(&tmp.join("nested/b"));
        fs::create_dir_all(tmp.join("plain/dir")).unwrap();

        let found = sorted(find_repos(&tmp, false));
        assert_eq!(found, vec![tmp.join("a"), tmp.join("nested/b")]);
    }

    #[test]
    fn prunes_inside_repos_by_default() {
        let tmp = tempdir();
        make_repo(&tmp.join("outer"));
        make_repo(&tmp.join("outer/inner"));

        let found = find_repos(&tmp, false);
        assert_eq!(found, vec![tmp.join("outer")]);
    }

    #[test]
    fn nested_descends_into_repos() {
        let tmp = tempdir();
        make_repo(&tmp.join("outer"));
        make_repo(&tmp.join("outer/inner"));

        let found = sorted(find_repos(&tmp, true));
        assert_eq!(found, vec![tmp.join("outer"), tmp.join("outer/inner")]);
    }

    #[test]
    fn detects_git_file_worktree() {
        let tmp = tempdir();
        let repo = tmp.join("wt");
        fs::create_dir_all(&repo).unwrap();
        fs::write(repo.join(".git"), "gitdir: /elsewhere\n").unwrap();

        let found = find_repos(&tmp, false);
        assert_eq!(found, vec![repo]);
    }

    #[test]
    fn skips_dotdirs() {
        let tmp = tempdir();
        make_repo(&tmp.join(".hidden/repo"));

        let found = find_repos(&tmp, false);
        assert!(found.is_empty());
    }

    #[test]
    fn root_itself_can_be_a_repo() {
        let tmp = tempdir();
        make_repo(&tmp);

        let found = find_repos(&tmp, false);
        assert_eq!(found, vec![tmp.clone()]);
    }

    /// Mini-tempdir sans dépendance externe, sous le scratchpad de session.
    fn tempdir() -> PathBuf {
        let base = std::env::temp_dir().join(format!("mgit-test-{}", unique()));
        fs::create_dir_all(&base).unwrap();
        base
    }

    fn unique() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = u64::from(std::process::id());
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(0));
        pid.wrapping_mul(1_000_003) ^ nanos ^ n
    }
}
