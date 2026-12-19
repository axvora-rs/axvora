//! The CLI's published command surface, including optional commands.
#![cfg(all(feature = "ai-config", feature = "sqlite"))]

use std::{error::Error, process::Command};

fn collect_help(path: &mut Vec<String>, snapshot: &mut String) -> Result<(), Box<dyn Error>> {
    assert!(path.len() < 8, "unexpected recursive command tree");
    let output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args(path.iter())
        .arg("--help")
        .env("NO_COLOR", "1")
        .env("COLUMNS", "100")
        .env("TERM", "dumb")
        .env_remove("CLICOLOR_FORCE")
        .env_remove("FORCE_COLOR")
        .output()?;
    assert!(output.status.success(), "help failed for {path:?}");
    let help = String::from_utf8(output.stdout)?
        .replace("\r\n", "\n")
        .split('\n')
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    snapshot.push_str(&format!("=== axvora {} ===\n", path.join(" ")));
    snapshot.push_str(&help);
    snapshot.push('\n');

    let commands: Vec<String> = help
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(str::to_owned)
        .collect();
    for command in commands {
        path.push(command);
        collect_help(path, snapshot)?;
        path.pop();
    }
    Ok(())
}

#[test]
fn published_cli_help_contract() -> Result<(), Box<dyn Error>> {
    let mut snapshot = String::new();
    collect_help(&mut Vec::new(), &mut snapshot)?;
    assert_eq!(
        format!("{}\n", snapshot.trim_end()),
        include_str!("fixtures/cli-help.txt")
    );
    Ok(())
}
