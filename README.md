# mgit

git multi-repo **sans configuration**. À la manière de [`mr`](https://myrepos.branchable.com/),
mais sans fichier de conf : `mgit` découvre les repos sous le répertoire courant
et agit sur tous, en parallèle.

Écrit en Rust, accès direct au `.git` via [gitoxide](https://github.com/GitoxideLabs/gitoxide)
(pur Rust, pas de subprocess pour `status`).

## Installation

```bash
cargo install --path .
# ou
cargo build --release   # binaire dans target/release/mgit
```

## Usage

```bash
mgit status              # état compact de chaque repo (tous affichés)
mgit status -d           # … seulement les repos « sales »
mgit run git pull        # exécute une commande dans chaque repo
mgit run cargo fmt       # n'importe quelle commande, pas que git
mgit run -s ll           # via le shell interactif → résout tes alias
```

### Découverte

Walk récursif depuis le répertoire courant, **arrêt au premier `.git`** : un repo
trouvé n'est pas re-fouillé. Les répertoires cachés ne sont pas explorés et les
liens symboliques ne sont pas suivis.

### `status`

Une ligne par repo : `chemin · branche · dirty · ahead/behind`.

```
  dirty  main  ✗ 3  ↑- ↓-
  work   main  ✗ 1  ↑2 ↓0
3 repos, 2 dirty · 1 clean masqués
```

- `✓` clean / `✗ N` N changements (staged + non-staged + untracked, comme `git status`).
- `↑a ↓b` commits d'avance / de retard sur l'upstream. `-` si pas d'upstream.
- HEAD détaché affiché en short SHA : `(165b59f)`.

### `run <cmd...>`

Exécute l'argv tel quel (sans shell) dans chaque repo, sortie groupée et triée :

```
=== repo-a ===
<sortie>

=== repo-b (exit 1) ===
<sortie>
```

Pour un pipe ou une redirection : `mgit run sh -c "git log | head"`.
Le code de sortie de `mgit` est non-nul si au moins un repo échoue.

**Couleurs.** Quand la sortie de `mgit` est un terminal, chaque commande est
lancée dans un pseudo-terminal : les outils (git, `ls`, cargo…) détectent un
terminal et gardent leurs couleurs. En pipe (script), la sortie reste brute, sans
couleur. Le pagineur git est neutralisé (`GIT_PAGER=cat`) pour ne pas bloquer.

**Alias.** `mgit run` exécute l'argv tel quel : les alias *git* fonctionnent (git
les résout), mais pas les alias *shell*. Pour ces derniers, `-s/--shell` passe par
`$SHELL -ic` (shell interactif, sous PTY) : `mgit run -s ll`.

## Options

| Option | Effet |
|---|---|
| `-C, --dir <PATH>` | Répertoire racine (défaut : courant) |
| `-j, --jobs <N>` | Parallélisme (défaut : nombre de CPUs) |
| `-n, --nested` | Inclure submodules / repos imbriqués |
| `-d, --dirty` | (`status`) n'afficher que les repos sales |
| `-s, --shell` | (`run`) exécuter via `$SHELL -ic` (résout les alias shell) |
