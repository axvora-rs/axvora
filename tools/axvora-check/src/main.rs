//! AXVORA product gates previously implemented in Python under tools/.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod api_compat;
mod learning_docs;
mod modularity;

#[derive(Parser, Debug)]
#[command(
    name = "axvora-check",
    version,
    about = "AXVORA facade gates (learning-docs, modularity, api-compat)"
)]
struct Cli {
    /// Repository root (defaults to current directory).
    #[arg(long, global = true)]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// V-FUT-05 learning documentation gate.
    LearningDocs {
        #[arg(long)]
        self_test: bool,
    },
    /// V-EVID-01 modularity evidence gate.
    Modularity {
        #[arg(long)]
        self_test: bool,
        #[arg(long)]
        no_build: bool,
        #[arg(long)]
        no_tests: bool,
        #[arg(long)]
        write_evidence: bool,
    },
    /// V-ARCH-04 public API baseline tool.
    ApiCompat {
        #[command(subcommand)]
        command: api_compat::Command,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(message) => {
            if !message.is_empty() {
                println!("{message}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<String, String> {
    let cli = Cli::parse();
    let root = cli
        .root
        .unwrap_or(std::env::current_dir().map_err(|e| e.to_string())?);
    let root = root
        .canonicalize()
        .map_err(|e| format!("cannot resolve --root {}: {e}", root.display()))?;

    match cli.command {
        Commands::LearningDocs { self_test } => learning_docs::run(&root, self_test),
        Commands::Modularity {
            self_test,
            no_build,
            no_tests,
            write_evidence,
        } => modularity::run(&root, self_test, no_build, no_tests, write_evidence),
        Commands::ApiCompat { command } => api_compat::run(&root, command),
    }
}
