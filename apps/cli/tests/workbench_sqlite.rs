//! Opt-in cross-checkout acceptance test. Build axvora-cli with sqlite-migrations first.
//! Port of `workbench_sqlite.py`.

#![cfg(unix)]
#![cfg(feature = "sqlite-migrations")]

use std::ffi::OsString;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

struct Ctx {
    cli: PathBuf,
    target_dir: PathBuf,
    cwd: PathBuf,
    env: Vec<(OsString, OsString)>,
}

impl Ctx {
    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command.current_dir(&self.cwd);
        command.env("CARGO_TARGET_DIR", &self.target_dir);
        for (key, value) in &self.env {
            command.env(key, value);
        }
        command
    }

    fn run(&self, args: &[&str], code: i32) -> String {
        let started = Instant::now();
        let output = if args.first() == Some(&"cargo") {
            self.command(Path::new("cargo"))
                .args(&args[1..])
                .output()
                .unwrap_or_else(|e| panic!("run cargo: {e}"))
        } else {
            self.command(&self.cli)
                .args(args)
                .output()
                .unwrap_or_else(|e| panic!("run axvora: {e}"))
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        println!(
            "{} {} {:.3} {} {}",
            args.join(" "),
            output.status.code().unwrap_or(-1),
            started.elapsed().as_secs_f64(),
            &stdout[..stdout.len().min(240)],
            &stderr[stderr.len().saturating_sub(180)..]
        );
        let actual = output.status.code().unwrap_or(-1);
        assert_eq!(
            actual,
            code,
            "expected exit {code}, got {actual}\n{}\n{}",
            &stdout[stdout.len().saturating_sub(1600)..],
            &stderr[stderr.len().saturating_sub(700)..]
        );
        format!("{stdout}{stderr}")
    }
}

