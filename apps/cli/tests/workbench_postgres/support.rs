use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

pub(super) fn run_cli(
    cli: &Path,
    cwd: &Path,
    target_dir: &Path,
    args: &[&str],
    database_url: Option<&str>,
) -> String {
    let mut command = Command::new(cli);
    command
        .args(args)
        .current_dir(cwd)
        .env("CARGO_TARGET_DIR", target_dir)
        .env("AXVORA_ENV", "development");
    if let Some(database_url) = database_url {
        command
            .env("AXVORA_TEST_POSTGRES_URL", database_url)
            .env("AXVORA_LISTEN_ADDR", "127.0.0.1:0");
    }
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("run axvora {}: {error}", args.join(" ")));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let sanitized_stdout = database_url.map_or_else(
        || stdout.to_string(),
        |url| stdout.replace(url, "<redacted-postgres-url>"),
    );
    let sanitized_stderr = database_url.map_or_else(
        || stderr.to_string(),
        |url| stderr.replace(url, "<redacted-postgres-url>"),
    );
    assert!(
        output.status.success(),
        "axvora {} failed with {}; stdout: {}; stderr: {}",
        args.join(" "),
        output.status,
        tail(&sanitized_stdout, 1200),
        tail(&sanitized_stderr, 1200)
    );
    sanitized_stdout
}

pub(super) fn run_cargo(project: &Path, target_dir: &Path, database_url: &str, args: &[&str]) {
    let output = Command::new("cargo")
        .args(args)
        .current_dir(project)
        .env("CARGO_TARGET_DIR", target_dir)
        .env("AXVORA_TEST_POSTGRES_URL", database_url)
        .env("AXVORA_ENV", "development")
        .output()
        .unwrap_or_else(|error| panic!("run cargo {}: {error}", args.join(" ")));
    let stdout =
        String::from_utf8_lossy(&output.stdout).replace(database_url, "<redacted-postgres-url>");
    let stderr =
        String::from_utf8_lossy(&output.stderr).replace(database_url, "<redacted-postgres-url>");
    assert!(
        output.status.success(),
        "cargo {} failed with {}; stdout: {}; stderr: {}",
        args.join(" "),
        output.status,
        tail(&stdout, 1600),
        tail(&stderr, 1600)
    );
}

pub(super) fn wait_for_database(cli: &Path, project: &Path, target_dir: &Path, database_url: &str) {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        let output = Command::new(cli)
            .args([
                "db",
                "health",
                "--file",
                project
                    .join("axvora.toml")
                    .to_str()
                    .unwrap_or("invalid path"),
            ])
            .current_dir(project)
            .env("CARGO_TARGET_DIR", target_dir)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_TEST_POSTGRES_URL", database_url)
            .output()
            .unwrap_or_else(|error| panic!("run PostgreSQL readiness check: {error}"));
        if output.status.success() {
            return;
        }
        if Instant::now() >= deadline {
            let stderr = String::from_utf8_lossy(&output.stderr)
                .replace(database_url, "<redacted-postgres-url>");
            panic!(
                "generated PostgreSQL configuration did not become ready: {}",
                tail(&stderr, 1200)
            );
        }
        thread::sleep(Duration::from_millis(250));
    }
}

pub(super) fn free_address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .unwrap_or_else(|error| panic!("allocate application port: {error}"))
}

pub(super) fn wait_for_http(
    child: &mut Child,
    address: SocketAddr,
    log_path: &Path,
    database_url: &str,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child
            .try_wait()
            .unwrap_or_else(|error| panic!("check generated application: {error}"))
        {
            let log = fs::read_to_string(log_path).unwrap_or_default();
            let log = log.replace(database_url, "<redacted-postgres-url>");
            panic!(
                "generated application exited before accepting HTTP: {status}; log: {}",
                tail(&log, 2000)
            );
        }
        if let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(150)) {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap_or_else(|error| panic!("set HTTP timeout: {error}"));
            stream
                .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .unwrap_or_else(|error| panic!("send HTTP request: {error}"));
            let mut response = String::new();
            stream
                .read_to_string(&mut response)
                .unwrap_or_else(|error| panic!("read HTTP response: {error}"));
            return response;
        }
        if Instant::now() >= deadline {
            let log = fs::read_to_string(log_path).unwrap_or_default();
            let log = log.replace(database_url, "<redacted-postgres-url>");
            panic!(
                "generated application did not become ready with the PostgreSQL provider: {}",
                tail(&log, 2000)
            );
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn tail(text: &str, max_chars: usize) -> &str {
    let start = text
        .char_indices()
        .rev()
        .nth(max_chars)
        .map_or(0, |(index, _)| index);
    &text[start..]
}

pub(super) struct ChildGuard(pub(super) Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
