"""Opt-in cross-checkout acceptance test. Build axvora-cli with sqlite-migrations first."""

import json
import os
import pathlib
import signal
import socket
import subprocess as sp
import tempfile
import time

P = pathlib.Path
root = P(__file__).resolve().parents[4]
cli = os.environ.get("AXVORA_CLI", str(root / "axvora/target/debug/axvora"))
os.environ.setdefault("CARGO_TARGET_DIR", str(root / "axvora/target"))
os.environ["AXVORA_ENV"] = "development"

workspace = tempfile.TemporaryDirectory()
os.chdir(workspace.name)
print(os.getcwd())


def run(*a, code=0):
    t = time.monotonic()
    r = sp.run(
        a if a[0] == "cargo" else [cli, *a],
        capture_output=True,
        text=True,
        check=False,
        timeout=180,
    )
    print(
        " ".join(a),
        r.returncode,
        round(time.monotonic() - t, 3),
        r.stdout[:240],
        r.stderr[-180:],
        flush=True,
    )
    assert r.returncode == code, (r.stdout[-1600:], r.stderr[-700:])
    return r.stdout + r.stderr


run(
    "new",
    "accept-demo",
    "--directory",
    ".",
    "--sqlite",
    "--runtime-path",
    str(root / "runtime"),
)
os.chdir("accept-demo")
run("resource", "scaffold", "accounts", "--database", "local", "--dry-run")
run("resource", "scaffold", "accounts", "--database", "local")
run("db", "migration", "plan", "--service", "accounts", "--directory", "migrations")
config = P("axvora.toml")
original = config.read_text()
config.write_text(
    original.replace('environment = "development"', 'environment = "production"')
)
assert "Database writes require" in run(
    "db", "migrate", "--service", "accounts", "--directory", "migrations", code=1
)
config.write_text(original)
run("db", "migrate", "--service", "accounts", "--directory", "migrations")
run("db", "health", "local")
run("db", "schema", "local", "--json")
os.environ["AXVORA_REQUEST_DEBUG"] = "queries"
p = P("src/resources/accounts.rs")
src = p.read_text()
needle = "match repository.get(id).await {"
assert needle in src
p.write_text(
    src.replace(
        needle,
        needle
        + "\n        Ok(None) if id == 999 => StatusCode::INTERNAL_SERVER_ERROR.into_response(),",
    )
)
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    addr = "127.0.0.1:" + str(sock.getsockname()[1])
os.environ["AXVORA_LISTEN_ADDR"] = addr
log = P("dev.log")
t = time.monotonic()
dev = sp.Popen([cli, "dev"], stdout=log.open("w"), stderr=sp.STDOUT)


def wait(msg):
    for _ in range(1200):
        if msg in log.read_text():
            print(msg, round(time.monotonic() - t, 3))
            return
        assert dev.poll() is None, log.read_text()[-800:]
        time.sleep(0.1)
    raise TimeoutError(log.read_text()[-800:])


try:
    wait("Application ready")
    assert "Cannot lock application" in run("dev", code=1)
    run("api", "routes", "--json")
    url = "http://" + addr + "/accounts/999"
    run("api", "request", "get", url, "--debug")
    run("api", "history")
    record = json.loads(P(".axvora/api-history.json").read_text())[-1]
    assert record["status"] == 500
    report = json.loads(run("api", "inspect", record["id"], "--json"))
    print(report)
    assert report["runtime"]["invocation"]["service"] == "accounts"
    assert report["runtime"]["queries"]["observed"]
    run(
        "api",
        "test-draft",
        record["id"],
        "--path",
        "/accounts/999",
        "--expect-status",
        "404",
        "--sqlite",
        "--compile-only",
        "--confirm",
    )
    wait("Tests failed; keeping")
    assert "500" in log.read_text() and "404" in log.read_text()
    t = time.monotonic()
    p.write_text(src)
    wait("Application rebuilt and ready")
    run("api", "request", "get", url, "--debug")
    assert json.loads(P(".axvora/api-history.json").read_text())[-1]["status"] == 404
    P("account.json").write_text('{"name":"Sample"}')
    run(
        "api",
        "request",
        "post",
        "http://" + addr + "/accounts",
        "--body-file",
        "account.json",
        "--debug",
    )
    rows = json.loads(run("db", "rows", "local", "--table", "accounts", "--json"))
    assert rows["rows"][0]["name"] == "Sample"
    document = json.loads(run("api", "openapi"))
    assert document == json.loads(run("api", "openapi"))
    paths = document["paths"]
    assert paths["/accounts/{id}"]["get"]["parameters"][0]["required"]
    assert paths["/accounts"]["post"]["responses"]["201"]["content"][
        "application/json"
    ]["schema"]["required"] == ["id", "name"]
    run("api", "sdk", "--output", "client.ts")
    compiler = ["node", os.environ["TSC"]] if "TSC" in os.environ else ["tsc"]
    sp.run(
        [
            *compiler,
            "--strict",
            "--target",
            "ES2022",
            "--module",
            "commonjs",
            "client.ts",
        ],
        check=True,
        timeout=30,
    )
    sp.run(
        [
            "node",
            "-e",
            """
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
""",
            "http://" + addr,
        ],
        check=True,
        timeout=30,
    )
    print("SDK CRUD passed")
    run("cargo", "test", "--workspace", "--locked")
finally:
    if dev.poll() is None:
        dev.send_signal(signal.SIGINT)
    try:
        assert dev.wait(timeout=12) == 0
    except sp.TimeoutExpired:
        dev.kill()
        dev.wait()
        raise
    os.chdir(root)
    workspace.cleanup()
