#!/usr/bin/env python3
"""AXVORA public-API baseline tool (V-ARCH-04).

Snapshots the public contract of the ``axvora`` facade and the ``axvora`` CLI,
compares the current tree against a checked-in baseline, and classifies every
difference as an addition (accepted), a removal or a signature change
(breaking, unless covered by a migration note).

Sources of truth
----------------
* Facade: nightly ``rustdoc`` JSON (``-Z unstable-options --output-format json``).
  Only public items declared by the facade crate itself are recorded: local
  items (functions, type aliases, modules) with a rendered signature, and every
  ``pub use`` re-export as ``alias -> target::path (kind)``.
* CLI: clap ``--help`` output for the root command and every subcommand,
  reduced to commands, options (flags + value name + ``[default: ...]`` /
  ``[possible values: ...]``) and positional arguments. Help prose is ignored.

Documented limits
-----------------
* Re-exports are tracked by target path and kind. Signature changes *inside*
  a re-exported upstream item are the responsibility of that repository's
  semver gate, not this facade snapshot.
* Local items are tracked to field/variant/member depth: struct and union
  fields, enum variants and their fields, trait associated items, and authored
  (non-synthetic, non-blanket) inherent and trait impl members. Keys are
  namespaced by canonical path so same-named items in different modules do not
  overwrite each other.
* Feature-gated surface is covered only for the feature sets that are
  snapshotted (``default`` and ``full`` for the facade). Other combinations are
  not compared.
* The CLI snapshot observes rendered help, so a changed default or value name
  appears as a changed option signature; a genuinely new option is additive.

Usage
-----
    python3 tools/api-compat/api_compat.py snapshot          # regenerate all
    python3 tools/api-compat/api_compat.py check             # compare + gate
    python3 tools/api-compat/api_compat.py check --self-test # checker self-test
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

SCHEMA = 2
RUSTDOC_TOOLCHAIN = "nightly-2026-12-15"
REPO_ROOT = Path(__file__).resolve().parents[2]
BASELINE_DIR = REPO_ROOT / "api-baseline"
MIGRATION_NOTES = BASELINE_DIR / "MIGRATION_NOTES.md"

# (crate, label, cargo feature arguments)
FACADE_TARGETS = [
    ("axvora", "default", []),
    ("axvora", "full", ["--features", "full"]),
]


# --------------------------------------------------------------------------- #
# process helpers
# --------------------------------------------------------------------------- #
def run(
    command: list[str], *, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess:
    result = subprocess.run(
        command,
        cwd=REPO_ROOT,
        env=env,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        sys.stderr.write(result.stdout)
        sys.stderr.write(result.stderr)
        raise SystemExit(f"command failed ({result.returncode}): {' '.join(command)}")
    return result


def cargo_metadata() -> dict:
    result = run(["cargo", "metadata", "--no-deps", "--format-version", "1"])
    return json.loads(result.stdout)


def package_version(metadata: dict, name: str) -> str:
    for package in metadata["packages"]:
        if package["name"] == name:
            return package["version"]
    raise SystemExit(f"package not found in workspace: {name}")


# --------------------------------------------------------------------------- #
# facade: rustdoc JSON
# --------------------------------------------------------------------------- #
def render_path(path: object) -> str:
    if not isinstance(path, dict):
        return "_"
    text = path.get("path") or "_"
    args = path.get("args")
    if args:
        text += render_generic_args(args)
    return text


def render_type(ty: object) -> str:
    if ty is None:
        return "_"
    if not isinstance(ty, dict):
        return str(ty)
    if "resolved_path" in ty:
        return render_path(ty["resolved_path"])
    if "generic" in ty:
        return ty["generic"]
    if "primitive" in ty:
        return ty["primitive"]
    if "tuple" in ty:
        return "(" + ", ".join(render_type(part) for part in ty["tuple"]) + ")"
    if "slice" in ty:
        return "[" + render_type(ty["slice"]) + "]"
    if "array" in ty:
        return (
            "["
            + render_type(ty["array"]["type"])
            + "; "
            + str(ty["array"].get("len", "_"))
            + "]"
        )
    if "borrowed_ref" in ty:
        ref = ty["borrowed_ref"]
        mut = "mut " if ref.get("is_mutable") else ""
        return "&" + mut + render_type(ref["type"])
    if "raw_pointer" in ty:
        ptr = ty["raw_pointer"]
        mut = "mut " if ptr.get("is_mutable") else "const "
        return "*" + mut + render_type(ptr["type"])
    if "impl_trait" in ty:
        return "impl " + " + ".join(render_type(bound) for bound in ty["impl_trait"])
    if "dyn_trait" in ty:
        traits = ty["dyn_trait"]
        if isinstance(traits, dict):
            traits = traits.get("traits", [])
        parts = []
        for entry in traits or []:
            if isinstance(entry, dict) and "trait" in entry:
                parts.append(render_path(entry["trait"]))
            else:
                parts.append(render_type(entry))
        return "dyn " + (" + ".join(parts) if parts else "_")
    if "infer" in ty:
        return "_"
    if "qualified_path" in ty:
        qualified = ty["qualified_path"]
        trait = qualified.get("trait")
        trait_text = render_path(trait) if trait else ""
        self_text = render_type(qualified.get("self_type"))
        name = qualified.get("name", "_")
        text = (
            f"<{self_text} as {trait_text}>::{name}"
            if trait_text
            else f"{self_text}::{name}"
        )
        if qualified.get("args"):
            text += render_generic_args(qualified["args"])
        return text
    return "<" + next(iter(ty)) + ">"


def render_generic_args(args: object) -> str:
    if not isinstance(args, dict):
        return ""
    if "angle_bracketed" in args:
        parts: list[str] = []
        for arg in args["angle_bracketed"].get("args", []):
            if "type" in arg:
                parts.append(render_type(arg["type"]))
            elif "lifetime" in arg:
                parts.append(str(arg["lifetime"]))
            elif "const" in arg:
                parts.append(str(arg["const"].get("expr", "_")))
        return "<" + ", ".join(parts) + ">" if parts else ""
    if "parenthesized" in args:
        inputs = ", ".join(
            render_type(item) for item in args["parenthesized"].get("inputs", [])
        )
        output = args["parenthesized"].get("output")
        text = "(" + inputs + ")"
        if output:
            text += " -> " + render_type(output)
        return text
    return ""


def render_bound(bound: object) -> str:
    if not isinstance(bound, dict):
        return str(bound)
    if "trait_bound" in bound:
        trait_bound = bound["trait_bound"]
        modifier = trait_bound.get("modifier", "none")
        prefix = {"maybe": "?", "maybe_const": "~const "}.get(modifier, "")
        return prefix + render_path(trait_bound.get("trait"))
    if "outlives" in bound:
        return str(bound["outlives"])
    if "use" in bound:
        return "use<...>"
    return "<bound>"


def render_generics(generics: object) -> str:
    if not isinstance(generics, dict):
        return ""
    parts: list[str] = []
    for param in generics.get("params", []):
        name = param.get("name", "_")
        kind = param.get("kind", {})
        if "type" in kind:
            bounds = kind["type"].get("bounds", [])
            suffix = (
                ": " + " + ".join(render_bound(b) for b in bounds) if bounds else ""
            )
            parts.append(f"{name}{suffix}")
        elif "lifetime" in kind:
            outlives = kind["lifetime"].get("outlives", [])
            suffix = ": " + " + ".join(str(o) for o in outlives) if outlives else ""
            parts.append(f"{name}{suffix}")
        elif "const" in kind:
            parts.append(f"const {name}: {render_type(kind['const'].get('type'))}")
    return "<" + ", ".join(parts) + ">" if parts else ""


def render_where(generics: object) -> str:
    if not isinstance(generics, dict):
        return ""
    predicates: list[str] = []
    for predicate in generics.get("where_predicates", []):
        if "bound_predicate" in predicate:
            bound = predicate["bound_predicate"]
            bounds = " + ".join(render_bound(b) for b in bound.get("bounds", []))
            predicates.append(f"{render_type(bound.get('type'))}: {bounds}")
        elif "lifetime_predicate" in predicate:
            lifetime = predicate["lifetime_predicate"]
            outlives = " + ".join(str(o) for o in lifetime.get("outlives", []))
            predicates.append(f"{lifetime.get('lifetime')}: {outlives}")
        elif "eq_predicate" in predicate:
            eq = predicate["eq_predicate"]
            predicates.append(
                f"{render_type(eq.get('lhs'))} = {render_type(eq.get('rhs'))}"
            )
    return " where " + ", ".join(predicates) if predicates else ""


def render_function(name: str, function: dict) -> str:
    signature = function.get("sig", function)
    inputs = [
        f"{input_name}: {render_type(input_type)}"
        for input_name, input_type in signature.get("inputs", [])
    ]
    if signature.get("is_c_variadic"):
        inputs.append("...")
    output = signature.get("output")
    suffix = "" if output is None else " -> " + render_type(output)
    header = function.get("header", {})
    flags = "".join(
        flag
        for flag, enabled in (
            ("const ", header.get("is_const")),
            ("async ", header.get("is_async")),
            ("unsafe ", header.get("is_unsafe")),
        )
        if enabled
    )
    generics = render_generics(function.get("generics"))
    where = render_where(function.get("generics"))
    return f"{flags}fn {name}{generics}({', '.join(inputs)}){suffix}{where}"


def entry(index: dict, item_id: object) -> dict | None:
    return index.get(str(item_id))


def render_fields(index: dict, kind: object) -> list[tuple[str, str, str]]:
    fields: list[tuple[str, str, str]] = []
    if isinstance(kind, list):
        ids = kind
    elif isinstance(kind, dict):
        if "plain" in kind:
            ids = kind["plain"].get("fields", [])
        elif "tuple" in kind:
            ids = kind["tuple"]
        elif "struct" in kind:
            ids = kind["struct"].get("fields", [])
        else:
            ids = []
    else:
        ids = []
    for position, field_id in enumerate(ids):
        if field_id is None:
            continue
        field = entry(index, field_id)
        if field is None:
            continue
        name = field.get("name") or str(position)
        inner = field.get("inner") or {}
        fields.append(
            (
                name,
                render_type(inner.get("struct_field")),
                str(field.get("visibility")),
            )
        )
    return fields


def record_members(index: dict, member_ids: list, label: str, items: dict) -> None:
    for member_id in member_ids or []:
        member = entry(index, member_id)
        if member is None:
            continue
        name = member.get("name") or "?"
        inner = member.get("inner") or {}
        if "function" in inner:
            items[f"method {label}::{name}"] = render_function(name, inner["function"])
        elif "assoc_type" in inner:
            assoc = inner["assoc_type"]
            bounds = " + ".join(render_bound(b) for b in assoc.get("bounds", []))
            default = assoc.get("type")
            text = f"type {name}"
            if bounds:
                text += f": {bounds}"
            if default is not None:
                text += f" = {render_type(default)}"
            items[f"type {label}::{name}"] = text
        elif "assoc_const" in inner:
            assoc = inner["assoc_const"]
            items[f"const {label}::{name}"] = (
                f"const {name}: {render_type(assoc.get('type'))}"
            )


def record_impls(index: dict, impl_ids: list, owner: str, items: dict) -> None:
    for impl_id in impl_ids or []:
        impl_item = entry(index, impl_id)
        if impl_item is None:
            continue
        implementation = (impl_item.get("inner") or {}).get("impl")
        if not implementation:
            continue
        # Synthetic (auto-trait) and blanket impls are not part of this crate's
        # authored surface; recording them would bury real changes in noise.
        if implementation.get("is_synthetic") or implementation.get("blanket_impl"):
            continue
        trait = implementation.get("trait")
        trait_label = render_path(trait) if trait else "inherent"
        label = f"impl {owner} {trait_label}"
        items[f"{label}"] = "impl"
        record_members(index, implementation.get("items", []), label, items)


def facade_items(document: dict) -> dict[str, str]:
    index = document["index"]
    paths = document["paths"]
    items: dict[str, str] = {}
    for item_id, item in index.items():
        if item.get("crate_id") != 0 or item.get("visibility") != "public":
            continue
        name = item.get("name")
        inner = item.get("inner") or {}
        if "use" in inner:
            use = inner["use"]
            alias = use.get("name") or name
            if use.get("is_glob"):
                items[f"reexport * -> {alias}"] = "glob"
                continue
            target = paths.get(str(use["id"]))
            if target is None:
                items[f"reexport {alias}"] = f"<unresolved id {use['id']}>"
            else:
                path = "::".join(target["path"])
                items[f"reexport {alias}"] = f"{path} ({target['kind']})"
            continue
        # Everything else is reached through its parent, so only items with a
        # canonical path are top-level. Without this, public struct fields and
        # trait methods would be double-counted or collide with their owner.
        path_entry = paths.get(str(item_id))
        if path_entry is None:
            continue
        owner = "::".join(path_entry["path"])
        if "module" in inner:
            items[f"module {owner}"] = "module"
        elif "function" in inner:
            items[f"function {owner}"] = render_function(
                name or owner, inner["function"]
            )
        elif "type_alias" in inner:
            alias = inner["type_alias"]
            signature = render_type(alias.get("type"))
            items[f"type {owner}"] = (
                f"type {name}{render_generics(alias.get('generics'))} = {signature}"
            )
        elif "constant" in inner:
            items[f"constant {owner}"] = "constant"
        elif "static" in inner:
            items[f"static {owner}"] = "static"
        elif "struct" in inner:
            struct = inner["struct"]
            items[f"struct {owner}"] = "struct"
            for field_name, field_type, visibility in render_fields(
                index, struct.get("kind")
            ):
                items[f"field {owner}::{field_name}"] = f"{field_type} ({visibility})"
            record_impls(index, struct.get("impls", []), owner, items)
        elif "enum" in inner:
            enumeration = inner["enum"]
            items[f"enum {owner}"] = "enum"
            for variant_id in enumeration.get("variants", []):
                variant = entry(index, variant_id)
                if variant is None:
                    continue
                variant_name = variant.get("name") or "?"
                variant_inner = (variant.get("inner") or {}).get("variant", {})
                items[f"variant {owner}::{variant_name}"] = "variant"
                for field_name, field_type, visibility in render_fields(
                    index, variant_inner.get("kind")
                ):
                    items[f"field {owner}::{variant_name}::{field_name}"] = (
                        f"{field_type} ({visibility})"
                    )
            record_impls(index, enumeration.get("impls", []), owner, items)
        elif "trait" in inner:
            trait = inner["trait"]
            items[f"trait {owner}"] = (
                f"trait{render_generics(trait.get('generics'))}"
                + render_where(trait.get("generics"))
            )
            record_members(index, trait.get("items", []), f"trait {owner}", items)
        elif "union" in inner:
            union = inner["union"]
            items[f"union {owner}"] = "union"
            for field_name, field_type, visibility in render_fields(
                index, union.get("fields")
            ):
                items[f"field {owner}::{field_name}"] = f"{field_type} ({visibility})"
            record_impls(index, union.get("impls", []), owner, items)
        elif "macro" in inner:
            items[f"macro {owner}"] = "macro"
    return dict(sorted(items.items()))


def generate_facade_snapshot(
    metadata: dict, label: str, feature_args: list[str]
) -> dict:
    env = dict(os.environ)
    env["RUSTDOCFLAGS"] = "-Z unstable-options --output-format json"
    run(
        [
            "cargo",
            f"+{RUSTDOC_TOOLCHAIN}",
            "rustdoc",
            "-p",
            "axvora",
            "--lib",
            *feature_args,
        ],
        env=env,
    )
    document_path = Path(metadata["target_directory"]) / "doc" / "axvora.json"
    document = json.loads(document_path.read_text())
    return {
        "schema": SCHEMA,
        "target": "axvora",
        "version": package_version(metadata, "axvora"),
        "features": label,
        "generator": "rustdoc-json",
        "toolchain": RUSTDOC_TOOLCHAIN,
        "rustdoc_format_version": document.get("format_version"),
        "items": facade_items(document),
    }


# --------------------------------------------------------------------------- #
# CLI: clap help
# --------------------------------------------------------------------------- #
def cli_binary(metadata: dict) -> Path:
    run(["cargo", "build", "-q", "-p", "axvora-cli", "--all-features"])
    binary = Path(metadata["target_directory"]) / "debug" / "axvora"
    if not binary.exists():
        raise SystemExit(f"CLI binary not found: {binary}")
    return binary


def help_sections(text: str) -> dict[str, list[str]]:
    sections: dict[str, list[str]] = {}
    current: str | None = None
    for line in text.splitlines():
        if line and not line.startswith(" ") and line.rstrip().endswith(":"):
            current = line.rstrip()[:-1]
            sections[current] = []
        elif current is not None:
            sections[current].append(line)
    return sections


def syntax_and_annotations(line: str) -> tuple[str, str]:
    stripped = line.strip()
    parts = re.split(r"\s{2,}", stripped, maxsplit=1)
    syntax = parts[0]
    description = parts[1] if len(parts) > 1 else ""
    annotations = " ".join(re.findall(r"\[[^\]]+\]", description))
    return syntax, annotations


def option_key(syntax: str) -> str | None:
    long = re.search(r"--([a-zA-Z0-9][a-zA-Z0-9-]*)", syntax)
    if long:
        return "--" + long.group(1)
    short = re.search(r"(?:^|,\s)(-[a-zA-Z0-9])", syntax)
    if short:
        return short.group(1)
    return None


def logical_lines(lines: list[str]) -> list[str]:
    """Join clap's wrapped continuation lines onto their option/argument.

    clap wraps long help at the terminal width; a wrapped ``[default: ...]`` or
    ``[possible values: ...]`` annotation lands on an indented line that does
    not start with ``-``/``<``/``[``. Dropping those lines silently lost
    annotations, so they are folded back into the entry they belong to.
    """
    merged: list[str] = []
    for line in lines:
        if not line.strip():
            continue
        stripped = line.strip()
        starts_new = stripped.startswith(("-", "<", "["))
        if merged and not starts_new and line[:1].isspace():
            merged[-1] = merged[-1].rstrip() + " " + stripped
        else:
            merged.append(line)
    return merged


def cli_items(binary: Path) -> dict[str, str]:
    items: dict[str, str] = {}
    visited: set[tuple[str, ...]] = set()

    def walk(path: tuple[str, ...]) -> None:
        if path in visited or len(path) > 4:
            return
        visited.add(path)
        result = subprocess.run(
            [str(binary), *path[1:], "--help"], capture_output=True, text=True
        )
        if result.returncode != 0:
            raise SystemExit(f"help failed for {' '.join(path)}: {result.stderr}")
        sections = help_sections(result.stdout)
        label = " ".join(path)
        for line in sections.get("Commands", []):
            match = re.match(r"^\s{2}(\S+)\s+", line)
            if not match:
                continue
            subcommand = match.group(1)
            if subcommand == "help":
                continue
            items[f"command {label} {subcommand}"] = "subcommand"
            walk(path + (subcommand,))
        for line in logical_lines(sections.get("Options", [])):
            if not line.strip().startswith("-"):
                continue
            syntax, annotations = syntax_and_annotations(line)
            key = option_key(syntax)
            if key is None:
                continue
            signature = (syntax + (" " + annotations if annotations else "")).strip()
            items[f"option {label} {key}"] = signature
        for line in logical_lines(sections.get("Arguments", [])):
            stripped = line.strip()
            if not stripped.startswith(("<", "[")):
                continue
            syntax, annotations = syntax_and_annotations(line)
            token = syntax.split()[0] if syntax.split() else ""
            if not re.match(r"^[<\[]", token):
                continue
            signature = (syntax + (" " + annotations if annotations else "")).strip()
            items[f"argument {label} {token}"] = signature

    walk(("axvora",))
    return dict(sorted(items.items()))


def generate_cli_snapshot(metadata: dict) -> dict:
    binary = cli_binary(metadata)
    return {
        "schema": SCHEMA,
        "target": "axvora-cli",
        "version": package_version(metadata, "axvora-cli"),
        "features": "all",
        "generator": "clap-help",
        "toolchain": None,
        "items": cli_items(binary),
    }


# --------------------------------------------------------------------------- #
# baseline storage and comparison
# --------------------------------------------------------------------------- #
def baseline_path(target: str, version: str, label: str) -> Path:
    if target == "axvora":
        return BASELINE_DIR / target / f"{version}-{label}.json"
    return BASELINE_DIR / target / f"{version}.json"


def all_snapshots() -> list[dict]:
    metadata = cargo_metadata()
    snapshots = []
    for _crate, label, feature_args in FACADE_TARGETS:
        snapshots.append(generate_facade_snapshot(metadata, label, feature_args))
    snapshots.append(generate_cli_snapshot(metadata))
    return snapshots


def compare(
    baseline: dict[str, str], current: dict[str, str]
) -> tuple[list[str], list[str], list[str]]:
    added = sorted(set(current) - set(baseline))
    removed = sorted(set(baseline) - set(current))
    changed = sorted(
        key for key in set(baseline) & set(current) if baseline[key] != current[key]
    )
    return added, removed, changed


def label_of(snapshot: dict) -> str:
    return f"{snapshot['target']}({snapshot['features']})"


def note_identifiers(text: str) -> set[str]:
    """Identifiers recorded as actual breaking changes, not template examples."""
    marker = "## Recorded breaking changes"
    if marker in text:
        text = text.split(marker, 1)[1]
    return {match.group(1).strip() for match in re.finditer(r"`([^`]+)`", text)}


def migration_covered() -> set[str]:
    if not MIGRATION_NOTES.exists():
        return set()
    return note_identifiers(MIGRATION_NOTES.read_text())


def report_snapshot(
    baseline: dict, current: dict, covered: set[str]
) -> tuple[list[str], list[str]]:
    label = label_of(current)
    added, removed, changed = compare(baseline["items"], current["items"])
    lines = [
        f"[{label}] {len(added)} added, {len(removed)} removed, {len(changed)} changed"
    ]
    for key in added:
        lines.append(f"  ADDED    {key} = {current['items'][key]}")
    breaking: list[str] = []
    for key in removed:
        item = f"{label}:{key}"
        breaking.append(item)
        state = "covered" if item in covered else "NO MIGRATION NOTE"
        lines.append(f"  REMOVED  {key} = {baseline['items'][key]}  ({state})")
    for key in changed:
        item = f"{label}:{key}"
        breaking.append(item)
        state = "covered" if item in covered else "NO MIGRATION NOTE"
        lines.append(
            f"  CHANGED  {key}: {baseline['items'][key]} -> {current['items'][key]}  ({state})"
        )
    return lines, breaking


def command_snapshot(args: argparse.Namespace) -> int:
    snapshots = all_snapshots()
    for snapshot in snapshots:
        path = baseline_path(
            snapshot["target"], snapshot["version"], snapshot["features"]
        )
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(snapshot, indent=2) + "\n")
        print(f"wrote {path.relative_to(REPO_ROOT)} ({len(snapshot['items'])} items)")
    return 0


def command_check(args: argparse.Namespace) -> int:
    if getattr(args, "self_test", False):
        return self_test()
    covered = migration_covered()
    snapshots = all_snapshots()
    all_breaking: list[str] = []
    missing_baseline = False
    for current in snapshots:
        path = baseline_path(current["target"], current["version"], current["features"])
        if not path.exists():
            print(
                f"[{label_of(current)}] MISSING BASELINE {path.relative_to(REPO_ROOT)}"
            )
            missing_baseline = True
            continue
        baseline = json.loads(path.read_text())
        lines, breaking = report_snapshot(baseline, current, covered)
        print("\n".join(lines))
        all_breaking.extend(breaking)
    if missing_baseline:
        print(
            "\nRun `python3 tools/api-compat/api_compat.py snapshot` to create the baseline."
        )
        return 2
    uncovered = [item for item in all_breaking if item not in covered]
    if uncovered:
        print(
            f"\nFAIL: {len(uncovered)} breaking change(s) without a migration note in "
            f"{MIGRATION_NOTES.relative_to(REPO_ROOT)}:"
        )
        for item in uncovered:
            print(f"  - `{item}`")
        return 1
    if all_breaking:
        print(
            f"\nOK: {len(all_breaking)} breaking change(s), all covered by migration notes."
        )
    else:
        print("\nOK: no breaking changes.")
    return 0


# --------------------------------------------------------------------------- #
# self-test
# --------------------------------------------------------------------------- #
def self_test() -> int:
    failures = 0

    def expect(condition: bool, message: str) -> None:
        nonlocal failures
        if condition:
            print(f"  PASS {message}")
        else:
            failures += 1
            print(f"  FAIL {message}")

    print("self-test: classification")
    baseline = {"keep": "same", "gone": "old", "sig": "fn sig(old)"}
    current = {"keep": "same", "sig": "fn sig(new)", "added": "new"}
    added, removed, changed = compare(baseline, current)
    expect(added == ["added"], "addition classified as added")
    expect(removed == ["gone"], "removal classified as removed")
    expect(changed == ["sig"], "signature change classified as changed")

    print("self-test: facade surface")

    def facade_document(
        *,
        field_type: str = "u32",
        include_variant: bool = True,
        method_input: str = "u32",
    ) -> dict:
        function = {
            "sig": {
                "inputs": [["x", {"primitive": "u32"}]],
                "output": None,
                "is_c_variadic": False,
            },
            "generics": {"params": [], "where_predicates": []},
            "header": {"is_const": False, "is_unsafe": False, "is_async": False},
            "has_body": True,
        }
        method = {
            "sig": {
                "inputs": [["n", {"primitive": method_input}]],
                "output": None,
                "is_c_variadic": False,
            },
            "generics": {"params": [], "where_predicates": []},
            "header": {"is_const": False, "is_unsafe": False, "is_async": False},
            "has_body": False,
        }
        index = {
            "1": {
                "crate_id": 0,
                "name": "Widget",
                "visibility": "public",
                "inner": {
                    "struct": {
                        "kind": {
                            "plain": {"fields": [2], "has_stripped_fields": False}
                        },
                        "generics": {"params": [], "where_predicates": []},
                        "impls": [10],
                    }
                },
            },
            "2": {
                "crate_id": 0,
                "name": "size",
                "visibility": "public",
                "inner": {"struct_field": {"primitive": field_type}},
            },
            "3": {
                "crate_id": 0,
                "name": "Choice",
                "visibility": "public",
                "inner": {
                    "enum": {
                        "generics": {"params": [], "where_predicates": []},
                        "has_stripped_variants": False,
                        "variants": [4] if include_variant else [],
                        "impls": [],
                    }
                },
            },
            "4": {
                "crate_id": 0,
                "name": "Ready",
                "visibility": "default",
                "inner": {"variant": {"kind": "plain", "discriminant": None}},
            },
            "5": {
                "crate_id": 0,
                "name": "Greet",
                "visibility": "public",
                "inner": {
                    "trait": {
                        "is_auto": False,
                        "is_unsafe": False,
                        "is_dyn_compatible": True,
                        "items": [6],
                        "generics": {"params": [], "where_predicates": []},
                        "bounds": [],
                        "implementations": [],
                    }
                },
            },
            "6": {
                "crate_id": 0,
                "name": "hello",
                "visibility": "default",
                "inner": {"function": method},
            },
            "7": {
                "crate_id": 0,
                "name": "run",
                "visibility": "public",
                "inner": {"function": function},
            },
            "10": {
                "crate_id": 0,
                "name": None,
                "visibility": "default",
                "inner": {
                    "impl": {
                        "is_unsafe": False,
                        "generics": {"params": [], "where_predicates": []},
                        "provided_trait_methods": [],
                        "trait": None,
                        "for": {
                            "resolved_path": {"path": "Widget", "id": 1, "args": None}
                        },
                        "items": [11],
                        "is_negative": False,
                        "is_synthetic": False,
                        "blanket_impl": None,
                    }
                },
            },
            "11": {
                "crate_id": 0,
                "name": "new",
                "visibility": "default",
                "inner": {"function": function},
            },
        }
        paths = {
            "1": {"crate_id": 0, "path": ["demo", "Widget"], "kind": "struct"},
            "3": {"crate_id": 0, "path": ["demo", "Choice"], "kind": "enum"},
            "5": {"crate_id": 0, "path": ["demo", "Greet"], "kind": "trait"},
            "7": {"crate_id": 0, "path": ["demo", "run"], "kind": "function"},
        }
        return {"index": index, "paths": paths}

    items = facade_items(facade_document())
    expect(
        items.get("function demo::run") == "fn run(x: u32)",
        "function parameter types are captured (sig, not top-level inputs)",
    )
    expect(
        items.get("field demo::Widget::size") == "u32 (public)",
        "struct public field type is captured",
    )
    expect("variant demo::Choice::Ready" in items, "enum variant is captured")
    expect(
        items.get("method trait demo::Greet::hello") == "fn hello(n: u32)",
        "trait associated method is captured",
    )
    expect(
        items.get("method impl demo::Widget inherent::new") == "fn new(x: u32)",
        "inherent impl method is captured",
    )
    expect(
        facade_items(facade_document(field_type="u64"))["field demo::Widget::size"]
        != items["field demo::Widget::size"],
        "changed struct field type is a difference",
    )
    expect(
        "variant demo::Choice::Ready"
        not in facade_items(facade_document(include_variant=False)),
        "removed enum variant is a difference",
    )
    expect(
        facade_items(facade_document(method_input="u64"))[
            "method trait demo::Greet::hello"
        ]
        != items["method trait demo::Greet::hello"],
        "changed trait method signature is a difference",
    )
    collision = facade_document()
    collision["index"]["8"] = {
        "crate_id": 0,
        "name": "run",
        "visibility": "public",
        "inner": {"function": dict(collision["index"]["7"]["inner"]["function"])},
    }
    collision["paths"]["8"] = {
        "crate_id": 0,
        "path": ["demo", "other", "run"],
        "kind": "function",
    }
    collided = facade_items(collision)
    expect(
        "function demo::run" in collided and "function demo::other::run" in collided,
        "same-named items in different modules do not overwrite each other",
    )

    print("self-test: gate")
    covered: set[str] = set()
    label = "test(default)"
    breaking = [f"{label}:{key}" for key in removed + changed]
    expect(
        [item for item in breaking if item not in covered] == breaking,
        "uncovered breaking changes fail the gate",
    )
    covered = set(breaking)
    expect(
        [item for item in breaking if item not in covered] == [],
        "migration notes cover breaking changes",
    )
    expect("added" not in breaking, "addition never breaks the gate")

    print("self-test: CLI help parsing")
    help_text = (
        "Usage: axvora demo\n\n"
        "Arguments:\n"
        "  [FILES]...  Input files\n\n"
        "Options:\n"
        "  -p, --package <PACKAGE>  Select a package [default: app]\n"
        "      --long <LONG>       A long option whose help wraps\n"
        "                          onto another line [default: wrapped]\n"
        "  -h, --help              Print help\n"
    )
    sections = help_sections(help_text)
    items: dict[str, str] = {}
    for line in logical_lines(sections.get("Options", [])):
        if not line.strip().startswith("-"):
            continue
        syntax, annotations = syntax_and_annotations(line)
        key = option_key(syntax)
        if key:
            items[f"option axvora demo {key}"] = (syntax + " " + annotations).strip()
    for line in logical_lines(sections.get("Arguments", [])):
        token = line.split()[0] if line.split() else ""
        if token:
            items[f"argument axvora demo {token}"] = line.strip()
    expect(
        items.get("option axvora demo --package")
        == "-p, --package <PACKAGE> [default: app]",
        "option syntax and default are captured",
    )
    expect("option axvora demo --help" in items, "short-only options are captured")
    expect(
        items.get("option axvora demo --long") == "--long <LONG> [default: wrapped]",
        "wrapped continuation lines keep their annotations",
    )
    expect(
        "argument axvora demo [FILES]..." in items,
        "optional positional arguments are captured",
    )

    print("self-test: migration note extraction")
    notes_text = (
        "# Migration notes\n\n"
        "Template example: `test(default):template-only`\n\n"
        "## Recorded breaking changes\n\n"
        "- `test(default):gone` removed because reasons\n"
    )
    found = note_identifiers(notes_text)
    expect("test(default):gone" in found, "note id parsed from markdown")
    expect(
        "test(default):template-only" not in found,
        "template examples do not count as coverage",
    )

    print(f"self-test: {'FAILED' if failures else 'OK'} ({failures} failure(s))")
    return 1 if failures else 0


# --------------------------------------------------------------------------- #
# entry point
# --------------------------------------------------------------------------- #
def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    subparsers = parser.add_subparsers(dest="command", required=True)
    subparsers.add_parser("snapshot", help="regenerate the checked-in baselines")
    check = subparsers.add_parser(
        "check", help="compare against the baseline and gate breaking changes"
    )
    check.add_argument(
        "--self-test",
        action="store_true",
        help="exercise the classifier and gate with fixtures",
    )
    args = parser.parse_args(argv)
    if args.command == "snapshot":
        return command_snapshot(args)
    return command_check(args)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
