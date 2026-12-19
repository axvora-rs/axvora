use std::{net::SocketAddr, path::Path, process::Stdio, time::Duration};

use tokio::{
    process::{Child, Command},
    time::{sleep, timeout},
};

pub(super) async fn start_application(
    root: &Path,
    executable: &Path,
) -> Result<(Child, super::group::Group), String> {
    let environment = match std::env::var("AXVORA_ENV") {
        Ok(environment) => environment,
        Err(std::env::VarError::NotPresent) => "development".to_owned(),
        Err(error) => return Err(format!("AXVORA_ENV is not valid Unicode: {error}")),
    };
    let mut command = Command::new(executable);
    command
        .current_dir(root)
        .env("AXVORA_ENV", environment)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    super::group::Group::spawn(&mut command)
        .map_err(|error| format!("failed to start application: {error}"))
}

pub(super) async fn stop_application(child: &mut Child) -> Result<(), String> {
    if child
        .try_wait()
        .map_err(|error| error.to_string())?
        .is_some()
    {
        return Ok(());
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        use nix::sys::signal::Signal;
        if let Err(signal) = super::group::signal_group(pid, Signal::SIGINT)
            && child
                .try_wait()
                .map_err(|error| error.to_string())?
                .is_none()
        {
            return Err(format!(
                "failed to send SIGINT to application process group {pid}: {signal}"
            ));
        }
    }
    #[cfg(not(unix))]
    child
        .start_kill()
        .map_err(|error| format!("failed to stop application: {error}"))?;

    match timeout(Duration::from_secs(5), child.wait()).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => return Err(format!("failed to wait for application shutdown: {error}")),
        Err(_) => {
            child
                .start_kill()
                .map_err(|error| format!("failed to force-stop application: {error}"))?;
            match timeout(Duration::from_secs(2), child.wait()).await {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => {
                    return Err(format!("failed to reap application process: {error}"));
                }
                Err(_) => {
                    return Err("application process did not exit after forced shutdown".to_owned());
                }
            }
        }
    }
    Ok(())
}

pub(super) fn listen_address() -> Result<SocketAddr, String> {
    match std::env::var("AXVORA_LISTEN_ADDR") {
        Ok(value) => parse_listen_address(Some(&value)),
        Err(std::env::VarError::NotPresent) => parse_listen_address(None),
        Err(error) => Err(format!("AXVORA_LISTEN_ADDR is not valid Unicode: {error}")),
    }
}

pub(super) fn parse_listen_address(value: Option<&str>) -> Result<SocketAddr, String> {
    value.map_or_else(
        || Ok(SocketAddr::from(([127, 0, 0, 1], 3000))),
        |value| {
            value.parse().map_err(|error| {
                format!("AXVORA_LISTEN_ADDR is not a valid socket address: {error}")
            })
        },
    )
}

pub(super) async fn wait_until_ready(
    child: &mut Child,
    address: SocketAddr,
    limit: Duration,
    path: &str,
) -> Result<(), String> {
    let mut last_error = "no readiness response received".to_owned();
    timeout(limit, async {
        loop {
            tokio::select! {
                result = child.wait() => {
                    return Err(match result {
                        Ok(status) => format!("application exited before readiness with {status}"),
                        Err(error) => format!("could not observe application before readiness: {error}"),
                    });
                }
                result = super::super::api::probe(address,path) => match result {
                    Ok(()) => return Ok(()),
                    Err(error) => {last_error = error; sleep(Duration::from_millis(100)).await;},
                },

            }
        }
    })
    .await
    .map_err(|_| format!("readiness check for {address} timed out after {limit:?}: {last_error}"))?
}
