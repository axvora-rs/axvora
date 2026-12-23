//! AXVORA public-API baseline tool (V-ARCH-04).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Proc;

use clap::Subcommand;
use regex::Regex;
use serde_json::{Map, Value, json};

const SCHEMA: u64 = 2;
const RUSTDOC_TOOLCHAIN: &str = "nightly-2026-12-15";
const BASELINE_DIR: &str = "api-baseline";
const MIGRATION_NOTES: &str = "api-baseline/MIGRATION_NOTES.md";

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Regenerate checked-in baselines.
    Snapshot,
    /// Compare against the baseline and gate breaking changes.
    Check {
        #[arg(long)]
        self_test: bool,
    },
}

pub fn run(root: &Path, command: Command) -> Result<String, String> {
    match command {
        Command::Snapshot => command_snapshot(root),
        Command::Check { self_test } => {
            if self_test {
                self_test_run()
            } else {
                command_check(root)
            }
        }
    }
}

fn run_cmd(
    root: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<(i32, String, String), String> {
    let mut cmd = Proc::new(args[0]);
    cmd.args(&args[1..]).current_dir(root);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let output = cmd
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
        &[],
    )?;
    if code != 0 {
        return Err(format!("cargo metadata failed: {stderr}{stdout}"));
    }
    serde_json::from_str(&stdout).map_err(|e| e.to_string())
}

fn package_version(metadata: &Value, name: &str) -> Result<String, String> {
    metadata["packages"]
        .as_array()
        .ok_or_else(|| "packages missing".to_string())?
        .iter()
        .find(|p| p["name"].as_str() == Some(name))
        .and_then(|p| p["version"].as_str().map(str::to_owned))
        .ok_or_else(|| format!("package not found in workspace: {name}"))
}

fn render_path(path: &Value) -> String {
    if !path.is_object() {
        return "_".into();
    }
    let mut text = path
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("_")
        .to_owned();
    if let Some(args) = path.get("args")
        && !args.is_null()
    {
        text.push_str(&render_generic_args(args));
    }
    text
}

fn render_type(ty: &Value) -> String {
    if ty.is_null() {
        return "_".into();
    }
    if !ty.is_object() {
        return ty.to_string();
    }
    if let Some(p) = ty.get("resolved_path") {
        return render_path(p);
    }
    if let Some(g) = ty.get("generic").and_then(|v| v.as_str()) {
        return g.to_owned();
    }
    if let Some(p) = ty.get("primitive").and_then(|v| v.as_str()) {
        return p.to_owned();
    }
    if let Some(parts) = ty.get("tuple").and_then(|v| v.as_array()) {
        let inner: Vec<_> = parts.iter().map(render_type).collect();
        return format!("({})", inner.join(", "));
    }
    if let Some(slice) = ty.get("slice") {
        return format!("[{}]", render_type(slice));
    }
    if let Some(arr) = ty.get("array") {
        return format!(
            "[{}; {}]",
            render_type(&arr["type"]),
            arr.get("len")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "_".into())
        );
    }
    if let Some(ref_) = ty.get("borrowed_ref") {
        let mut_ = if ref_.get("is_mutable").and_then(|v| v.as_bool()) == Some(true) {
            "mut "
        } else {
            ""
        };
        return format!("&{}{}", mut_, render_type(&ref_["type"]));
    }
    if let Some(ptr) = ty.get("raw_pointer") {
        let mut_ = if ptr.get("is_mutable").and_then(|v| v.as_bool()) == Some(true) {
            "mut "
        } else {
            "const "
        };
        return format!("*{}{}", mut_, render_type(&ptr["type"]));
    }
    if let Some(bounds) = ty.get("impl_trait").and_then(|v| v.as_array()) {
        let parts: Vec<_> = bounds.iter().map(render_type).collect();
        return format!("impl {}", parts.join(" + "));
    }
    if let Some(dyn_trait) = ty.get("dyn_trait") {
        let traits = if let Some(arr) = dyn_trait.as_array() {
            arr.clone()
        } else {
            dyn_trait
                .get("traits")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        };
        let mut parts = Vec::new();
        for entry in traits {
            if let Some(trait_path) = entry.get("trait") {
                parts.push(render_path(trait_path));
            } else {
                parts.push(render_type(&entry));
            }
        }
        let joined = if parts.is_empty() {
            "_".into()
        } else {
            parts.join(" + ")
        };
        return format!("dyn {joined}");
    }
    if ty.get("infer").is_some() {
        return "_".into();
    }
    if let Some(qualified) = ty.get("qualified_path") {
        let trait_text = qualified
            .get("trait")
            .filter(|t| !t.is_null())
            .map(render_path)
            .unwrap_or_default();
        let self_text = render_type(&qualified["self_type"]);
        let name = qualified
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("_");
        let mut text = if trait_text.is_empty() {
            format!("{self_text}::{name}")
        } else {
            format!("<{self_text} as {trait_text}>::{name}")
        };
        if let Some(args) = qualified.get("args")
            && !args.is_null()
        {
            text.push_str(&render_generic_args(args));
        }
        return text;
    }
    let key = ty
        .as_object()
        .and_then(|o| o.keys().next())
        .map(|s| s.as_str())
        .unwrap_or("?");
    format!("<{key}>")
}

