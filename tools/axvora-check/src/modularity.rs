//! Executable modularity evidence for vision requirement V-EVID-01.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::{Value, json};

const SCHEMA: u64 = 1;
const EVIDENCE_REL: &str = "docs/engineering/modularity-evidence.json";
const FACADE: &str = "axvora";
const CLI: &str = "axvora-cli";
const FOUNDATIONAL: &[&str] = &["axvora-core", "axvora-host", "axvora-db"];
const FACADE_SRC: &str = "crates/axvora/src";

pub fn run(
    root: &Path,
    self_test: bool,
    no_build: bool,
    no_tests: bool,
    write_evidence: bool,
) -> Result<String, String> {
    if self_test {
        return run_self_test();
    }
    let metadata = cargo_metadata(root)?;
    let evidence = collect(root, &metadata, !no_build, !no_tests && !no_build)?;
    if write_evidence {
        let path = root.join(EVIDENCE_REL);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&evidence).map_err(|e| e.to_string())? + "\n";
        fs::write(&path, text).map_err(|e| e.to_string())?;
        println!("evidence written to {EVIDENCE_REL}");
    }
    print_summary(&evidence);
    let status = evidence["summary"]["status"].as_str().unwrap_or("fail");
    if status == "pass" {
        Ok(String::new())
    } else {
        Err(String::new())
    }
}

fn run_cmd(root: &Path, args: &[&str]) -> Result<(i32, String, String), String> {
    let output = Command::new(args[0])
        .args(&args[1..])
        .current_dir(root)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", args[0]))?;
    Ok((
        output.status.code().unwrap_or(1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

fn cargo_metadata(root: &Path) -> Result<Value, String> {
    let (code, stdout, stderr) = run_cmd(
        root,
        &["cargo", "metadata", "--no-deps", "--format-version", "1"],
    )?;
    if code != 0 {
        return Err(format!("cargo metadata failed: {stderr}{stdout}"));
    }
    serde_json::from_str(&stdout).map_err(|e| e.to_string())
}

fn package_metadata<'a>(metadata: &'a Value, name: &str) -> Result<&'a Value, String> {
    metadata["packages"]
        .as_array()
        .ok_or_else(|| "packages missing".to_string())?
        .iter()
        .find(|p| p["name"].as_str() == Some(name))
        .ok_or_else(|| format!("package `{name}` not found in cargo metadata"))
}

fn optional_dependencies(package: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(deps) = package["dependencies"].as_array() else {
        return out;
    };
    for dep in deps {
        if dep["optional"].as_bool() != Some(true) {
            continue;
        }
        let name = dep["name"].as_str().unwrap_or_default().to_owned();
        let key = dep
            .get("rename")
            .and_then(|v| v.as_str())
            .unwrap_or(&name)
            .to_owned();
        out.insert(key, name);
    }
    out
}

fn features_map(package: &Value) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Some(obj) = package["features"].as_object() else {
        return out;
    };
    for (name, entries) in obj {
        let list = entries
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        out.insert(name.clone(), list);
    }
    out
}

fn feature_closure(features: &BTreeMap<String, Vec<String>>, start: &str) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut stack = vec![start.to_owned()];
    while let Some(name) = stack.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(entries) = features.get(&name) {
            for entry in entries {
                if entry.starts_with("dep:") {
                    continue;
                }
                let base = entry.split('/').next().unwrap_or(entry);
                if features.contains_key(base) {
                    stack.push(base.to_owned());
                }
            }
        }
    }
    seen
}