#[test]
#[ignore = "opt-in acceptance via `just workbench-sqlite`; needs sqlite-migrations, sibling runtime/; node/tsc SDK optional"]
fn workbench_sqlite_acceptance() {
    let axvora_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("CLI must be nested in the AXVORA workspace"));
    let ecosystem_root = axvora_root
        .parent()
        .unwrap_or_else(|| panic!("ecosystem root missing"));
    let target_dir = axvora_root.join("target");
    let runtime_path = std::env::var_os("AXVORA_RUNTIME_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| ecosystem_root.join("runtime"));
    let cli = std::env::var_os("AXVORA_CLI")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_axvora")));

    let workspace = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    println!("{}", workspace.path().display());

    let mut ctx = Ctx {
        cli,
        target_dir,
        cwd: workspace.path().to_path_buf(),
        env: vec![("AXVORA_ENV".into(), "development".into())],
    };

    ctx.run(
        &[
            "new",
            "accept-demo",
            "--directory",
            ".",
            "--sqlite",
            "--runtime-path",
            runtime_path
                .to_str()
                .unwrap_or_else(|| panic!("runtime path utf-8")),
        ],
        0,
    );
    ctx.cwd = workspace.path().join("accept-demo");

    ctx.run(
        &[
            "resource",
            "scaffold",
            "accounts",
            "--database",
            "local",
            "--dry-run",
        ],
        0,
    );
    ctx.run(
        &["resource", "scaffold", "accounts", "--database", "local"],
        0,
    );
    ctx.run(
        &[
            "db",
            "migration",
            "plan",
            "--service",
            "accounts",
            "--directory",
            "migrations",
        ],
        0,
    );

    let config = ctx.cwd.join("axvora.toml");
    let original = fs::read_to_string(&config).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &config,
        original.replace(
            "environment = \"development\"",
            "environment = \"production\"",
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let denied = ctx.run(
        &[
            "db",
            "migrate",
            "--service",
            "accounts",
            "--directory",
            "migrations",
        ],
        1,
    );
    assert!(
        denied.contains("Database writes require"),
        "production migrate should deny writes: {denied}"
    );
    fs::write(&config, &original).unwrap_or_else(|e| panic!("{e}"));
    ctx.run(
        &[
            "db",
            "migrate",
            "--service",
            "accounts",
            "--directory",
            "migrations",
        ],
        0,
    );
    ctx.run(&["db", "health", "local"], 0);
    ctx.run(&["db", "schema", "local", "--json"], 0);

    ctx.env
        .push(("AXVORA_REQUEST_DEBUG".into(), "queries".into()));
    let accounts = ctx.cwd.join("src/resources/accounts.rs");
    let src = fs::read_to_string(&accounts).unwrap_or_else(|e| panic!("{e}"));
    let needle = "match repository.get(id).await {";
    assert!(src.contains(needle), "accounts resource missing get match");
    fs::write(
        &accounts,
        src.replace(
            needle,
            &(needle.to_owned()
                + "\n        Ok(None) if id == 999 => StatusCode::INTERNAL_SERVER_ERROR.into_response(),"),
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("{e}"))
        .to_string();
    drop(listener);
    ctx.env
        .push(("AXVORA_LISTEN_ADDR".into(), addr.clone().into()));

    let log_path = ctx.cwd.join("dev.log");
    let log_file = fs::File::create(&log_path).unwrap_or_else(|e| panic!("{e}"));
    let started = Instant::now();
    let mut dev = ChildGuard(
        ctx.command(&ctx.cli)
            .arg("dev")
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("start axvora dev: {e}")),
    );

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wait_for_log(&log_path, "Application ready", started, &mut dev.0);
        let locked = ctx.run(&["dev"], 1);
        assert!(
            locked.contains("Cannot lock application"),
            "second dev should fail lock: {locked}"
        );
        ctx.run(&["api", "routes", "--json"], 0);
        let url = format!("http://{addr}/accounts/999");
        ctx.run(&["api", "request", "get", &url, "--debug"], 0);
        ctx.run(&["api", "history"], 0);

        let history: Vec<Value> = serde_json::from_str(
            &fs::read_to_string(ctx.cwd.join(".axvora/api-history.json"))
                .unwrap_or_else(|e| panic!("{e}")),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let record = history
            .last()
            .unwrap_or_else(|| panic!("api history empty"));
        assert_eq!(record["status"], 500);
        let report_raw = ctx.run(
            &[
                "api",
                "inspect",
                record["id"].as_str().unwrap_or_else(|| panic!("id")),
                "--json",
            ],
            0,
        );
        let report: Value = serde_json::from_str(&report_raw).unwrap_or_else(|e| panic!("{e}"));
        println!("{report}");
        assert_eq!(report["runtime"]["invocation"]["service"], "accounts");
        assert!(
            json_truthy(&report["runtime"]["queries"]["observed"]),
            "queries.observed should be truthy: {}",
            report["runtime"]["queries"]["observed"]
        );

        ctx.run(
            &[
                "api",
                "test-draft",
                record["id"].as_str().unwrap_or_else(|| panic!("id")),
                "--path",
                "/accounts/999",
                "--expect-status",
                "404",
                "--sqlite",
                "--compile-only",
                "--confirm",
            ],
            0,
        );
        wait_for_log(&log_path, "Tests failed; keeping", started, &mut dev.0);
        let log_text = fs::read_to_string(&log_path).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            log_text.contains("500") && log_text.contains("404"),
            "{log_text}"
        );

        let rebuild_started = Instant::now();
        fs::write(&accounts, &src).unwrap_or_else(|e| panic!("{e}"));
        wait_for_log(
            &log_path,
            "Application rebuilt and ready",
            rebuild_started,
            &mut dev.0,
        );
        ctx.run(&["api", "request", "get", &url, "--debug"], 0);
        let history: Vec<Value> = serde_json::from_str(
            &fs::read_to_string(ctx.cwd.join(".axvora/api-history.json"))
                .unwrap_or_else(|e| panic!("{e}")),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            history.last().unwrap_or_else(|| panic!("history"))["status"],
            404
        );

        fs::write(ctx.cwd.join("account.json"), r#"{"name":"Sample"}"#)
            .unwrap_or_else(|e| panic!("{e}"));
        let post_url = format!("http://{addr}/accounts");
        ctx.run(
            &[
                "api",
                "request",
                "post",
                &post_url,
                "--body-file",
                "account.json",
                "--debug",
            ],
            0,
        );
        let rows_raw = ctx.run(&["db", "rows", "local", "--table", "accounts", "--json"], 0);
        let rows: Value = serde_json::from_str(&rows_raw).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rows["rows"][0]["name"], "Sample");

        let document_raw = ctx.run(&["api", "openapi"], 0);
        let document: Value = serde_json::from_str(&document_raw).unwrap_or_else(|e| panic!("{e}"));
        let again: Value = serde_json::from_str(&ctx.run(&["api", "openapi"], 0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(document, again);
        let paths = &document["paths"];
        assert_eq!(
            paths["/accounts/{id}"]["get"]["parameters"][0]["required"],
            true
        );
        assert_eq!(
            paths["/accounts"]["post"]["responses"]["201"]["content"]["application/json"]["schema"]
                ["required"],
            serde_json::json!(["id", "name"])
        );

        ctx.run(&["api", "sdk", "--output", "client.ts"], 0);
        let sdk_source = fs::read_to_string(ctx.cwd.join("client.ts"))
            .unwrap_or_else(|e| panic!("generated SDK missing: {e}"));
        assert!(
            sdk_source.contains("export function client") || sdk_source.contains("function client"),
            "SDK output missing client factory"
        );

        // TypeScript compile and Node CRUD are optional: machines without
        // node/tsc still accept the Rust workbench path. Set TSC or ensure
        // `tsc` and `node` are on PATH to exercise the SDK end-to-end.
        let node_available = ctx
            .command(Path::new("node"))
            .arg("--version")
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        let tsc_available = std::env::var_os("TSC").is_some()
            || ctx
                .command(Path::new("tsc"))
                .arg("--version")
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
        if node_available && tsc_available {
            let compiler = if let Ok(tsc) = std::env::var("TSC") {
                ctx.command(Path::new("node"))
                    .arg(tsc)
                    .args([
                        "--strict",
                        "--target",
                        "ES2022",
                        "--module",
                        "commonjs",
                        "client.ts",
                    ])
                    .status()
            } else {
                ctx.command(Path::new("tsc"))
                    .args([
                        "--strict",
                        "--target",
                        "ES2022",
                        "--module",
                        "commonjs",
                        "client.ts",
                    ])
                    .status()
            };
            assert!(
                compiler
                    .as_ref()
                    .map(std::process::ExitStatus::success)
                    .unwrap_or(false),
                "tsc failed: {compiler:?}"
            );

            let node = ctx
                .command(Path::new("node"))
                .args([
                    "-e",
                    r#"
const assert = require("node:assert/strict")
const api = require("./client.js").client(process.argv[1],"accounts")
async function verify() {
  const item = await api.create({ name: "SDK" })
  assert.equal(item.name, "SDK")
  assert.deepEqual(await api.read(item.id), item)
  assert.equal((await api.update(item.id, {name:"Updated"})).name, "Updated")
  assert.equal((await api.list()).length, 2)
  await api.remove(item.id)
  await assert.rejects(api.read(item.id), /HTTP 404/)
  await assert.rejects(api.create({name:" "}), /HTTP 422/)
}
verify().catch(error=>{console.error(error);process.exitCode=1})
"#,
                    &format!("http://{addr}"),
                ])
                .status()
                .unwrap_or_else(|e| panic!("node sdk verify: {e}"));
            assert!(node.success(), "SDK CRUD failed");
            println!("SDK CRUD passed");
        } else {
            println!("SDK TypeScript/Node verification skipped (node/tsc not available)");
        }

        let cargo_test = ctx
            .command(Path::new("cargo"))
            .args(["test", "--workspace", "--locked"])
            .status()
            .unwrap_or_else(|e| panic!("cargo test: {e}"));
        assert!(cargo_test.success(), "workspace cargo test failed");
    }));

    if let Err(payload) = result {
        let _ = finish_dev(&mut dev.0);
        std::panic::resume_unwind(payload);
    }
    let status = finish_dev(&mut dev.0);
    assert_eq!(status.code(), Some(0), "dev exit status {status}");
}

fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn wait_for_log(log_path: &Path, msg: &str, started: Instant, child: &mut Child) {
    for _ in 0..1200 {
        let text = fs::read_to_string(log_path).unwrap_or_default();
        if text.contains(msg) {
            println!("{msg} {:.3}", started.elapsed().as_secs_f64());
            return;
        }
        if child.try_wait().ok().flatten().is_some() {
            panic!(
                "dev exited early while waiting for {msg}: {}",
                &text[text.len().saturating_sub(800)..]
            );
        }
        thread::sleep(Duration::from_millis(100));
    }
    let text = fs::read_to_string(log_path).unwrap_or_default();
    panic!(
        "timeout waiting for {msg}: {}",
        &text[text.len().saturating_sub(800)..]
    );
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }
        let _ = finish_dev(&mut self.0);
    }
}

fn finish_dev(child: &mut Child) -> std::process::ExitStatus {
    if child.try_wait().ok().flatten().is_none() {
        let _ = Command::new("/bin/kill")
            .args(["-INT", &child.id().to_string()])
            .status();
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return child
                .wait()
                .unwrap_or_else(|e| panic!("wait after kill: {e}"));
        }
        thread::sleep(Duration::from_millis(20));
    }
}
