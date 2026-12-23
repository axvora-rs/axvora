//! Learning documentation gate (V-FUT-05).

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

const DOC: &str = "docs/learning-path.md";
const CLI_SOURCE: &str = "apps/cli/src/cli.rs";

const REQUIRED_SECTIONS: &[&str] = &[
    "## Getting started",
    "## Concepts",
    "## Tutorials",
    "## Adoption",
];

const REQUIRED_LINKS: &[&str] = &[
    "../README.md",
    "index.md",
    "configuration.md",
    "developer-workbench.md",
    "implementation-status.md",
    "architecture/service-communication.md",
    "architecture/capabilities.md",
    "adr/0001-framework-foundation.md",
    "adr/0005-http-security-guard.md",
    "engineering/api-compatibility.md",
    "native-deployment.md",
    "security/threat-model.md",
];

const ADOPTION_TERMS: &[&str] = &[
    "ANALYTICS.md",
    "crates.io",
    "GitHub",
    "no telemetry",
    "not users",
];

const GOOD_DOC: &str = r#"# Learning path

## Getting started

See [README](../README.md) and [index](index.md).

## Concepts

See [configuration](configuration.md), [workbench](developer-workbench.md),
[status](implementation-status.md),
[communication](architecture/service-communication.md),
[capabilities](architecture/capabilities.md),
[ADR 1](adr/0001-framework-foundation.md),
[ADR 5](adr/0005-http-security-guard.md),
[compatibility](engineering/api-compatibility.md),
[native deployment](native-deployment.md) and
[threat model](security/threat-model.md).

## Tutorials

```sh
axvora new my-app
axvora doctor
axvora dev
```

## Adoption

Measure with ANALYTICS.md: crates.io downloads are not users, GitHub signals
are facts, and there is no telemetry in the crates.
"#;

pub fn run(root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_test();
    }
    let errors = run_checks(root);
    if !errors.is_empty() {
        let mut msg = String::new();
        for error in &errors {
            msg.push_str(&format!("FAIL {error}\n"));
        }
        msg.push_str("LEARNING-DOCS GATE FAILED");
        return Err(msg);
    }
    let text = doc_text(root).unwrap_or_default();
    let cli_re = cli_command_re();
    let commands: std::collections::BTreeSet<_> = cli_re
        .captures_iter(&text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
        .collect();
    Ok(format!(
        "LEARNING-DOCS GATE PASSED ({DOC}: {} checks, {} sections, {} CLI commands grounded)",
        4,
        REQUIRED_SECTIONS.len(),
        commands.len()
    ))
}

fn run_checks(root: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    errors.extend(check_sections(root));
    errors.extend(check_links(root));
    errors.extend(check_cli_commands(root));
    errors.extend(check_adoption(root));
    errors
}

fn doc_text(root: &Path) -> Option<String> {
    let path = root.join(DOC);
    fs::read_to_string(path).ok()
}

fn link_re() -> Regex {
    Regex::new(r"\[[^\]]*\]\(([^)]+)\)").expect("link regex")
}

fn cli_command_re() -> Regex {
    Regex::new(r"\baxvora ([a-z][a-z0-9-]*)").expect("cli regex")
}

fn local_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    for cap in link_re().captures_iter(text) {
        let mut target = cap[1].trim().to_owned();
        if let Some((base, _)) = target.split_once('#') {
            target = base.to_owned();
        }
        if target.is_empty()
            || target.contains("://")
            || target.starts_with("mailto:")
            || target.starts_with('#')
        {
            continue;
        }
        links.push(target);
    }
    links
}

fn check_sections(root: &Path) -> Vec<String> {
    let Some(text) = doc_text(root) else {
        return vec![format!("missing {DOC}")];
    };
    REQUIRED_SECTIONS
        .iter()
        .filter(|section| !text.contains(*section))
        .map(|section| format!("{DOC} is missing section '{section}'"))
        .collect()
}

fn check_links(root: &Path) -> Vec<String> {
    let Some(text) = doc_text(root) else {
        return vec![format!("missing {DOC}")];
    };
    let base = root
        .join(DOC)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.join("docs"));
    let links = local_links(&text);
    let mut errors: Vec<String> = links
        .iter()
        .filter(|target| !base.join(target).exists())
        .map(|target| format!("{DOC} links missing local path '{target}'"))
        .collect();
    for target in REQUIRED_LINKS {
        if !links.iter().any(|l| l == target) {
            errors.push(format!("{DOC} does not link '{target}'"));
        }
    }
    errors
}