fn feature_owners(
    features: &BTreeMap<String, Vec<String>>,
    optional: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<String>> {
    let mut owners: BTreeMap<String, Vec<String>> =
        optional.keys().map(|k| (k.clone(), Vec::new())).collect();
    for (feature, entries) in features {
        for entry in entries {
            if let Some(dep) = entry.strip_prefix("dep:")
                && let Some(list) = owners.get_mut(dep)
            {
                list.push(feature.clone());
            }
        }
    }
    owners
}

fn feature_cycles(features: &BTreeMap<String, Vec<String>>) -> Vec<Vec<String>> {
    let mut cycles = Vec::new();
    let mut visiting = Vec::new();
    let mut done = HashSet::new();

    fn visit(
        name: &str,
        features: &BTreeMap<String, Vec<String>>,
        visiting: &mut Vec<String>,
        done: &mut HashSet<String>,
        cycles: &mut Vec<Vec<String>>,
    ) {
        if done.contains(name) {
            return;
        }
        if let Some(idx) = visiting.iter().position(|n| n == name) {
            let mut cycle = visiting[idx..].to_vec();
            cycle.push(name.to_owned());
            cycles.push(cycle);
            return;
        }
        visiting.push(name.to_owned());
        if let Some(entries) = features.get(name) {
            for entry in entries {
                let base = entry.split('/').next().unwrap_or(entry);
                if !entry.starts_with("dep:") && features.contains_key(base) {
                    visit(base, features, visiting, done, cycles);
                }
            }
        }
        visiting.pop();
        done.insert(name.to_owned());
    }

    for name in features.keys() {
        visit(name, features, &mut visiting, &mut done, &mut cycles);
    }
    cycles
}

fn check_feature_graph(
    features: &BTreeMap<String, Vec<String>>,
    optional: &BTreeMap<String, String>,
    known_packages: &HashSet<String>,
) -> Vec<String> {
    let mut violations = Vec::new();
    let owners = feature_owners(features, optional);
    let default_closure = feature_closure(features, "default");
    let mut default_names: Vec<_> = default_closure.into_iter().collect();
    default_names.sort();
    for name in default_names {
        if let Some(entries) = features.get(&name) {
            for entry in entries {
                if let Some(dep) = entry.strip_prefix("dep:") {
                    violations.push(format!(
                        "default feature reaches optional capability `{dep}` via `{name}`"
                    ));
                }
            }
        }
    }

    for dep in optional.keys() {
        let owning = &owners[dep];
        if owning.is_empty() {
            violations.push(format!(
                "optional dependency `{dep}` is not activated by any feature"
            ));
        } else if owning.len() > 1 {
            violations.push(format!(
                "optional dependency `{dep}` has several owning features: {owning:?}"
            ));
        }
        let activations: Vec<_> = features
            .iter()
            .filter(|(_, entries)| entries.iter().any(|e| e == &format!("dep:{dep}")))
            .map(|(f, _)| f.clone())
            .collect();
        if activations.len() > 1 {
            violations.push(format!(
                "optional dependency `{dep}` is re-activated with `dep:` in {activations:?}"
            ));
        }
    }

    if features.contains_key("full") {
        let full_closure = feature_closure(features, "full");
        for dep in optional.keys() {
            if !owners[dep].iter().any(|o| full_closure.contains(o)) {
                violations.push(format!("aggregate feature `full` does not reach `{dep}`"));
            }
        }
    }

    for (feature, entries) in features {
        for entry in entries {
            if let Some(dep) = entry.strip_prefix("dep:") {
                if !optional.contains_key(dep) {
                    violations.push(format!(
                        "feature `{feature}` activates unknown dependency `{entry}`"
                    ));
                }
            } else if entry.contains('/') {
                let base = entry.split('/').next().unwrap_or(entry);
                if !features.contains_key(base) && !known_packages.contains(base) {
                    violations.push(format!(
                        "feature `{feature}` references unknown package `{base}`"
                    ));
                }
            }
        }
    }

    for cycle in feature_cycles(features) {
        violations.push(format!("feature cycle: {}", cycle.join(" -> ")));
    }
    violations
}

fn capability_features(features: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut names: Vec<_> = features
        .iter()
        .filter(|(name, entries)| {
            *name != "default"
                && entries
                    .iter()
                    .any(|e| e.starts_with("dep:") || e.contains('/'))
        })
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names
}

fn expected_direct_capabilities(
    features: &BTreeMap<String, Vec<String>>,
    optional: &BTreeMap<String, String>,
    feature: &str,
) -> HashSet<String> {
    let owners = feature_owners(features, optional);
    let closure = feature_closure(features, feature);
    let mut out = HashSet::new();
    for (dep, owning) in owners {
        if owning.iter().any(|o| closure.contains(o))
            && let Some(pkg) = optional.get(&dep)
        {
            out.insert(pkg.clone());
        }
    }
    out
}

fn item_complete(text: &str) -> bool {
    if !text.contains('{') {
        return text.ends_with(';');
    }
    text.matches('{').count() == text.matches('}').count()
}

fn facade_items(source: &str) -> Vec<(Vec<String>, String)> {
    let lines: Vec<&str> = source.lines().collect();
    let mut items = Vec::new();
    let mut attributes = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let stripped = lines[index].trim();
        if stripped.is_empty() || stripped.starts_with("//") {
            index += 1;
            continue;
        }
        if stripped.starts_with("#[") {
            let mut attribute = stripped.to_owned();
            while attribute.matches('[').count() > attribute.matches(']').count() {
                index += 1;
                if index >= lines.len() {
                    break;
                }
                attribute.push(' ');
                attribute.push_str(lines[index].trim());
            }
            attributes.push(attribute);
            index += 1;
            continue;
        }
        let mut text = stripped.to_owned();
        while !item_complete(&text) {
            index += 1;
            if index >= lines.len() {
                break;
            }
            text.push(' ');
            text.push_str(lines[index].trim());
        }
        items.push((attributes.clone(), text));
        attributes.clear();
        index += 1;
    }
    items
}

