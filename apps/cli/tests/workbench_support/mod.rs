use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Child,
    thread,
    time::{Duration, Instant},
};

pub(super) fn workspace_target() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("CLI must be nested in the AXVORA workspace"))
        .join("target")
}

pub(super) fn free_address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .unwrap_or_else(|error| panic!("allocate application port: {error}"))
}

pub(super) fn request_after_startup(
    child: &mut Child,
    address: SocketAddr,
    method: &str,
    path: &str,
    bearer: Option<&str>,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child
            .try_wait()
            .unwrap_or_else(|error| panic!("check generated application: {error}"))
        {
            panic!("generated application exited before accepting HTTP: {status}");
        }
        if let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(100)) {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap_or_else(|error| panic!("set HTTP read timeout: {error}"));
            let authorization = bearer
                .map(|token| format!("Authorization: Bearer {token}\r\n"))
                .unwrap_or_default();
            let request = format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{authorization}Connection: close\r\n\r\n"
            );
            stream
                .write_all(request.as_bytes())
                .unwrap_or_else(|error| panic!("send HTTP request: {error}"));
            let mut response = String::new();
            stream
                .read_to_string(&mut response)
                .unwrap_or_else(|error| panic!("read HTTP response: {error}"));
            return response;
        }
        if Instant::now() >= deadline {
            panic!("generated application did not become ready at {address}");
        }
        thread::sleep(Duration::from_millis(50));
    }
}

pub(super) struct ChildGuard(pub(super) Child);

impl ChildGuard {
    pub(super) fn stop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.stop();
    }
}
