use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use tokio::{process::Child, time::sleep};

use self::{
    cargo::{Application, build_application, run_cargo_tests},
    process::{listen_address, start_application, stop_application, wait_until_ready},
    watch::{parse_ignore_paths, settle_changes, workspace_snapshot},
};
use super::output::{Signal, human_status};

mod cargo;
mod group;
mod process;
#[cfg(test)]
mod tests;
mod watch;

type Running = (Child, group::Group);

fn setting(key: &str, default: &str, choices: &[&str]) -> Result<String, String> {
    let value = match std::env::var(key) {
        Ok(v) => v,
        Err(std::env::VarError::NotPresent) => default.to_owned(),
        Err(e) => return Err(e.to_string()),
    };
    if !choices.contains(&value.as_str()) {
        return Err(format!("{key} must be one of {choices:?}"));
    }
    Ok(value)
}
pub(super) async fn execute(
    root: &Path,
    interval_ms: u64,
    debounce_ms: u64,
    ignore_paths: &[PathBuf],
    package: Option<&str>,
    bin: Option<&str>,
) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    if !root.join("Cargo.toml").is_file() {
        return Err(format!("{} is not a Cargo workspace", root.display()));
    }
    let path = std::env::var("AXVORA_DEV_READY_PATH").unwrap_or_else(|_| "/health/ready".into());
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['?', '#'])
        || !path.is_ascii()
        || path.bytes().any(|b| b <= 32 || b == 127)
    {
        return Err("invalid AXVORA_DEV_READY_PATH".into());
    }
    let app = tokio::select! {
        signal=shutdown_signal()=>return signal,
        app=cargo::discover(&root,package,bin)=>app?,
    };
    let session = Session {
        path,
        retry: setting("AXVORA_DEV_RESTART", "changes", &["changes", "on-failure"])?
            == "on-failure",
        tests: setting("AXVORA_DEV_TESTS", "workspace", &["workspace", "off"])? == "workspace",
        address: listen_address()?,
        interval: Duration::from_millis(interval_ms),
        debounce: Duration::from_millis(debounce_ms),
        ignored: parse_ignore_paths(&root, ignore_paths)?,
        app,
        root,
    };
    let lock_dir = session.app.directory.join(".axvora");
    super::api::history_path(&session.app.directory)?;
    let path = lock_dir.join("dev.lock");
    if let Ok(metadata) = path.symlink_metadata()
        && !metadata.is_file()
    {
        return Err("Unsafe dev lock path".into());
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|e| format!("Cannot lock application: {e}"))?;
    let mut child = None;
    let result = tokio::select! {
        signal = shutdown_signal() => signal,
        result = session.run(&mut child) => result,
    };
    if let Some((mut running, _group)) = child {
        human_status(Signal::Info, "Stopping application gracefully");
        stop_application(&mut running).await?;
    }
    result
}

pub(super) async fn run_tests(root: &Path, package: Option<&str>) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    if !root.join("Cargo.toml").is_file() {
        return Err(format!("{} is not a Cargo workspace", root.display()));
    }
    let config = cargo::project_config(&root);
    run_cargo_tests(&root, package, config.as_deref()).await
}

pub(super) async fn build(
    root: &Path,
    package: Option<&str>,
    bin: Option<&str>,
    release: bool,
) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    if !root.join("Cargo.toml").is_file() {
        return Err(format!("{} is not a Cargo workspace", root.display()));
    }
    let app = cargo::discover(&root, package, bin).await?;
    let config = cargo::project_config(&app.directory);
    build_application(&root, &app, release, config.as_deref()).await
}

async fn shutdown_signal() -> Result<(), String> {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .map_err(|e| e.to_string())?;
        tokio::select! { _=term.recv()=>Ok(()), result=tokio::signal::ctrl_c()=>result.map_err(|e|e.to_string()) }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await.map_err(|e| e.to_string())
}