fn check_facade_source(source: &str, files: &[String], expected_crates: &[String]) -> Vec<String> {
    let mut violations = Vec::new();
    let extra: Vec<_> = files
        .iter()
        .filter(|f| f.as_str() != "lib.rs")
        .cloned()
        .collect();
    if !extra.is_empty() {
        let mut sorted = extra;
        sorted.sort();
        violations.push(format!(
            "facade source contains non-composition files: {sorted:?}"
        ));
    }

    let re = Regex::new(r"pub use\s+(axvora_[a-z0-9_]+)\s+as\s+([a-z0-9_]+)\s*;")
        .expect("reexport regex");
    let mut aliases: HashMap<String, Vec<String>> = HashMap::new();
    for (attributes, item) in facade_items(source) {
        if item.starts_with("pub use ") {
            if let Some(caps) = re.captures(&item) {
                aliases
                    .entry(caps[1].to_owned())
                    .or_default()
                    .push(caps[2].to_owned());
            }
            continue;
        }
        if item.starts_with("pub type ") {
            if !item.contains('=') {
                violations.push(format!("facade declares a non-alias type: {item}"));
            }
            continue;
        }
        if item.starts_with("pub fn builder(") {
            if !item.contains("AxvoraBuilder::new()") {
                violations.push(format!(
                    "facade builder is more than a constructor call: {item}"
                ));
            }
            continue;
        }
        if (item.starts_with("mod ") || item.starts_with("pub mod "))
            && attributes.iter().any(|a| a.contains("cfg(test)"))
        {
            continue;
        }
        violations.push(format!("facade contains a non-composition item: {item}"));
    }

    let mut seen_aliases: HashMap<String, String> = HashMap::new();
    for crate_name in expected_crates {
        let found = aliases.get(crate_name).cloned().unwrap_or_default();
        if found.len() != 1 {
            violations.push(format!(
                "capability `{crate_name}` must be re-exported exactly once, found {found:?}"
            ));
        }
        for alias in &found {
            if let Some(prev) = seen_aliases.get(alias)
                && prev != crate_name
            {
                violations.push(format!(
                    "alias `{alias}` re-exports both `{prev}` and `{crate_name}`"
                ));
            }
            seen_aliases.insert(alias.clone(), crate_name.clone());
        }
        let unique: HashSet<_> = found.iter().collect();
        if unique.len() > 1 {
            violations.push(format!(
                "capability `{crate_name}` is re-exported under several aliases: {found:?}"
            ));
        }
    }
    violations
}

