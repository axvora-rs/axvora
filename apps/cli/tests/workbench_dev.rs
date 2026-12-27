#[cfg(unix)]
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
#[test]
fn dev_keeps_healthy_process_on_failure_and_recovers() {
    let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let target_dir = parent.path().join("cargo-target");
    let output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args(["new", "workbench-dev", "--directory"])
        .arg(parent.path())
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("project generation should run: {error}"));
    assert!(
        output.status.success(),
        "project generation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let root = parent.path();
    fs::create_dir_all(root.join("other/src")).unwrap_or_else(|e| panic!("{e}"));
    for (path, contents) in [
        (
            "Cargo.toml",
            r#"[workspace]
members = ["other", "workbench-dev"]
resolver = "2"
"#,
        ),
        (
            "other/Cargo.toml",
            r#"[package]
name = "other"
version = "0.1.0"
edition = "2024"
"#,
        ),
        ("other/src/main.rs", "fn main() {}"),
    ] {
        fs::write(root.join(path), contents).unwrap_or_else(|e| panic!("{e}"));
    }
    let ambiguous = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .arg("dev")
        .current_dir(root)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!ambiguous.status.success());
    assert!(String::from_utf8_lossy(&ambiguous.stderr).contains("--package"));
    run_dev_recovery_acceptance(&root.join("workbench-dev"), &target_dir);
}

#[cfg(unix)]
fn run_dev_recovery_acceptance(project: &Path, target_dir: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .unwrap_or_else(|error| panic!("reserve an application port: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("read reserved application port: {error}"));
    drop(listener);

    let main = project.join("src/main.rs");
    let valid = fs::read(&main).unwrap_or_else(|error| panic!("{error}"));
    fs::write(&main, "fn main( {").unwrap_or_else(|error| panic!("{error}"));
    let mut process = ChildGuard(
        Command::new(env!("CARGO_BIN_EXE_axvora"))
            .args([
                "dev",
                "--package",
                "workbench-dev",
                "--interval-ms",
                "100",
                "--debounce-ms",
                "50",
                "--ignore",
                "fixtures",
            ])
            .current_dir(project.join(".."))
            .env("AXVORA_LISTEN_ADDR", address.to_string())
            .env("CARGO_TARGET_DIR", target_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("start axvora dev: {error}")),
    );
    let output = capture_output(&mut process.0);
    let mut logs = Vec::new();
    assert!(
        wait_for_message(
            &output,
            &mut logs,
            "watching for fixes",
            Duration::from_secs(30)
        ),
        "initial compiler failure ended supervision: {logs:?}"
    );
    fs::write(main, valid).unwrap_or_else(|error| panic!("{error}"));
    wait_for_status(
        address,
        "/health/ready",
        200,
        Duration::from_secs(30),
        &output,
        &mut logs,
    );

    let library_path = project.join("src/lib.rs");
    let original = fs::read_to_string(&library_path)
        .unwrap_or_else(|error| panic!("read generated app library: {error}"));
    fs::write(
        &library_path,
        format!("{original}\nfn deliberately_broken( {{\n"),
    )
    .unwrap_or_else(|error| panic!("write deliberate compiler error: {error}"));
    assert!(
        wait_for_message(
            &output,
            &mut logs,
            "Tests failed; keeping the current application process",
            Duration::from_secs(30),
        ),
        "dev did not report the failed build stage: {logs:?}"
    );
    let response = http_get(address, "/").unwrap_or_else(|error| {
        panic!("healthy app should remain available after compile failure: {error}")
    });
    assert!(response.contains("workbench-dev is running"), "{response}");

    let recovered = original.replace("workbench-dev is running", "workbench-dev recovered");
    fs::write(&library_path, recovered)
        .unwrap_or_else(|error| panic!("write recovery edit: {error}"));
    assert!(
        wait_for_message(
            &output,
            &mut logs,
            "Application rebuilt and ready",
            Duration::from_secs(30),
        ),
        "dev did not recover after the compiler error: {logs:?}"
    );
    let response = http_get(address, "/")
        .unwrap_or_else(|error| panic!("recovered app should accept requests: {error}"));
    assert!(response.contains("workbench-dev recovered"), "{response}");

    signal_interrupt(process.0.id());
    let status = wait_for_exit(&mut process.0, Duration::from_secs(10));
    assert!(status.success(), "dev exited unsuccessfully: {status}");
    assert!(
        TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err(),
        "application listener remained open after graceful dev shutdown"
    );
}

#[cfg(unix)]
struct ChildGuard(Child);

#[cfg(unix)]
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }
        signal_interrupt(self.0.id());
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(unix)]
fn capture_output(child: &mut Child) -> Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        forward_lines(stdout, "stdout", sender.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        forward_lines(stderr, "stderr", sender);
    }
    receiver
}

#[cfg(unix)]
fn forward_lines<R: Read + Send + 'static>(
    reader: R,
    stream: &'static str,
    sender: Sender<String>,
) {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if sender
                        .send(format!("{stream}: {}", line.trim_end()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });
}

#[cfg(unix)]
fn wait_for_message(
    output: &Receiver<String>,
    logs: &mut Vec<String>,
    expected: &str,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match output.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                let matched = line.contains(expected);
                logs.push(line);
                if matched {
                    return true;
                }
            }
            Err(_) => return false,
        }
    }
    false
}

#[cfg(unix)]
fn http_get(address: SocketAddr, path: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

#[cfg(unix)]
fn wait_for_status(
    address: SocketAddr,
    path: &str,
    status: u16,
    timeout: Duration,
    output: &Receiver<String>,
    logs: &mut Vec<String>,
) {
    let expected = format!(" {status} ");
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() >= deadline {
            let failures = logs
                .iter()
                .filter(|line| {
                    line.contains("error")
                        || line.contains("failed")
                        || line.contains("invalid metadata")
                })
                .take(8)
                .map(|line| line.chars().take(500).collect::<String>())
                .collect::<Vec<_>>();
            panic!("{path} did not return HTTP {status} at {address}; dev errors: {failures:?}");
        }
        if let Ok(line) = output.recv_timeout(Duration::from_millis(10)) {
            logs.push(line);
        }
        if http_get(address, path).is_ok_and(|response| {
            response
                .lines()
                .next()
                .is_some_and(|line| line.contains(&expected))
        }) {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(unix)]
fn signal_interrupt(process_id: u32) {
    let _ = Command::new("/bin/kill")
        .args(["-INT", &process_id.to_string()])
        .status();
}

#[cfg(unix)]
fn wait_for_exit(child: &mut Child, timeout: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child
            .try_wait()
            .unwrap_or_else(|error| panic!("observe axvora dev process: {error}"))
        {
            return status;
        }
        assert!(Instant::now() < deadline, "axvora dev did not exit in time");
        thread::sleep(Duration::from_millis(20));
    }
}
