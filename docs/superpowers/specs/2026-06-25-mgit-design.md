# mgit — design

> Statut : validé (brainstorming) — 2026-06-25
> Échelle d'effort : M (exécution inline après spec)

## But

Outil type `mr` (myrepos) **sans fichier de configuration** : les repos sont
découverts à l'exécution sous le répertoire courant. Deux usages :

- `mgit status` : vue d'ensemble rapide de l'état de tous les repos.
- `mgit run <cmd...>` : exécute une commande arbitraire (git ou non) dans chaque repo.

Objectif transverse : **performance**. Binaire pur Rust (gitoxide), single static
binary, accès direct au `.git` en-process (zéro subprocess pour les builtins),
parallélisme sur les repos.

## Non-buts (hors MVP)

Pas de : fichier de conf, filtres include/exclude, fetch automatique, output JSON,
fallback `mgit <gitcmd>` → git (tout passe par `run`), couleurs élaborées.
On ajoute seulement sur besoin réel.

## Surface CLI

```
mgit [GLOBAL-OPTS] <COMMAND>

Commandes :
  status            État compact de chaque repo (builtin gix, rapide)
  run <cmd...>      Exécute <cmd...> dans chaque repo (argv direct, pas de shell)

Options globales :
  -C, --dir <PATH>  Répertoire racine de la découverte (défaut : cwd)
  -j, --jobs <N>    Parallélisme (défaut : nombre de CPUs)
  -n, --nested      Inclure submodules / repos imbriqués (désactive le prune au 1er .git)

Options de status :
  -d, --dirty       N'afficher que les repos « sales » (tous affichés par défaut)

Options de run :
  -s, --shell       Exécuter via $SHELL -ic (résout les alias shell)
```

Décisions tranchées :
- **Pas de fallback git** : `mgit pull` n'existe pas → utiliser `mgit run git pull`.
- **`run` sans shell par défaut** : l'argv est exécuté tel quel dans le cwd du repo.
  Pour un pipe/redirection : `mgit run sh -c "git log | head"`. Pour les alias
  shell, opt-in via `-s/--shell`.

## Architecture

Crate binaire unique. Modules :

| Module       | Rôle | Interface | Dépend de |
|--------------|------|-----------|-----------|
| `cli`        | Parse args (clap), dispatch | `Cli::parse() -> Command` | clap |
| `discovery`  | Trouve les repos sous root | `find_repos(root, nested) -> Vec<PathBuf>` | walkdir |
| `status`     | État d'un repo via gix | `repo_status(path) -> RepoStatus` | gix |
| `run`        | Exécute une cmd dans un repo | `run_in(path, argv, opts) -> RunResult` | std::process, portable-pty |
| `output`     | Formate/imprime les résultats | `print_status(...)`, `print_run(...)` | (couleur si TTY) |
| `main`       | Orchestration + parallélisme | — | rayon |

Flux : `cli` → `discovery` produit la liste des repos → fan-out parallèle (rayon)
sur `status` **ou** `run` → résultats collectés → `output` imprime en ordre stable
(trié par chemin).

## Découverte des repos

- Walk récursif depuis root (cwd ou `-C`), **prune au premier `.git`** : un repo
  trouvé est enregistré et **non** re-fouillé.
- `.git` détecté qu'il soit **dossier** (repo standard) ou **fichier** (worktree,
  submodule).
- Les autres dotdirs (`.cache`, `.venv`, …) ne sont pas explorés.
- `--nested` : désactive le prune → on descend dans les repos pour trouver
  submodules et repos imbriqués.
- Single-thread (walkdir) : suffisant car on prune sur les repos ; le parallélisme
  utile est sur le status/run. Chemins enregistrés relatifs à root pour l'affichage.

## `status`

Moteur **gitoxide (gix)**, en-process.

`RepoStatus { path, branch: Option<String>, dirty: bool, changes: usize,
ahead: Option<usize>, behind: Option<usize> }`

- `branch` : nom de la branche courante (ou état détaché → short SHA).
- `dirty` / `changes` : index vs worktree vs HEAD via gix (`is_dirty` / itération
  des entrées status pour le compte).