fn check_cli_commands(root: &Path) -> Vec<String> {
    let Some(text) = doc_text(root) else {
        return vec![format!("missing {DOC}")];
    };
    let cli = root.join(CLI_SOURCE);
    let Ok(source) = fs::read_to_string(&cli) else {
        return vec![format!("missing {CLI_SOURCE}")];
    };
    let source_lower = source.to_lowercase();
    let mut commands: Vec<_> = cli_command_re()
        .captures_iter(&text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
        .collect();
    commands.sort();
    commands.dedup();
    commands
        .into_iter()
        .filter(|command| !source_lower.contains(command.as_str()))
        .map(|command| format!("{DOC} names unknown axvora command '{command}'"))
        .collect()
}

fn check_adoption(root: &Path) -> Vec<String> {
    let Some(text) = doc_text(root) else {
        return vec![format!("missing {DOC}")];
    };
    if !text.contains("## Adoption") {
        return vec![format!("{DOC} has no adoption section")];
    }
    let section = text.split("## Adoption").nth(1).unwrap_or("");
    let lowered = section.to_lowercase();
    ADOPTION_TERMS
        .iter()
        .filter(|term| !lowered.contains(&term.to_lowercase()))
        .map(|term| format!("adoption section does not state '{term}'"))
        .collect()
}

struct FixtureOptions {
    drop_section: Option<&'static str>,
    omit_link: Option<&'static str>,
    bad_command: bool,
    drop_adoption_term: Option<&'static str>,
}

fn fixture_root(tmp: &Path, options: FixtureOptions) -> PathBuf {
    let root = tmp.join("axvora");
    fs::create_dir_all(&root).expect("fixture root");
    let mut text = GOOD_DOC.to_owned();
    if let Some(section) = options.drop_section {
        text = text.replace(&format!("## {section}\n"), "");
    }
    if let Some(link) = options.omit_link {
        text = text.replace(&format!("({link})"), "(missing.md)");
    }
    if options.bad_command {
        text = text.replace("axvora doctor", "axvora frobnicate");
    }
    if let Some(term) = options.drop_adoption_term {
        text = text.replace(term, "");
    }
    let doc = root.join(DOC);
    fs::create_dir_all(doc.parent().expect("doc parent")).expect("docs dir");
    fs::write(&doc, text).expect("write doc");
    fs::write(root.join("README.md"), "# readme\n").expect("readme");
    for rel in REQUIRED_LINKS {
        let path = root.join("docs").join(rel);
        // REQUIRED_LINKS includes ../README.md which resolves outside docs/
        let path = if rel.starts_with("../") {
            root.join(rel.trim_start_matches("../"))
        } else {
            path
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&path, format!("# {rel}\n"));
    }
    let cli = root.join(CLI_SOURCE);
    fs::create_dir_all(cli.parent().expect("cli parent")).expect("cli dir");
    fs::write(&cli, "enum Command { New, Doctor, Dev }\n").expect("cli");
    root
}

fn run_self_test() -> Result<String, String> {
    println!("V-FUT-05 learning-docs gate self-test (control accepted, violations rejected)");
    let cases = [
        (
            "control",
            FixtureOptions {
                drop_section: None,
                omit_link: None,
                bad_command: false,
                drop_adoption_term: None,
            },
            false,
        ),
        (
            "missing adoption section",
            FixtureOptions {
                drop_section: Some("Adoption"),
                omit_link: None,
                bad_command: false,
                drop_adoption_term: None,
            },
            true,
        ),
        (
            "broken local link",
            FixtureOptions {
                drop_section: None,
                omit_link: Some("configuration.md"),
                bad_command: false,
                drop_adoption_term: None,
            },
            true,
        ),
        (
            "unknown CLI command",
            FixtureOptions {
                drop_section: None,
                omit_link: None,
                bad_command: true,
                drop_adoption_term: None,
            },
            true,
        ),
        (
            "adoption not measured from facts",
            FixtureOptions {
                drop_section: None,
                omit_link: None,
                bad_command: false,
                drop_adoption_term: Some("crates.io"),
            },
            true,
        ),
    ];

    let mut ok = true;
    for (label, options, should_reject) in cases {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let errors = run_checks(&fixture_root(tmp.path(), options));
        let rejected = !errors.is_empty();
        let passed = rejected == should_reject;
        ok = ok && passed;
        let detail = errors
            .first()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        println!(
            "[self-test] {} {label}: {}{detail}",
            if passed { "PASS" } else { "FAIL" },
            if rejected { "rejected" } else { "accepted" }
        );
    }

    if ok {
        println!("[self-test] PASSED");
        Ok("learning-docs self-test: PASS".into())
    } else {
        println!("[self-test] FAILED");
        Err("learning-docs self-test: FAILED".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_passes() {
        run_self_test().expect("learning-docs self-test");
    }
}
