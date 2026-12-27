use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use super::super::cli::ApiMethod;

pub(super) const HISTORY_LIMIT: usize = 200;
pub(crate) const HISTORY_BYTES_LIMIT: usize = 8 * 1024 * 1024;
static REQUEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct RequestRecord {
    pub(crate) id: String,
    pub(crate) method: ApiMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) diagnostics: Option<super::diagnostics::Measurements>,
    pub(crate) body: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) status: u16,
    pub(crate) duration_ms: u64,
    pub(crate) response_bytes: u64,
}

pub(crate) fn history_path(root: &Path) -> Result<PathBuf, String> {
    let directory = root.join(".axvora");
    #[cfg(unix)]
    let create = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(&directory)
    };
    #[cfg(not(unix))]
    let create = fs::create_dir(&directory);
    if let Err(error) = create
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("{}: {error}", directory.display()));
    }
    if !fs::symlink_metadata(&directory)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err(format!(
            "refusing unsafe API history directory: {}",
            directory.display()
        ));
    }
    let path = directory.join("api-history.json");
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(format!(
                "refusing unsafe API history file: {}",
                path.display()
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    Ok(path)
}

pub(crate) fn load_records(root: &Path) -> Result<Vec<RequestRecord>, String> {
    let path = history_path(root)?;
    let mut source = Vec::new();
    let read = match fs::File::open(&path) {
        Ok(file) => file
            .take((HISTORY_BYTES_LIMIT + 1) as u64)
            .read_to_end(&mut source),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    read.map_err(|error| format!("{}: {error}", path.display()))?;
    if source.len() > HISTORY_BYTES_LIMIT {
        return Err(format!(
            "{} exceeds the {HISTORY_BYTES_LIMIT} byte history limit",
            path.display()
        ));
    }
    serde_json::from_slice(&source).map_err(|error| {
        format!(
            "{} is invalid; refusing to overwrite it: {error}",
            path.display()
        )
    })
}

pub(super) fn save_record(root: &Path, record: RequestRecord) -> Result<(), String> {
    let path = history_path(root)?;
    // The JSON inode changes on each atomic rename, so lock a stable sibling.
    let lock_path = path.with_extension("lock");
    let lock = match fs::File::create_new(&lock_path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            crate::file_ops::ensure_regular_file(&lock_path)?;
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock_path)
                .map_err(|e| format!("{}: {e}", lock_path.display()))?
        }
        Err(error) => return Err(format!("{}: {error}", lock_path.display())),
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(error) => return Err(format!("cannot lock request history: {error}")),
        }
    }
    let mut records = load_records(root)?;
    records.push(record);
    if records.len() > HISTORY_LIMIT {
        records.drain(..records.len() - HISTORY_LIMIT);
    }
    let content = loop {
        let content = serde_json::to_string_pretty(&records)
            .map_err(|error| format!("failed to render API request history: {error}"))?;
        if content.len() <= HISTORY_BYTES_LIMIT {
            break content;
        }
        if records.len() <= 1 {
            return Err(format!(
                "one API history entry exceeds the {HISTORY_BYTES_LIMIT} byte history limit"
            ));
        }
        records.remove(0);
    };
    crate::file_ops::atomic_write_private(&path, &content)
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) async fn persist(root: &Path, record: RequestRecord) -> Result<(), String> {
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || save_record(&root, record))
        .await
        .map_err(|error| format!("request history writer failed: {error}"))?
}

pub(super) fn request_id() -> Result<String, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock precedes the Unix epoch: {error}"))?
        .as_nanos();
    let sequence = REQUEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    Ok(format!("{timestamp}-{}-{sequence}", std::process::id()))
}