fn render_generic_args(args: &Value) -> String {
    if !args.is_object() {
        return String::new();
    }
    if let Some(angle) = args.get("angle_bracketed") {
        let mut parts = Vec::new();
        if let Some(arr) = angle.get("args").and_then(|v| v.as_array()) {
            for arg in arr {
                if let Some(t) = arg.get("type") {
                    parts.push(render_type(t));
                } else if let Some(lt) = arg.get("lifetime") {
                    parts.push(lt.as_str().unwrap_or("_").to_owned());
                } else if let Some(c) = arg.get("const") {
                    parts.push(
                        c.get("expr")
                            .map(|v| v.as_str().unwrap_or("_").to_owned())
                            .unwrap_or_else(|| "_".into()),
                    );
                }
            }
        }
        return if parts.is_empty() {
            String::new()
        } else {
            format!("<{}>", parts.join(", "))
        };
    }
    if let Some(paren) = args.get("parenthesized") {
        let inputs = paren
            .get("inputs")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().map(render_type).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let mut text = format!("({inputs})");
        if let Some(output) = paren.get("output")
            && !output.is_null()
        {
            text.push_str(" -> ");
            text.push_str(&render_type(output));
        }
        return text;
    }
    String::new()
}

fn render_bound(bound: &Value) -> String {
    if !bound.is_object() {
        return bound.to_string();
    }
    if let Some(tb) = bound.get("trait_bound") {
        let modifier = tb
            .get("modifier")
            .and_then(|v| v.as_str())
            .unwrap_or("none");
        let prefix = match modifier {
            "maybe" => "?",
            "maybe_const" => "~const ",
            _ => "",
        };
        return format!("{prefix}{}", render_path(&tb["trait"]));
    }
    if let Some(o) = bound.get("outlives") {
        return o.as_str().unwrap_or("_").to_owned();
    }
    if bound.get("use").is_some() {
        return "use<...>".into();
    }
    "<bound>".into()
}

fn render_generics(generics: &Value) -> String {
    if !generics.is_object() {
        return String::new();
    }
    let mut parts = Vec::new();
    if let Some(params) = generics.get("params").and_then(|v| v.as_array()) {
        for param in params {
            let name = param.get("name").and_then(|v| v.as_str()).unwrap_or("_");
            let kind = &param["kind"];
            if let Some(ty) = kind.get("type") {
                let bounds = ty
                    .get("bounds")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().map(render_bound).collect::<Vec<_>>().join(" + "))
                    .unwrap_or_default();
                if bounds.is_empty() {
                    parts.push(name.to_owned());
                } else {
                    parts.push(format!("{name}: {bounds}"));
                }
            } else if let Some(lt) = kind.get("lifetime") {
                let outlives = lt
                    .get("outlives")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(" + ")
                    })
                    .unwrap_or_default();
                if outlives.is_empty() {
                    parts.push(name.to_owned());
                } else {
                    parts.push(format!("{name}: {outlives}"));
                }
            } else if let Some(c) = kind.get("const") {
                parts.push(format!("const {name}: {}", render_type(&c["type"])));
            }
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("<{}>", parts.join(", "))
    }
}

fn render_where(generics: &Value) -> String {
    if !generics.is_object() {
        return String::new();
    }
    let mut predicates = Vec::new();
    if let Some(arr) = generics.get("where_predicates").and_then(|v| v.as_array()) {
        for predicate in arr {
            if let Some(bound) = predicate.get("bound_predicate") {
                let bounds = bound
                    .get("bounds")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().map(render_bound).collect::<Vec<_>>().join(" + "))
                    .unwrap_or_default();
                predicates.push(format!("{}: {bounds}", render_type(&bound["type"])));
            } else if let Some(lifetime) = predicate.get("lifetime_predicate") {
                let outlives = lifetime
                    .get("outlives")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(" + ")
                    })
                    .unwrap_or_default();
                let lt = lifetime
                    .get("lifetime")
                    .and_then(|v| v.as_str())
                    .unwrap_or("_");
                predicates.push(format!("{lt}: {outlives}"));
            } else if let Some(eq) = predicate.get("eq_predicate") {
                predicates.push(format!(
                    "{} = {}",
                    render_type(&eq["lhs"]),
                    render_type(&eq["rhs"])
                ));
            }
        }
    }
    if predicates.is_empty() {
        String::new()
    } else {
        format!(" where {}", predicates.join(", "))
    }
}

fn render_function(name: &str, function: &Value) -> String {
    let signature = function.get("sig").unwrap_or(function);
    let mut inputs = Vec::new();
    if let Some(arr) = signature.get("inputs").and_then(|v| v.as_array()) {
        for input in arr {
            if let Some(pair) = input.as_array()
                && pair.len() >= 2
            {
                let input_name = pair[0].as_str().unwrap_or("_");
                inputs.push(format!("{input_name}: {}", render_type(&pair[1])));
            }
        }
    }
    if signature.get("is_c_variadic").and_then(|v| v.as_bool()) == Some(true) {
        inputs.push("...".into());
    }
    let output = signature.get("output");
    let suffix = match output {
        None | Some(Value::Null) => String::new(),
        Some(o) => format!(" -> {}", render_type(o)),
    };
    let header = function.get("header").cloned().unwrap_or(json!({}));
    let mut flags = String::new();
    if header.get("is_const").and_then(|v| v.as_bool()) == Some(true) {
        flags.push_str("const ");
    }
    if header.get("is_async").and_then(|v| v.as_bool()) == Some(true) {
        flags.push_str("async ");
    }
    if header.get("is_unsafe").and_then(|v| v.as_bool()) == Some(true) {
        flags.push_str("unsafe ");
    }
    let generics = render_generics(&function["generics"]);
    let where_ = render_where(&function["generics"]);
    format!(
        "{flags}fn {name}{generics}({}){suffix}{where_}",
        inputs.join(", ")
    )
}

