use clap::Subcommand;
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub(crate) enum DatabaseCommand {
    /// List configured database names and providers.
    List {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Show non-secret settings for one configured database.
    Inspect {
        name: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Inspect the schema of a supported configured database without reading table data.
    Schema {
        name: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        /// Print a machine-readable JSON schema report.
        #[arg(long)]
        json: bool,
    },
    /// Read a bounded, read-only page of rows from one configured database table.
    Rows {
        name: String,
        /// Table name exactly as reported by `axvora db schema`.
        #[arg(long)]
        table: String,
        /// Filter before pagination by column=value. Avoid secrets in shell arguments.
        #[arg(long)]
        filter: Option<String>,
        /// Maximum number of rows to read (1-500).
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Number of rows to skip before reading (0-1000000).
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        /// Print the page as a machine-readable JSON report.
        #[arg(long)]
        json: bool,
    },
    /// Export a private SQLite snapshot into a new directory.
    #[cfg(feature = "sqlite")]
    Snapshot {
        name: String,
        #[arg(long)]
        directory: PathBuf,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long, required = true)]
        confirm: bool,
    },
    /// Connect to configured database(s) and run a health check.
    Health {
        name: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Apply pending migrations owned by one configured service.
    Migrate {
        #[arg(long)]
        service: String,
        #[arg(long)]
        database: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Create service-owned reversible SQL migration files.
    Migration {
        #[command(subcommand)]
        command: MigrationCommand,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum MigrationCommand {
    /// Create a new migration file without applying it.
    Create {
        name: String,
        /// Create a forward-only migration instead of an up/down pair.
        #[arg(long)]
        simple: bool,
        #[arg(long)]
        service: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Show applied, pending, drifted, and missing migration files.
    Status {
        #[arg(long)]
        service: String,
        #[arg(long)]
        database: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Preview migrations that would be applied; does not change the database.
    Plan {
        #[arg(long)]
        service: String,
        #[arg(long)]
        database: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Preview a rollback by default; execute down migrations only with `--confirm`.
    Rollback {
        #[arg(long)]
        service: String,
        /// Keep this applied version and revert newer migrations; use 0 to revert all.
        #[arg(long)]
        to: i64,
        #[arg(long)]
        database: Option<String>,
        /// Execute the displayed rollback plan.
        #[arg(long)]
        confirm: bool,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
}