fn check_direct_dependencies(
    feature: &str,
    expected: &HashSet<String>,
    actual: &HashSet<String>,
) -> Vec<String> {
    let mut violations = Vec::new();
    let mut unexpected: Vec<_> = actual.difference(expected).cloned().collect();
    unexpected.sort();
    for package in unexpected {
        violations.push(format!(
            "feature `{feature}` unexpectedly activates `{package}`"
        ));
    }
    let mut missing: Vec<_> = expected.difference(actual).cloned().collect();
    missing.sort();
    for package in missing {
        violations.push(format!(
            "feature `{feature}` does not activate its declared `{package}`"
        ));
    }
    violations
}

fn parse_cargo_tree(output: &str, root: &str) -> HashSet<String> {
    let mut packages = HashSet::new();
    for line in output.lines() {
        let token = line.split_whitespace().next().unwrap_or("");
        if token.starts_with("axvora-") && token != root {
            packages.insert(token.to_owned());
        }
    }
    packages
}

fn git_revision(root: &Path) -> Value {
    let commit = run_cmd(root, &["git", "rev-parse", "HEAD"])
        .ok()
        .filter(|(c, _, _)| *c == 0)
        .map(|(_, o, _)| o.trim().to_owned());
    let dirty = run_cmd(root, &["git", "status", "--porcelain"])
        .ok()
        .map(|(_, o, _)| !o.trim().is_empty())
        .unwrap_or(false);
    json!({ "commit": commit, "dirty": dirty })
}

fn toolchain(root: &Path) -> Value {
    let cargo = run_cmd(root, &["cargo", "--version"])
        .ok()
        .map(|(_, o, _)| o.trim().to_owned())
        .unwrap_or_default();
    let rustc = run_cmd(root, &["rustc", "--version"])
        .ok()
        .map(|(_, o, _)| o.trim().to_owned())
        .unwrap_or_default();
    json!({ "cargo": cargo, "rustc": rustc })
}

fn direct_axvora_dependencies(
    root: &Path,
    package: &str,
    feature: Option<&str>,
) -> Result<HashSet<String>, String> {
    let mut args = vec![
        "cargo",
        "tree",
        "-p",
        package,
        "--edges",
        "normal",
        "--depth",
        "1",
        "--prefix",
        "none",
        "--no-default-features",
    ];
    let feature_owned;
    if let Some(feature) = feature {
        args.push("--features");
        feature_owned = feature.to_owned();
        args.push(&feature_owned);
    }
    let (code, stdout, stderr) = run_cmd(root, &args)?;
    if code != 0 {
        return Err(format!("cargo tree failed: {stderr}"));
    }
    Ok(parse_cargo_tree(&stdout, package))
}