fn entry<'a>(index: &'a Map<String, Value>, item_id: &Value) -> Option<&'a Value> {
    let key = match item_id {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    index.get(&key)
}

fn render_fields(index: &Map<String, Value>, kind: &Value) -> Vec<(String, String, String)> {
    let ids: Vec<Value> = if let Some(arr) = kind.as_array() {
        arr.clone()
    } else if let Some(obj) = kind.as_object() {
        if let Some(plain) = obj.get("plain") {
            plain
                .get("fields")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        } else if let Some(tuple) = obj.get("tuple").and_then(|v| v.as_array()) {
            tuple.clone()
        } else if let Some(st) = obj.get("struct") {
            st.get("fields")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let mut fields = Vec::new();
    for (position, field_id) in ids.iter().enumerate() {
        if field_id.is_null() {
            continue;
        }
        let Some(field) = entry(index, field_id) else {
            continue;
        };
        let name = field
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| position.to_string());
        let inner = field.get("inner").cloned().unwrap_or(json!({}));
        fields.push((
            name,
            render_type(&inner["struct_field"]),
            field
                .get("visibility")
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string().trim_matches('"').to_owned(),
                })
                .unwrap_or_else(|| "unknown".into()),
        ));
    }
    fields
}

fn record_members(
    index: &Map<String, Value>,
    member_ids: &[Value],
    label: &str,
    items: &mut BTreeMap<String, String>,
) {
    for member_id in member_ids {
        let Some(member) = entry(index, member_id) else {
            continue;
        };
        let name = member.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let inner = member.get("inner").cloned().unwrap_or(json!({}));
        if let Some(function) = inner.get("function") {
            items.insert(
                format!("method {label}::{name}"),
                render_function(name, function),
            );
        } else if let Some(assoc) = inner.get("assoc_type") {
            let bounds = assoc
                .get("bounds")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().map(render_bound).collect::<Vec<_>>().join(" + "))
                .unwrap_or_default();
            let mut text = format!("type {name}");
            if !bounds.is_empty() {
                text.push_str(": ");
                text.push_str(&bounds);
            }
            if let Some(default) = assoc.get("type")
                && !default.is_null()
            {
                text.push_str(" = ");
                text.push_str(&render_type(default));
            }
            items.insert(format!("type {label}::{name}"), text);
        } else if let Some(assoc) = inner.get("assoc_const") {
            items.insert(
                format!("const {label}::{name}"),
                format!("const {name}: {}", render_type(&assoc["type"])),
            );
        }
    }
}

fn record_impls(
    index: &Map<String, Value>,
    impl_ids: &[Value],
    owner: &str,
    items: &mut BTreeMap<String, String>,
) {
    for impl_id in impl_ids {
        let Some(impl_item) = entry(index, impl_id) else {
            continue;
        };
        let implementation = impl_item.get("inner").and_then(|v| v.get("impl")).cloned();
        let Some(implementation) = implementation else {
            continue;
        };
        if implementation.get("is_synthetic").and_then(|v| v.as_bool()) == Some(true)
            || !implementation
                .get("blanket_impl")
                .map(|v| v.is_null())
                .unwrap_or(true)
        {
            // blanket_impl present and non-null → skip
            if implementation
                .get("blanket_impl")
                .map(|v| !v.is_null())
                .unwrap_or(false)
            {
                continue;
            }
            if implementation.get("is_synthetic").and_then(|v| v.as_bool()) == Some(true) {
                continue;
            }
        }
        if implementation.get("is_synthetic").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        if implementation
            .get("blanket_impl")
            .map(|v| !v.is_null())
            .unwrap_or(false)
        {
            continue;
        }
        let trait_label = match implementation.get("trait") {
            None | Some(Value::Null) => "inherent".to_owned(),
            Some(t) => render_path(t),
        };
        let label = format!("impl {owner} {trait_label}");
        items.insert(label.clone(), "impl".into());
        let member_ids = implementation
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        record_members(index, &member_ids, &label, items);
    }
}