struct Session {
    path: String,
    retry: bool,
    tests: bool,
    root: PathBuf,
    app: Application,
    address: SocketAddr,
    interval: Duration,
    debounce: Duration,
    ignored: Vec<PathBuf>,
}

impl Session {
    async fn run(&self, child: &mut Option<Running>) -> Result<(), String> {
        let mut snapshot = workspace_snapshot(&self.root, &self.ignored)?;
        human_status(Signal::Info, "Verifying application before startup");
        loop {
            match self.verify().await {
                Ok(executable) => self.restart(child, &executable).await?,
                Err((stage, error)) => {
                    let action = if child.is_some() {
                        "keeping the current application process"
                    } else {
                        "watching for fixes"
                    };
                    human_status(Signal::Error, &format!("{stage} failed; {action}: {error}"));
                }
            }
            let mut probe_at = tokio::time::Instant::now() + Duration::from_secs(5);
            let mut failed_probes = 0;
            loop {
                let had_child = child.is_some();
                wait_for_poll(child, self.interval).await?;
                if self.retry && had_child && child.is_none() {
                    sleep(Duration::from_secs(2)).await;
                    break;
                }
                if self.retry && child.is_some() && tokio::time::Instant::now() >= probe_at {
                    probe_at = tokio::time::Instant::now() + Duration::from_secs(5);
                    match super::api::probe(self.address, &self.path).await {
                        Ok(()) => failed_probes = 0,
                        Err(error) => {
                            failed_probes += 1;
                            human_status(
                                Signal::Error,
                                &format!("Readiness failure {failed_probes}/3: {error}"),
                            );
                            if failed_probes == 3 {
                                break;
                            }
                        }
                    }
                }
                let next = workspace_snapshot(&self.root, &self.ignored)?;
                if next != snapshot {
                    snapshot = settle_changes(
                        &self.root,
                        next,
                        self.interval,
                        self.debounce,
                        &self.ignored,
                    )
                    .await?;
                    break;
                }
            }
            human_status(Signal::Info, "Verifying application before restart");
        }
    }

    async fn verify(&self) -> Result<PathBuf, (&'static str, String)> {
        let config = self.app.directory.join("axvora.toml");
        if config
            .try_exists()
            .map_err(|e| ("Configuration", e.to_string()))?
        {
            super::config::load_application_config(&config).map_err(|e| ("Configuration", e))?;
        }
        let config = cargo::project_config(&self.app.directory);
        if self.tests {
            run_cargo_tests(&self.root, None, config.as_deref())
                .await
                .map_err(|e| ("Tests", e))?;
        }
        build_application(&self.root, &self.app, false, config.as_deref())
            .await
            .map_err(|e| ("Build", e))
    }

    async fn restart(&self, child: &mut Option<Running>, executable: &Path) -> Result<(), String> {
        let restarting = child.is_some();
        if let Some((mut running, _group)) = child.take() {
            stop_application(&mut running).await?;
        }
        let running = child.insert(start_application(&self.app.directory, executable).await?);
        match wait_until_ready(
            &mut running.0,
            self.address,
            Duration::from_secs(30),
            &self.path,
        )
        .await
        {
            Ok(()) if restarting => human_status(Signal::Success, "Application rebuilt and ready"),
            Ok(()) => human_status(
                Signal::Success,
                &format!(
                    "Application ready at http://{} (Ctrl-C to stop)",
                    self.address
                ),
            ),
            Err(error) => {
                human_status(Signal::Error, &format!("Application is not ready: {error}"));
                stop_application(&mut running.0).await?;
            }
        }
        Ok(())
    }
}

async fn wait_for_poll(child: &mut Option<Running>, interval: Duration) -> Result<(), String> {
    if let Some((running, _)) = child {
        tokio::select! {
            result = running.wait() => {
                let status = result.map_err(|error| format!("Could not observe application: {error}"))?;
                *child = None;
                human_status(Signal::Info, &format!("Application exited with {status}; watching for recovery"));
            }
            _ = sleep(interval) => {}
        }
    } else {
        sleep(interval).await;
    }
    Ok(())
}