fn cargo_check(root: &Path, package: &str, feature: Option<&str>) -> Value {
    let mut cmd = vec!["cargo", "check", "-p", package, "--no-default-features"];
    let feature_owned;
    if let Some(feature) = feature {
        cmd.push("--features");
        feature_owned = feature.to_owned();
        cmd.push(&feature_owned);
    }
    let started = SystemTime::now();
    let (code, _, stderr) = run_cmd(root, &cmd).unwrap_or((1, String::new(), String::new()));
    let seconds = started
        .elapsed()
        .map(|d| (d.as_secs_f64() * 100.0).round() / 100.0)
        .unwrap_or(0.0);
    let stderr_tail: Vec<String> = if code != 0 {
        stderr
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    json!({
        "package": package,
        "feature": feature,
        "command": cmd.join(" "),
        "exit": code,
        "seconds": seconds,
        "stderr_tail": stderr_tail,
    })
}

fn cargo_all_features(root: &Path, package: &str) -> Value {
    let cmd = ["cargo", "check", "-p", package, "--all-features"];
    let started = SystemTime::now();
    let (code, _, stderr) = run_cmd(root, &cmd).unwrap_or((1, String::new(), String::new()));
    let seconds = started
        .elapsed()
        .map(|d| (d.as_secs_f64() * 100.0).round() / 100.0)
        .unwrap_or(0.0);
    let stderr_tail: Vec<String> = if code != 0 {
        stderr
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    json!({
        "package": package,
        "command": cmd.join(" "),
        "exit": code,
        "seconds": seconds,
        "stderr_tail": stderr_tail,
    })
}

fn cargo_test_pkg(root: &Path, package: &str) -> Value {
    let cmd = ["cargo", "test", "-p", package, "--all-features"];
    let started = SystemTime::now();
    let (code, _, stderr) = run_cmd(root, &cmd).unwrap_or((1, String::new(), String::new()));
    let seconds = started
        .elapsed()
        .map(|d| (d.as_secs_f64() * 100.0).round() / 100.0)
        .unwrap_or(0.0);
    let stderr_tail: Vec<String> = if code != 0 {
        stderr
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    json!({
        "package": package,
        "command": cmd.join(" "),
        "exit": code,
        "seconds": seconds,
        "stderr_tail": stderr_tail,
    })
}

fn collect(root: &Path, metadata: &Value, build: bool, tests: bool) -> Result<Value, String> {
    let facade = package_metadata(metadata, FACADE)?;
    let cli = package_metadata(metadata, CLI)?;
    let generated_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| {
            let secs = d.as_secs();
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                1970 + secs / 31_557_600, // rough; prefer chrono-free ISO via format below
                1,
                1,
                (secs / 3600) % 24,
                (secs / 60) % 60,
                secs % 60
            )
        })
        .unwrap_or_else(|_| "unknown".into());
    // Prefer a simple UTC timestamp via `date` when available.
    let generated_at = run_cmd(root, &["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .ok()
        .filter(|(c, _, _)| *c == 0)
        .map(|(_, o, _)| o.trim().to_owned())
        .unwrap_or(generated_at);

    let mut failures: Vec<String> = Vec::new();
    let mut graph = serde_json::Map::new();

    for package in [facade, cli] {
        let name = package["name"].as_str().unwrap_or_default();
        let optional = optional_dependencies(package);
        let features = features_map(package);
        let known: HashSet<String> = package["dependencies"]
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|d| {
                let name = d["name"].as_str()?;
                let key = d.get("rename").and_then(|v| v.as_str()).unwrap_or(name);
                Some(key.to_owned())
            })
            .collect();
        let violations = check_feature_graph(&features, &optional, &known);
        for v in &violations {
            failures.push(format!("{name}: {v}"));
        }
        graph.insert(
            name.to_owned(),
            json!({
                "features": features.len(),
                "optional_capabilities": optional.values().cloned().collect::<Vec<_>>(),
                "capability_features": capability_features(&features),
                "violations": violations,
            }),
        );
    }

    let facade_optional = optional_dependencies(facade);
    let mut expected: Vec<String> = facade_optional
        .values()
        .filter(|n| n.starts_with("axvora-"))
        .map(|n| n.replace('-', "_"))
        .collect();
    expected.sort();
    let facade_dir = root.join(FACADE_SRC);
    let mut files: Vec<String> = fs::read_dir(&facade_dir)
        .map_err(|e| format!("read {FACADE_SRC}: {e}"))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let source = fs::read_to_string(facade_dir.join("lib.rs")).map_err(|e| e.to_string())?;
    let mut source_violations = check_facade_source(&source, &files, &expected);
    let direct_facade: HashSet<String> = facade["dependencies"]
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter(|d| {
            d["name"]
                .as_str()
                .map(|n| n.starts_with("axvora-"))
                .unwrap_or(false)
                && d["optional"].as_bool() != Some(true)
        })
        .filter_map(|d| d["name"].as_str().map(str::to_owned))
        .collect();
    let foundational: HashSet<_> = FOUNDATIONAL.iter().map(|s| (*s).to_owned()).collect();
    let mut hard: Vec<_> = direct_facade.difference(&foundational).cloned().collect();
    hard.sort();
    for crate_name in hard {
        source_violations.push(format!(
            "capability `{crate_name}` is a hard dependency; capabilities must stay optional"
        ));
    }
    for v in &source_violations {
        failures.push(format!("facade: {v}"));
    }
    let facade_composition = json!({
        "source_files": files.iter().map(|n| format!("crates/axvora/src/{n}")).collect::<Vec<_>>(),
        "capability_re_exports": expected.len(),
        "implemented_items": if source_violations.is_empty() { Value::from(0) } else { Value::from("see violations") },
        "violations": source_violations,
    });

    let mut isolated = serde_json::Map::new();
    let mut combined_builds = Vec::new();
    if build {
        for package in [facade, cli] {
            let name = package["name"].as_str().unwrap_or_default();
            let features_map_v = features_map(package);
            let optional = optional_dependencies(package);
            let mut features = capability_features(&features_map_v);
            if name == FACADE {
                let mut set: BTreeSet<_> = features.into_iter().collect();
                set.insert("full".into());
                if let Some(entries) = features_map_v.get("full") {
                    for entry in entries {
                        if features_map_v.contains_key(entry) {
                            set.insert(entry.clone());
                        }
                    }
                }
                features = set.into_iter().collect();
            }
            let mut results = Vec::new();
            let mut total_seconds = 0.0;
            for feature in &features {
                let result = cargo_check(root, name, Some(feature));
                let mut expected_direct =
                    expected_direct_capabilities(&features_map_v, &optional, feature);
                expected_direct.insert("axvora-core".into());
                expected_direct.insert("axvora-host".into());
                expected_direct.insert("axvora-db".into());
                expected_direct.retain(|c| c.starts_with("axvora-"));
                let actual_direct =
                    direct_axvora_dependencies(root, name, Some(feature)).unwrap_or_default();
                let minimality =
                    check_direct_dependencies(feature, &expected_direct, &actual_direct);
                for v in &minimality {
                    failures.push(format!("{name}: {v}"));
                }
                if result["exit"].as_i64().unwrap_or(1) != 0 {
                    failures.push(format!(
                        "{name}: feature `{feature}` does not build in isolation"
                    ));
                }
                total_seconds += result["seconds"].as_f64().unwrap_or(0.0);
                let unexpected: Vec<_> = minimality
                    .into_iter()
                    .filter(|v| v.contains("unexpectedly activates"))
                    .collect();
                results.push(json!({
                    "feature": feature,
                    "exit": result["exit"],
                    "seconds": result["seconds"],
                    "unexpected_dependencies": unexpected,
                    "stderr_tail": result["stderr_tail"],
                }));
            }
            isolated.insert(
                name.to_owned(),
                json!({
                    "command": format!("cargo check -p {name} --no-default-features --features <feature>"),
                    "results": results,
                    "total_seconds": (total_seconds * 100.0).round() / 100.0,
                }),
            );
            let combined = cargo_all_features(root, name);
            if combined["exit"].as_i64().unwrap_or(1) != 0 {
                failures.push(format!(
                    "{name}: combined build failed ({})",
                    combined["command"].as_str().unwrap_or("")
                ));
            }
            combined_builds.push(combined);
        }
    }

    let mut package_tests = Vec::new();
    if tests {
        for package in [FACADE, CLI] {
            let result = cargo_test_pkg(root, package);
            if result["exit"].as_i64().unwrap_or(1) != 0 {
                failures.push(format!("{package}: package test suite failed"));
            }
            package_tests.push(result);
        }
    }

    let isolated_features: usize = isolated
        .values()
        .map(|v| v["results"].as_array().map(|a| a.len()).unwrap_or(0))
        .sum();

    Ok(json!({
        "schema": SCHEMA,
        "requirement": "V-EVID-01",
        "title": "Modularity evidence",
        "repo": "axvora",
        "generated_at": generated_at,
        "revision": git_revision(root),
        "toolchain": toolchain(root),
        "feature_graph": graph,
        "facade_composition": facade_composition,
        "isolated_builds": isolated,
        "combined_builds": combined_builds,
        "package_tests": package_tests,
        "summary": {
            "status": if failures.is_empty() { "pass" } else { "fail" },
            "isolated_features": isolated_features,
            "combined_builds": combined_builds.len(),
            "package_tests": package_tests.len(),
            "failures": failures,
        }
    }))
}

fn print_summary(evidence: &Value) {
    let graph = evidence["feature_graph"]
        .as_object()
        .map(|o| o.len())
        .unwrap_or(0);
    println!("feature graph: {graph} packages");
    let facade = &evidence["facade_composition"];
    println!(
        "facade composition: {} capability re-exports, {} violations",
        facade["capability_re_exports"],
        facade["violations"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0)
    );
    if let Some(isolated) = evidence["isolated_builds"].as_object() {
        for (package, builds) in isolated {
            let results = builds["results"].as_array().cloned().unwrap_or_default();
            let failed: Vec<_> = results
                .iter()
                .filter(|item| item["exit"].as_i64().unwrap_or(0) != 0)
                .collect();
            println!(
                "isolated builds: {package}: {} features, {} failed",
                results.len(),
                failed.len()
            );
            for item in failed {
                println!("  failed: {}", item["feature"]);
            }
        }
    }
    if let Some(combined) = evidence["combined_builds"].as_array() {
        for item in combined {
            let cmd = item["command"].as_str().unwrap_or("");
            let short = cmd.split_whitespace().skip(2).collect::<Vec<_>>().join(" ");
            println!("combined build: {short}: exit {}", item["exit"]);
        }
    }
    if let Some(tests) = evidence["package_tests"].as_array() {
        for test in tests {
            println!(
                "package test: {} --all-features: exit {}",
                test["package"], test["exit"]
            );
        }
    }
    let summary = &evidence["summary"];
    println!("summary: {}", summary["status"]);
    if let Some(failures) = summary["failures"].as_array() {
        for failure in failures {
            println!("  - {failure}");
        }
    }
}

fn run_self_test() -> Result<String, String> {
    let mut cases: Vec<(String, bool, Vec<String>)> = Vec::new();
    let mut record = |name: &str, expected_clean: bool, violations: Vec<String>| {
        let clean = violations.is_empty();
        cases.push((name.to_owned(), clean == expected_clean, violations));
    };

    let mut clean_features = BTreeMap::new();
    clean_features.insert("default".into(), vec![]);
    clean_features.insert("ai".into(), vec!["dep:axvora-ai".into()]);
    clean_features.insert("api".into(), vec!["dep:axvora-api".into()]);
    clean_features.insert("ai-mcp".into(), vec!["ai".into(), "axvora-ai/mcp".into()]);
    clean_features.insert("full".into(), vec!["ai".into(), "api".into()]);
    let mut optional = BTreeMap::new();
    optional.insert("axvora-ai".into(), "axvora-ai".into());
    optional.insert("axvora-api".into(), "axvora-api".into());
    // Python defaults known_packages to the optional dep keys when omitted.
    let known: HashSet<String> = optional.keys().cloned().collect();

    record(
        "feature graph: clean",
        true,
        check_feature_graph(&clean_features, &optional, &known),
    );

    let mut leak = clean_features.clone();
    leak.insert("default".into(), vec!["api".into()]);
    // default reaches optional via feature name "api" which activates dep — need dep in closure
    // Python: default: ["api"] means closure includes api which has dep:axvora-api
    // Our check looks for dep: in features reached by default closure — api feature has dep:
    // Wait, we iterate entries of features in default_closure and look for dep: prefix.
    // default closure includes "default" and "api". api has dep:axvora-api. So we should flag it.
    record(
        "feature graph: default leaks a capability",
        false,
        check_feature_graph(&leak, &optional, &known),
    );

    let mut two_owners = clean_features.clone();
    two_owners.insert("api-extra".into(), vec!["dep:axvora-api".into()]);
    record(
        "feature graph: two owners for one capability",
        false,
        check_feature_graph(&two_owners, &optional, &known),
    );

    let mut full_miss = clean_features.clone();
    full_miss.insert("full".into(), vec!["ai".into()]);
    record(
        "feature graph: full misses a capability",
        false,
        check_feature_graph(&full_miss, &optional, &known),
    );

    let mut cycle_features = clean_features.clone();
    cycle_features.insert("ai".into(), vec!["api".into()]);
    cycle_features.insert("api".into(), vec!["ai".into()]);
    record(
        "feature graph: cycle",
        false,
        check_feature_graph(&cycle_features, &optional, &known),
    );

    let expected_crates = vec!["axvora_ai".into(), "axvora_api".into()];
    let clean_source = "//! facade\n\
pub use axvora_ai as ai;\n\
#[cfg(feature = \"api\")]\n\
pub use axvora_api as api;\n\
pub type Result<T> = std::result::Result<T, HostError>;\n\
pub fn builder() -> AxvoraBuilder { AxvoraBuilder::new() }\n\
#[cfg(test)]\n\
mod tests { impl Marker for Thing {} }\n";

    record(
        "facade source: clean",
        true,
        check_facade_source(clean_source, &["lib.rs".into()], &expected_crates),
    );
    record(
        "facade source: reimplemented struct",
        false,
        check_facade_source(
            &(clean_source.to_owned() + "pub struct LocalAi;\n"),
            &["lib.rs".into()],
            &expected_crates,
        ),
    );
    record(
        "facade source: impl block",
        false,
        check_facade_source(
            &(clean_source.to_owned() + "impl LocalAi { pub fn run(&self) {} }\n"),
            &["lib.rs".into()],
            &expected_crates,
        ),
    );
    record(
        "facade source: duplicate alias",
        false,
        check_facade_source(
            "pub use axvora_ai as ai;\npub use axvora_api as ai;\n",
            &["lib.rs".into()],
            &expected_crates,
        ),
    );
    record(
        "facade source: capability re-exported twice",
        false,
        check_facade_source(
            "pub use axvora_ai as ai;\npub use axvora_ai as other;\n",
            &["lib.rs".into()],
            &expected_crates,
        ),
    );
    record(
        "facade source: missing capability re-export",
        false,
        check_facade_source(
            "pub use axvora_ai as ai;\n",
            &["lib.rs".into()],
            &expected_crates,
        ),
    );
    record(
        "facade source: extra implementation file",
        false,
        check_facade_source(
            clean_source,
            &["lib.rs".into(), "ai.rs".into()],
            &expected_crates,
        ),
    );

    let mut expected = HashSet::new();
    expected.insert("axvora-core".into());
    expected.insert("axvora-ai".into());
    let mut actual = expected.clone();
    record(
        "direct dependencies: minimal",
        true,
        check_direct_dependencies("ai", &expected, &actual),
    );
    actual.insert("axvora-api".into());
    record(
        "direct dependencies: capability leak",
        false,
        check_direct_dependencies("ai", &expected, &actual),
    );
    let mut missing_actual = HashSet::new();
    missing_actual.insert("axvora-core".into());
    record(
        "direct dependencies: declared capability missing",
        false,
        check_direct_dependencies("ai", &expected, &missing_actual),
    );

    let mut failed = Vec::new();
    for (name, ok, detail) in &cases {
        println!("[{}] {name}", if *ok { "ok" } else { "FAIL" });
        if !ok {
            println!("       unexpected result: {detail:?}");
            failed.push(name.clone());
        }
    }
    if !failed.is_empty() {
        return Err(format!("self-test: {} detector(s) failed", failed.len()));
    }
    println!(
        "self-test: {} detectors reject their synthetic violation",
        cases.len()
    );
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_passes() {
        run_self_test().expect("modularity self-test");
    }
}