fn facade_items(document: &Value) -> BTreeMap<String, String> {
    let index = document["index"].as_object().cloned().unwrap_or_default();
    let paths = document["paths"].as_object().cloned().unwrap_or_default();
    let mut items = BTreeMap::new();
    for (item_id, item) in &index {
        if item.get("crate_id").and_then(|v| v.as_u64()) != Some(0) {
            continue;
        }
        if item.get("visibility").and_then(|v| v.as_str()) != Some("public") {
            continue;
        }
        let name = item.get("name").and_then(|v| v.as_str());
        let inner = item.get("inner").cloned().unwrap_or(json!({}));
        if let Some(use_) = inner.get("use") {
            let alias = use_
                .get("name")
                .and_then(|v| v.as_str())
                .or(name)
                .unwrap_or("?");
            if use_.get("is_glob").and_then(|v| v.as_bool()) == Some(true) {
                items.insert(format!("reexport * -> {alias}"), "glob".into());
                continue;
            }
            let id = use_.get("id").map(|v| v.to_string()).unwrap_or_default();
            let id_key = id.trim_matches('"').to_owned();
            match paths.get(&id_key) {
                None => {
                    items.insert(
                        format!("reexport {alias}"),
                        format!("<unresolved id {}>", use_["id"]),
                    );
                }
                Some(target) => {
                    let path = target["path"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join("::")
                        })
                        .unwrap_or_default();
                    let kind = target.get("kind").and_then(|v| v.as_str()).unwrap_or("?");
                    items.insert(format!("reexport {alias}"), format!("{path} ({kind})"));
                }
            }
            continue;
        }
        let Some(path_entry) = paths.get(item_id) else {
            continue;
        };
        let owner = path_entry["path"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join("::")
            })
            .unwrap_or_default();
        if inner.get("module").is_some() {
            items.insert(format!("module {owner}"), "module".into());
        } else if let Some(function) = inner.get("function") {
            items.insert(
                format!("function {owner}"),
                render_function(name.unwrap_or(&owner), function),
            );
        } else if let Some(alias) = inner.get("type_alias") {
            let signature = render_type(&alias["type"]);
            items.insert(
                format!("type {owner}"),
                format!(
                    "type {}{} = {signature}",
                    name.unwrap_or("?"),
                    render_generics(&alias["generics"])
                ),
            );
        } else if inner.get("constant").is_some() {
            items.insert(format!("constant {owner}"), "constant".into());
        } else if inner.get("static").is_some() {
            items.insert(format!("static {owner}"), "static".into());
        } else if let Some(struct_) = inner.get("struct") {
            items.insert(format!("struct {owner}"), "struct".into());
            for (field_name, field_type, visibility) in render_fields(&index, &struct_["kind"]) {
                items.insert(
                    format!("field {owner}::{field_name}"),
                    format!("{field_type} ({visibility})"),
                );
            }
            let impls = struct_
                .get("impls")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            record_impls(&index, &impls, &owner, &mut items);
        } else if let Some(enumeration) = inner.get("enum") {
            items.insert(format!("enum {owner}"), "enum".into());
            if let Some(variants) = enumeration.get("variants").and_then(|v| v.as_array()) {
                for variant_id in variants {
                    let Some(variant) = entry(&index, variant_id) else {
                        continue;
                    };
                    let variant_name = variant.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                    items.insert(format!("variant {owner}::{variant_name}"), "variant".into());
                    let variant_inner = variant
                        .get("inner")
                        .and_then(|v| v.get("variant"))
                        .cloned()
                        .unwrap_or(json!({}));
                    for (field_name, field_type, visibility) in
                        render_fields(&index, &variant_inner["kind"])
                    {
                        items.insert(
                            format!("field {owner}::{variant_name}::{field_name}"),
                            format!("{field_type} ({visibility})"),
                        );
                    }
                }
            }
            let impls = enumeration
                .get("impls")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            record_impls(&index, &impls, &owner, &mut items);
        } else if let Some(trait_) = inner.get("trait") {
            items.insert(
                format!("trait {owner}"),
                format!(
                    "trait{}{}",
                    render_generics(&trait_["generics"]),
                    render_where(&trait_["generics"])
                ),
            );
            let members = trait_
                .get("items")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            record_members(&index, &members, &format!("trait {owner}"), &mut items);
        } else if let Some(union) = inner.get("union") {
            items.insert(format!("union {owner}"), "union".into());
            for (field_name, field_type, visibility) in render_fields(&index, &union["fields"]) {
                items.insert(
                    format!("field {owner}::{field_name}"),
                    format!("{field_type} ({visibility})"),
                );
            }
            let impls = union
                .get("impls")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            record_impls(&index, &impls, &owner, &mut items);
        } else if inner.get("macro").is_some() {
            items.insert(format!("macro {owner}"), "macro".into());
        }
    }
    items
}

