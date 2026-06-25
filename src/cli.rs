use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// git multi-repo sans configuration : découvre les repos sous le répertoire
/// courant et agit sur tous en parallèle.
#[derive(Debug, Parser)]
#[command(name = "mgit", version, about, long_about = None)]
pub struct Cli {
    /// Répertoire racine de la découverte (défaut : répertoire courant).
    #[arg(short = 'C', long = "dir", global = true, value_name = "PATH")]
    pub dir: Option<PathBuf>,

    /// Parallélisme (défaut : nombre de CPUs).
    #[arg(short, long, global = true, value_name = "N")]
    pub jobs: Option<usize>,

    /// Inclure submodules / repos imbriqués (désactive le prune au 1er .git).
    #[arg(short = 'n', long, global = true)]
    pub nested: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// État compact de chaque repo (branche, dirty, ahead/behind).
    Status {
        /// N'afficher que les repos « sales » (tous affichés par défaut).
        #[arg(short, long)]
        dirty: bool,
    },
    /// Exécute une commande dans chaque repo (argv direct, sans shell).
    Run {
        /// Passer par le shell interactif ($SHELL -ic) pour résoudre les alias.
        #[arg(short, long)]
        shell: bool,

        /// Commande et arguments, p. ex. `git pull --rebase`.
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        argv: Vec<String>,
    },
}
