//! Captures the source revision for scaffolding outside an AXVORA checkout.
//!
//! A CLI installed from git (or built in the workspace) can point generated
//! projects at the exact facade revision instead of a development-only path.
//! Release tooling that installs a packaged artifact can pass
//! `AXVORA_GIT_REVISION` explicitly. A registry install has neither, so the
//! scaffolder falls back to its published crate version.

use std::process::Command;

fn valid(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn main() {
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-env-changed=AXVORA_GIT_REVISION");

    if let Ok(revision) = std::env::var("AXVORA_GIT_REVISION")
        && valid(&revision)
    {
        println!("cargo:rustc-env=AXVORA_GIT_REVISION={revision}");
        return;
    }

    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output();
    if let Ok(output) = output
        && output.status.success()
    {
        let revision = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if valid(&revision) {
            println!("cargo:rustc-env=AXVORA_GIT_REVISION={revision}");
        }
    }
}