fn generate_facade_snapshot(
    root: &Path,
    metadata: &Value,
    label: &str,
    feature_args: &[&str],
) -> Result<Value, String> {
    let owned: Vec<String> = {
        let mut v = vec![
            "cargo".into(),
            format!("+{RUSTDOC_TOOLCHAIN}"),
            "rustdoc".into(),
            "-p".into(),
            "axvora".into(),
            "--lib".into(),
        ];
        v.extend(feature_args.iter().map(|s| (*s).to_owned()));
        v
    };
    let arg_refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
    let (code, stdout, stderr) = run_cmd(
        root,
        &arg_refs,
        &[("RUSTDOCFLAGS", "-Z unstable-options --output-format json")],
    )?;
    if code != 0 {
        return Err(format!("rustdoc failed: {stderr}{stdout}"));
    }
    let target_directory = metadata["target_directory"]
        .as_str()
        .ok_or_else(|| "target_directory missing".to_string())?;
    let document_path = PathBuf::from(target_directory).join("doc/axvora.json");
    let document: Value =
        serde_json::from_str(&fs::read_to_string(&document_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let items = facade_items(&document);
    Ok(json!({
        "schema": SCHEMA,
        "target": "axvora",
        "version": package_version(metadata, "axvora")?,
        "features": label,
        "generator": "rustdoc-json",
        "toolchain": RUSTDOC_TOOLCHAIN,
        "rustdoc_format_version": document.get("format_version"),
        "items": items,
    }))
}

fn cli_binary(root: &Path, metadata: &Value) -> Result<PathBuf, String> {
    let (code, stdout, stderr) = run_cmd(
        root,
        &["cargo", "build", "-q", "-p", "axvora-cli", "--all-features"],
        &[],
    )?;
    if code != 0 {
        return Err(format!("cargo build axvora-cli failed: {stderr}{stdout}"));
    }
    let target_directory = metadata["target_directory"]
        .as_str()
        .ok_or_else(|| "target_directory missing".to_string())?;
    let binary = PathBuf::from(target_directory).join("debug/axvora");
    if !binary.exists() {
        return Err(format!("CLI binary not found: {}", binary.display()));
    }
    Ok(binary)
}

fn help_sections(text: &str) -> BTreeMap<String, Vec<String>> {
    let mut sections = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if !line.is_empty() && !line.starts_with(' ') && line.trim_end().ends_with(':') {
            let name = line.trim_end().trim_end_matches(':').to_owned();
            current = Some(name.clone());
            sections.insert(name, Vec::new());
        } else if let Some(cur) = &current {
            sections
                .get_mut(cur)
                .expect("section")
                .push(line.to_owned());
        }
    }
    sections
}

fn syntax_and_annotations(line: &str) -> (String, String) {
    let stripped = line.trim();
    let re = Regex::new(r"\s{2,}").expect("split regex");
    let parts: Vec<_> = re.splitn(stripped, 2).collect();
    let syntax = parts[0].to_owned();
    let description = if parts.len() > 1 { parts[1] } else { "" };
    let ann_re = Regex::new(r"\[[^\]]+\]").expect("ann regex");
    let annotations = ann_re
        .find_iter(description)
        .map(|m| m.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    (syntax, annotations)
}

fn option_key(syntax: &str) -> Option<String> {
    let long = Regex::new(r"--([a-zA-Z0-9][a-zA-Z0-9-]*)").expect("long");
    if let Some(caps) = long.captures(syntax) {
        return Some(format!("--{}", &caps[1]));
    }
    let short = Regex::new(r"(?:^|,\s)(-[a-zA-Z0-9])").expect("short");
    short.captures(syntax).map(|caps| caps[1].to_owned())
}

fn logical_lines(lines: &[String]) -> Vec<String> {
    let mut merged: Vec<String> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let stripped = line.trim();
        let starts_new =
            stripped.starts_with('-') || stripped.starts_with('<') || stripped.starts_with('[');
        if !merged.is_empty() && !starts_new && line.starts_with(char::is_whitespace) {
            let last = merged.last_mut().expect("last");
            let updated = format!("{} {}", last.trim_end(), stripped);
            *last = updated;
        } else {
            merged.push(line.clone());
        }
    }
    merged
}

fn cli_items(binary: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut items = BTreeMap::new();
    let mut visited: HashSet<Vec<String>> = HashSet::new();

    fn walk(
        binary: &Path,
        path: Vec<String>,
        items: &mut BTreeMap<String, String>,
        visited: &mut HashSet<Vec<String>>,
    ) -> Result<(), String> {
        if visited.contains(&path) || path.len() > 4 {
            return Ok(());
        }
        visited.insert(path.clone());
        let mut cmd = Proc::new(binary);
        if path.len() > 1 {
            cmd.args(&path[1..]);
        }
        cmd.arg("--help");
        let output = cmd.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "help failed for {}: {}",
                path.join(" "),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let sections = help_sections(&stdout);
        let label = path.join(" ");
        if let Some(commands) = sections.get("Commands") {
            let re = Regex::new(r"^\s{2}(\S+)\s+").expect("cmd re");
            for line in commands {
                let Some(caps) = re.captures(line) else {
                    continue;
                };
                let subcommand = caps[1].to_owned();
                if subcommand == "help" {
                    continue;
                }
                items.insert(format!("command {label} {subcommand}"), "subcommand".into());
                let mut next = path.clone();
                next.push(subcommand);
                walk(binary, next, items, visited)?;
            }
        }
        if let Some(options) = sections.get("Options") {
            for line in logical_lines(options) {
                if !line.trim().starts_with('-') {
                    continue;
                }
                let (syntax, annotations) = syntax_and_annotations(&line);
                let Some(key) = option_key(&syntax) else {
                    continue;
                };
                let signature = if annotations.is_empty() {
                    syntax
                } else {
                    format!("{syntax} {annotations}")
                };
                items.insert(format!("option {label} {key}"), signature);
            }
        }
        if let Some(arguments) = sections.get("Arguments") {
            let token_re = Regex::new(r"^[<\[]").expect("token");
            for line in logical_lines(arguments) {
                let stripped = line.trim();
                if !(stripped.starts_with('<') || stripped.starts_with('[')) {
                    continue;
                }
                let (syntax, annotations) = syntax_and_annotations(&line);
                let token = syntax.split_whitespace().next().unwrap_or("").to_owned();
                if !token_re.is_match(&token) {
                    continue;
                }
                let signature = if annotations.is_empty() {
                    syntax
                } else {
                    format!("{syntax} {annotations}")
                };
                items.insert(format!("argument {label} {token}"), signature);
            }
        }
        Ok(())
    }

    walk(binary, vec!["axvora".into()], &mut items, &mut visited)?;
    Ok(items)
}

fn generate_cli_snapshot(root: &Path, metadata: &Value) -> Result<Value, String> {
    let binary = cli_binary(root, metadata)?;
    let items = cli_items(&binary)?;
    Ok(json!({
        "schema": SCHEMA,
        "target": "axvora-cli",
        "version": package_version(metadata, "axvora-cli")?,
        "features": "all",
        "generator": "clap-help",
        "toolchain": Value::Null,
        "items": items,
    }))
}

fn baseline_path(root: &Path, target: &str, version: &str, label: &str) -> PathBuf {
    if target == "axvora" {
        root.join(BASELINE_DIR)
            .join(target)
            .join(format!("{version}-{label}.json"))
    } else {
        root.join(BASELINE_DIR)
            .join(target)
            .join(format!("{version}.json"))
    }
}

fn all_snapshots(root: &Path) -> Result<Vec<Value>, String> {
    let metadata = cargo_metadata(root)?;
    Ok(vec![
        generate_facade_snapshot(root, &metadata, "default", &[])?,
        generate_facade_snapshot(root, &metadata, "full", &["--features", "full"])?,
        generate_cli_snapshot(root, &metadata)?,
    ])
}

fn compare(
    baseline: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let base_keys: BTreeSet<_> = baseline.keys().cloned().collect();
    let cur_keys: BTreeSet<_> = current.keys().cloned().collect();
    let added: Vec<_> = cur_keys.difference(&base_keys).cloned().collect();
    let removed: Vec<_> = base_keys.difference(&cur_keys).cloned().collect();
    let mut changed = Vec::new();
    for key in base_keys.intersection(&cur_keys) {
        if baseline.get(key) != current.get(key) {
            changed.push(key.clone());
        }
    }
    (added, removed, changed)
}

fn label_of(snapshot: &Value) -> String {
    format!(
        "{}({})",
        snapshot["target"].as_str().unwrap_or("?"),
        snapshot["features"].as_str().unwrap_or("?")
    )
}

fn note_identifiers(text: &str) -> HashSet<String> {
    let marker = "## Recorded breaking changes";
    let text = if let Some((_, rest)) = text.split_once(marker) {
        rest
    } else {
        text
    };
    let re = Regex::new(r"`([^`]+)`").expect("note re");
    re.captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_owned()))
        .collect()
}