- `ahead` / `behind` : vs upstream (merge-base + revwalk). **Best-effort** : si pas
  d'upstream ou calcul indisponible → `None`, affiché `-`. Ne plante jamais.

Affichage (une ligne par repo) :

```
  carrefour-cli      main      ✗ 3   ↑2 ↓0
  coros-cli          develop   ✓     ↑0 ↓1
2 repos clean masqués · 5 repos, 2 dirty
```

- **Tous les repos affichés par défaut** (on voit ce que mgit a détecté),
  `-d/--dirty` pour ne garder que les sales.
- Footer résumé : nombre total, nombre dirty (et nombre masqués si `-d`).
- Parallélisé (rayon), `-j/--jobs`.

Risque assumé : ahead/behind est le point gix le plus délicat. Mitigation :
dégradation gracieuse en `-`. Fallback documenté si gix status immature : `git2`.

## `run <cmd...>`

- Exécute l'argv tel quel (`std::process::Command`) avec `cwd` = chemin du repo.
- Couvre git **et** non-git. Pas de shell implicite.
- Parallélisé, sortie **groupée par repo** avec header, imprimée **triée par chemin**
  (lisible malgré la concurrence) :

```
=== carrefour-cli ===
<stdout/stderr du repo>

=== coros-cli (exit 1) ===
<stdout/stderr du repo>
```

- **Exit code** de `mgit` non-zéro si au moins un repo a échoué (scriptable).

### Couleurs et alias (PTY)

- Quand la sortie de `mgit` est un terminal, chaque commande tourne dans un
  **pseudo-terminal** (`portable-pty`) : les outils détectent un terminal et
  conservent leurs couleurs (git, `ls`, cargo…). En pipe, exécution classique
  (`Command::output`), sortie brute sans couleur — propre pour les scripts.
- Le pagineur git est neutralisé (`GIT_PAGER=cat`/`PAGER=cat`) pour ne pas bloquer
  la capture. En mode PTY stdout/stderr sont fusionnés (un seul flux terminal).
- **`-s/--shell`** : exécute via `$SHELL -ic "<argv joint>"` (shell interactif)
  pour résoudre les alias et fonctions shell. Sous PTY, fonctionne aussi en zsh
  (zle a un terminal). Les alias *git* fonctionnent déjà sans ce flag.

## Gestion d'erreurs

- Pas de `unwrap` hors tests, pas de `catch` silencieux.
- Erreur d'ouverture/lecture d'un repo (`status`) : la ligne signale l'erreur, les
  autres repos continuent ; mgit ne s'arrête pas sur un repo cassé.
- `run` : exit non-zéro d'un repo = remonté dans le résumé + exit global.
- Root inexistant ou aucun repo trouvé : message clair, exit non-zéro.

## Tests

- `discovery` : arbo temporaire (repos à divers niveaux, dotdirs, `.git` fichier vs
  dossier, nested) → vérifie le prune et `--nested`.
- `status` : repos fixtures (clean, dirty, detached, sans upstream, ahead/behind) →
  vérifie les champs.
- `run` : commande triviale (`true`/`false`) sur quelques repos → vérifie regroupement,
  ordre stable, exit code agrégé.
- Tests d'intégration sur l'arbo temporaire ; pas de réseau.

## Stack

`clap` (CLI), `gix` (git), `rayon` (parallélisme), `portable-pty` (couleurs/alias
de `run`), découverte en `std::fs` (récursion manuelle), couleur conditionnelle au
TTY. Édition 2021, clippy pedantic.

## Plan d'exécution

Échelle M → exécution inline après validation de cette spec (pas de
subagent-driven). Tests au fil de l'eau. Ordre indicatif :
1. Scaffold crate + CLI (clap) + discovery + tests discovery.
2. `run` + output groupé + tests.
3. `status` via gix (branch + dirty) + output compact + tests.
4. ahead/behind best-effort.
5. Finitions (couleur TTY, `--dirty`, résumés, exit codes).
