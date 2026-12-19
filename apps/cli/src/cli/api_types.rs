use clap::ValueEnum;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize, ValueEnum)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum ApiMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl ApiMethod {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum GraphFormat {
    Mermaid,
    Json,
}

#[derive(Debug, clap::Args)]
pub(crate) struct TestDraftArgs {
    pub(crate) id: String,
    /// Explicit route path copied into test source; omit credentials and sensitive values.
    #[arg(long)]
    pub(crate) path: String,
    /// Expected HTTP status; required so generated tests assert an explicit outcome.
    #[arg(long, value_parser = clap::value_parser!(u16).range(100..=599))]
    pub(crate) expect_status: u16,
    /// Reviewed, sanitized JSON request fixture copied into test source.
    #[arg(long)]
    pub(crate) fixture_file: Option<PathBuf>,
    /// Optional reviewed JSON response fixture copied into test source and asserted.
    #[arg(long)]
    pub(crate) expect_json_file: Option<PathBuf>,
    /// Start services with an isolated, migrated SQLite test database.
    #[arg(long)]
    pub(crate) sqlite: bool,
    /// Keep a compiled regression draft without requiring the assertion to pass yet.
    #[arg(long)]
    pub(crate) compile_only: bool,
    /// Preview generated Rust without writing or executing the test.
    #[arg(long, conflicts_with_all = ["confirm", "compile_only"])]
    pub(crate) dry_run: bool,
    /// File suffix for tests/api_request_NAME.rs (ASCII letters, digits and underscores).
    #[arg(long)]
    pub(crate) name: Option<String>,
    /// Confirm writing and verifying the generated project test.
    #[arg(long, required_unless_present = "dry_run")]
    pub(crate) confirm: bool,
}