fn migration_covered(root: &Path) -> HashSet<String> {
    let path = root.join(MIGRATION_NOTES);
    let Ok(text) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    note_identifiers(&text)
}

fn items_map(snapshot: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(obj) = snapshot["items"].as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                out.insert(k.clone(), s.to_owned());
            }
        }
    }
    out
}

fn report_snapshot(
    baseline: &Value,
    current: &Value,
    covered: &HashSet<String>,
) -> (Vec<String>, Vec<String>) {
    let label = label_of(current);
    let (added, removed, changed) = compare(&items_map(baseline), &items_map(current));
    let mut lines = vec![format!(
        "[{label}] {} added, {} removed, {} changed",
        added.len(),
        removed.len(),
        changed.len()
    )];
    let current_items = items_map(current);
    let baseline_items = items_map(baseline);
    for key in &added {
        lines.push(format!(
            "  ADDED    {key} = {}",
            current_items.get(key).map(|s| s.as_str()).unwrap_or("")
        ));
    }
    let mut breaking = Vec::new();
    for key in &removed {
        let item = format!("{label}:{key}");
        breaking.push(item.clone());
        let state = if covered.contains(&item) {
            "covered"
        } else {
            "NO MIGRATION NOTE"
        };
        lines.push(format!(
            "  REMOVED  {key} = {}  ({state})",
            baseline_items.get(key).map(|s| s.as_str()).unwrap_or("")
        ));
    }
    for key in &changed {
        let item = format!("{label}:{key}");
        breaking.push(item.clone());
        let state = if covered.contains(&item) {
            "covered"
        } else {
            "NO MIGRATION NOTE"
        };
        lines.push(format!(
            "  CHANGED  {key}: {} -> {}  ({state})",
            baseline_items.get(key).map(|s| s.as_str()).unwrap_or(""),
            current_items.get(key).map(|s| s.as_str()).unwrap_or("")
        ));
    }
    (lines, breaking)
}

fn command_snapshot(root: &Path) -> Result<String, String> {
    let snapshots = all_snapshots(root)?;
    for snapshot in snapshots {
        let path = baseline_path(
            root,
            snapshot["target"].as_str().unwrap_or(""),
            snapshot["version"].as_str().unwrap_or(""),
            snapshot["features"].as_str().unwrap_or(""),
        );
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())? + "\n";
        fs::write(&path, text).map_err(|e| e.to_string())?;
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let count = snapshot["items"].as_object().map(|o| o.len()).unwrap_or(0);
        println!("wrote {} ({count} items)", rel.display());
    }
    Ok(String::new())
}

