use super::*;
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const ROOT_ENV: &str = "AXVORA_DATABASE_CONCURRENCY_ROOT";
const ID_ENV: &str = "AXVORA_DATABASE_CONCURRENCY_ID";
const RELEASE_FILE: &str = ".axvora-concurrency-release";

#[test]
fn concurrent_database_plans_do_not_lose_resource_changes() -> Result<(), Box<dyn std::error::Error>>
{
    if let Some(root) = std::env::var_os(ROOT_ENV) {
        return child_plan(PathBuf::from(root), std::env::var(ID_ENV)?);
    }

    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let root = directory.path();
    let executable = std::env::current_exe()?;
    let mut children = Vec::new();
    for id in ["left", "right"] {
        children.push(spawn_plan(&executable, root, id)?);
    }
    for id in ["left", "right"] {
        wait_for_ready(root, id, &mut children)?;
    }
    fs::write(root.join(RELEASE_FILE), "go")?;
    for mut child in children {
        let status = child.wait()?;
        assert!(status.success(), "composition child failed: {status}");
    }

    let outcomes = [
        fs::read_to_string(root.join(".axvora-concurrency-outcome-left"))?,
        fs::read_to_string(root.join(".axvora-concurrency-outcome-right"))?,
    ];
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| *outcome == "applied")
            .count(),
        1
    );
    let rejected = outcomes
        .iter()
        .find(|outcome| outcome.starts_with("rejected:"))
        .ok_or("the competing plan was not rejected as stale")?;
    assert!(
        rejected.contains("stale composition plan")
            || rejected.contains("another composition operation holds"),
        "the competing plan was not safely rejected: {rejected}"
    );

    let config_after: toml::Value = toml::from_str(&fs::read_to_string(&config)?)?;
    let databases = config_after["databases"]
        .as_table()
        .ok_or("the winning database configuration was not written")?;
    assert_eq!(databases.len(), 1);
    assert!(databases.contains_key("left") || databases.contains_key("right"));
    let source = fs::read_to_string(root.join("src/lib.rs"))?;
    assert_eq!(
        source.matches("database::sqlite::SqliteProvider").count(),
        1
    );
    assert!(!root.join(".axvora/composition-journal.json").exists());
    let manifest_after: toml::Value = toml::from_str(&fs::read_to_string(manifest)?)?;
    assert!(
        manifest_after["dependencies"]["axvora"]["features"]
            .as_array()
            .is_some_and(|features| features
                .iter()
                .any(|feature| feature.as_str() == Some("sqlite-migrations")))
    );
    Ok(())
}

fn child_plan(root: PathBuf, id: String) -> Result<(), Box<dyn std::error::Error>> {
    let manifest = root.join("Cargo.toml");
    let config = root.join("axvora.toml");
    let (plan, _) = super::super::database::prepare_database(
        &config,
        &manifest,
        &id,
        Some("sqlite"),
        Some(&format!("sqlite://{id}.db?mode=rwc")),
        None,
    )?;
    fs::write(
        root.join(format!(".axvora-concurrency-ready-{id}")),
        "ready",
    )?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !root.join(RELEASE_FILE).is_file() {
        if Instant::now() >= deadline {
            return Err("parent did not release concurrent composition plans".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let outcome = match plan.apply() {
        Ok(()) => "applied".to_owned(),
        Err(error) => format!("rejected:{error}"),
    };
    fs::write(
        root.join(format!(".axvora-concurrency-outcome-{id}")),
        outcome,
    )?;
    Ok(())
}

fn spawn_plan(executable: &Path, root: &Path, id: &str) -> Result<Child, std::io::Error> {
    Command::new(executable)
        .env_clear()
        .env(ROOT_ENV, root)
        .env(ID_ENV, id)
        .args([
            "--exact",
            "add::tests::database_concurrency::concurrent_database_plans_do_not_lose_resource_changes",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn wait_for_ready(
    root: &Path,
    id: &str,
    children: &mut [Child],
) -> Result<(), Box<dyn std::error::Error>> {
    let ready = root.join(format!(".axvora-concurrency-ready-{id}"));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready.is_file() {
        if Instant::now() >= deadline {
            return Err(format!("composition child `{id}` did not prepare its plan").into());
        }
        if children
            .iter_mut()
            .any(|child| child.try_wait().ok().flatten().is_some())
        {
            return Err(
                format!("composition child `{id}` exited before preparing its plan").into(),
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