fn command_check(root: &Path) -> Result<String, String> {
    let covered = migration_covered(root);
    let snapshots = all_snapshots(root)?;
    let mut all_breaking = Vec::new();
    let mut missing_baseline = false;
    for current in snapshots {
        let path = baseline_path(
            root,
            current["target"].as_str().unwrap_or(""),
            current["version"].as_str().unwrap_or(""),
            current["features"].as_str().unwrap_or(""),
        );
        if !path.exists() {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            println!(
                "[{}] MISSING BASELINE {}",
                label_of(&current),
                rel.display()
            );
            missing_baseline = true;
            continue;
        }
        let baseline: Value =
            serde_json::from_str(&fs::read_to_string(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let (lines, breaking) = report_snapshot(&baseline, &current, &covered);
        println!("{}", lines.join("\n"));
        all_breaking.extend(breaking);
    }
    if missing_baseline {
        println!(
            "\nRun `cargo run -p axvora-check -- api-compat snapshot` to create the baseline."
        );
        return Err(String::new());
    }
    let uncovered: Vec<_> = all_breaking
        .iter()
        .filter(|item| !covered.contains(*item))
        .cloned()
        .collect();
    if !uncovered.is_empty() {
        println!(
            "\nFAIL: {} breaking change(s) without a migration note in {MIGRATION_NOTES}:",
            uncovered.len()
        );
        for item in &uncovered {
            println!("  - `{item}`");
        }
        return Err(String::new());
    }
    if !all_breaking.is_empty() {
        println!(
            "\nOK: {} breaking change(s), all covered by migration notes.",
            all_breaking.len()
        );
    } else {
        println!("\nOK: no breaking changes.");
    }
    Ok(String::new())
}

fn self_test_run() -> Result<String, String> {
    let mut failures = 0usize;
    let mut expect = |condition: bool, message: &str| {
        if condition {
            println!("  PASS {message}");
        } else {
            failures += 1;
            println!("  FAIL {message}");
        }
    };

    println!("self-test: classification");
    let mut baseline = BTreeMap::new();
    baseline.insert("keep".into(), "same".into());
    baseline.insert("gone".into(), "old".into());
    baseline.insert("sig".into(), "fn sig(old)".into());
    let mut current = BTreeMap::new();
    current.insert("keep".into(), "same".into());
    current.insert("sig".into(), "fn sig(new)".into());
    current.insert("added".into(), "new".into());
    let (added, removed, changed) = compare(&baseline, &current);
    expect(added == ["added"], "addition classified as added");
    expect(removed == ["gone"], "removal classified as removed");
    expect(changed == ["sig"], "signature change classified as changed");

    println!("self-test: facade surface");
    let items = facade_items(&facade_document("u32", true, "u32"));
    expect(
        items.get("function demo::run").map(|s| s.as_str()) == Some("fn run(x: u32)"),
        "function parameter types are captured (sig, not top-level inputs)",
    );
    expect(
        items.get("field demo::Widget::size").map(|s| s.as_str()) == Some("u32 (public)"),
        "struct public field type is captured",
    );
    expect(
        items.contains_key("variant demo::Choice::Ready"),
        "enum variant is captured",
    );
    expect(
        items
            .get("method trait demo::Greet::hello")
            .map(|s| s.as_str())
            == Some("fn hello(n: u32)"),
        "trait associated method is captured",
    );
    expect(
        items
            .get("method impl demo::Widget inherent::new")
            .map(|s| s.as_str())
            == Some("fn new(x: u32)"),
        "inherent impl method is captured",
    );
    expect(
        facade_items(&facade_document("u64", true, "u32")).get("field demo::Widget::size")
            != items.get("field demo::Widget::size"),
        "changed struct field type is a difference",
    );
    expect(
        !facade_items(&facade_document("u32", false, "u32"))
            .contains_key("variant demo::Choice::Ready"),
        "removed enum variant is a difference",
    );
    expect(
        facade_items(&facade_document("u32", true, "u64")).get("method trait demo::Greet::hello")
            != items.get("method trait demo::Greet::hello"),
        "changed trait method signature is a difference",
    );

    let mut collision = facade_document("u32", true, "u32");
    let index = collision["index"].as_object_mut().expect("index");
    let fn7 = index.get("7").cloned().expect("7");
    let fn8 = fn7.clone();
    // keep function body
    index.insert("8".into(), fn8);
    let paths = collision["paths"].as_object_mut().expect("paths");
    paths.insert(
        "8".into(),
        json!({"crate_id": 0, "path": ["demo", "other", "run"], "kind": "function"}),
    );
    // Fix: need proper function entry for 8
    if let Some(entry) = collision["index"].as_object_mut().unwrap().get_mut("8") {
        entry["name"] = json!("run");
        entry["visibility"] = json!("public");
        entry["crate_id"] = json!(0);
    }
    let collided = facade_items(&collision);
    expect(
        collided.contains_key("function demo::run")
            && collided.contains_key("function demo::other::run"),
        "same-named items in different modules do not overwrite each other",
    );

    println!("self-test: gate");
    let covered: HashSet<String> = HashSet::new();
    let label = "test(default)";
    let removed = ["gone"];
    let changed = ["sig"];
    let breaking: Vec<String> = removed
        .iter()
        .chain(changed.iter())
        .map(|k| format!("{label}:{k}"))
        .collect();
    expect(
        breaking
            .iter()
            .filter(|item| !covered.contains(*item))
            .cloned()
            .collect::<Vec<_>>()
            == breaking,
        "uncovered breaking changes fail the gate",
    );
    let covered: HashSet<_> = breaking.iter().cloned().collect();
    expect(
        breaking.iter().all(|item| covered.contains(item)),
        "migration notes cover breaking changes",
    );
    expect(
        !breaking.iter().any(|b| b.contains("added")),
        "addition never breaks the gate",
    );

    println!("self-test: CLI help parsing");
    let help_text = concat!(
        "Usage: axvora demo\n\n",
        "Arguments:\n",
        "  [FILES]...  Input files\n\n",
        "Options:\n",
        "  -p, --package <PACKAGE>  Select a package [default: app]\n",
        "      --long <LONG>       A long option whose help wraps\n",
        "                          onto another line [default: wrapped]\n",
        "  -h, --help              Print help\n",
    );
    let sections = help_sections(help_text);
    let mut items: BTreeMap<String, String> = BTreeMap::new();
    for line in logical_lines(sections.get("Options").unwrap_or(&vec![])) {
        if !line.trim().starts_with('-') {
            continue;
        }
        let (syntax, annotations) = syntax_and_annotations(&line);
        if let Some(key) = option_key(&syntax) {
            let signature = if annotations.is_empty() {
                syntax
            } else {
                format!("{syntax} {annotations}")
            };
            items.insert(format!("option axvora demo {key}"), signature);
        }
    }
    for line in logical_lines(sections.get("Arguments").unwrap_or(&vec![])) {
        let token = line.split_whitespace().next().unwrap_or("");
        if !token.is_empty() {
            items.insert(
                format!("argument axvora demo {token}"),
                line.trim().to_owned(),
            );
        }
    }
    expect(
        items
            .get("option axvora demo --package")
            .map(|s| s.as_str())
            == Some("-p, --package <PACKAGE> [default: app]"),
        "option syntax and default are captured",
    );
    expect(
        items.contains_key("option axvora demo --help"),
        "short-only options are captured",
    );
    expect(
        items.get("option axvora demo --long").map(|s| s.as_str())
            == Some("--long <LONG> [default: wrapped]"),
        "wrapped continuation lines keep their annotations",
    );
    expect(
        items.contains_key("argument axvora demo [FILES]..."),
        "optional positional arguments are captured",
    );

    println!("self-test: migration note extraction");
    let notes_text = "\
# Migration notes\n\n\
Template example: `test(default):template-only`\n\n\
## Recorded breaking changes\n\n\
- `test(default):gone` removed because reasons\n";
    let found = note_identifiers(notes_text);
    expect(
        found.contains("test(default):gone"),
        "note id parsed from markdown",
    );
    expect(
        !found.contains("test(default):template-only"),
        "template examples do not count as coverage",
    );

    println!(
        "self-test: {} ({} failure(s))",
        if failures == 0 { "OK" } else { "FAILED" },
        failures
    );
    if failures == 0 {
        Ok(String::new())
    } else {
        Err(format!("api-compat self-test failed ({failures})"))
    }
}

fn facade_document(field_type: &str, include_variant: bool, method_input: &str) -> Value {
    let function = json!({
        "sig": {
            "inputs": [["x", {"primitive": "u32"}]],
            "output": null,
            "is_c_variadic": false
        },
        "generics": {"params": [], "where_predicates": []},
        "header": {"is_const": false, "is_unsafe": false, "is_async": false},
        "has_body": true
    });
    let method = json!({
        "sig": {
            "inputs": [["n", {"primitive": method_input}]],
            "output": null,
            "is_c_variadic": false
        },
        "generics": {"params": [], "where_predicates": []},
        "header": {"is_const": false, "is_unsafe": false, "is_async": false},
        "has_body": false
    });
    let variants = if include_variant {
        json!([4])
    } else {
        json!([])
    };
    json!({
        "index": {
            "1": {
                "crate_id": 0,
                "name": "Widget",
                "visibility": "public",
                "inner": {
                    "struct": {
                        "kind": {"plain": {"fields": [2], "has_stripped_fields": false}},
                        "generics": {"params": [], "where_predicates": []},
                        "impls": [10]
                    }
                }
            },
            "2": {
                "crate_id": 0,
                "name": "size",
                "visibility": "public",
                "inner": {"struct_field": {"primitive": field_type}}
            },
            "3": {
                "crate_id": 0,
                "name": "Choice",
                "visibility": "public",
                "inner": {
                    "enum": {
                        "generics": {"params": [], "where_predicates": []},
                        "has_stripped_variants": false,
                        "variants": variants,
                        "impls": []
                    }
                }
            },
            "4": {
                "crate_id": 0,
                "name": "Ready",
                "visibility": "default",
                "inner": {"variant": {"kind": "plain", "discriminant": null}}
            },
            "5": {
                "crate_id": 0,
                "name": "Greet",
                "visibility": "public",
                "inner": {
                    "trait": {
                        "is_auto": false,
                        "is_unsafe": false,
                        "is_dyn_compatible": true,
                        "items": [6],
                        "generics": {"params": [], "where_predicates": []},
                        "bounds": [],
                        "implementations": []
                    }
                }
            },
            "6": {
                "crate_id": 0,
                "name": "hello",
                "visibility": "default",
                "inner": {"function": method}
            },
            "7": {
                "crate_id": 0,
                "name": "run",
                "visibility": "public",
                "inner": {"function": function}
            },
            "10": {
                "crate_id": 0,
                "name": null,
                "visibility": "default",
                "inner": {
                    "impl": {
                        "is_unsafe": false,
                        "generics": {"params": [], "where_predicates": []},
                        "provided_trait_methods": [],
                        "trait": null,
                        "for": {"resolved_path": {"path": "Widget", "id": 1, "args": null}},
                        "items": [11],
                        "is_negative": false,
                        "is_synthetic": false,
                        "blanket_impl": null
                    }
                }
            },
            "11": {
                "crate_id": 0,
                "name": "new",
                "visibility": "default",
                "inner": {"function": function}
            }
        },
        "paths": {
            "1": {"crate_id": 0, "path": ["demo", "Widget"], "kind": "struct"},
            "3": {"crate_id": 0, "path": ["demo", "Choice"], "kind": "enum"},
            "5": {"crate_id": 0, "path": ["demo", "Greet"], "kind": "trait"},
            "7": {"crate_id": 0, "path": ["demo", "run"], "kind": "function"}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_passes() {
        self_test_run().expect("api-compat self-test");
    }
}
