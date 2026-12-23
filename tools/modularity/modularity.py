#!/usr/bin/env python3
"""Executable modularity evidence for vision requirement V-EVID-01.

Acceptance criteria covered
---------------------------
* Feature builds are minimal -- every capability feature is compiled on its
  own (``cargo check -p <pkg> --no-default-features --features <feature>``) and
  its direct dependency set is compared with the capabilities its feature
  closure declares. Enabling one capability must not pull another one in.
* Dependency graph is checked -- the Cargo feature graph is validated: no
  default feature activates an optional capability, every optional capability
  has exactly one owning feature, and the aggregate ``full`` feature reaches
  every capability.
* Packages test independently -- each package (``axvora`` facade and
  ``axvora-cli``) is built and tested on its own instead of through a
  workspace-wide command.

The facade must stay a thin composition layer: ``crates/axvora/src`` contains
only ``lib.rs`` and that file only re-exports capability crates (plus a result
alias, a one-line builder, and tests). A re-implemented capability, a struct, an
``impl`` block or a duplicated re-export fails the check.

Usage
-----
    python3 tools/modularity/modularity.py --self-test
    python3 tools/modularity/modularity.py check --no-build
    python3 tools/modularity/modularity.py check --write-evidence
    python3 tools/modularity/modularity.py check
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path

SCHEMA = 1
REPO_ROOT = Path(__file__).resolve().parents[2]
EVIDENCE_PATH = REPO_ROOT / "docs" / "engineering" / "modularity-evidence.json"
FACADE = "axvora"
CLI = "axvora-cli"
FOUNDATIONAL_CRATES = {"axvora-core", "axvora-host", "axvora-db"}
FACADE_SOURCE_DIR = REPO_ROOT / "crates" / "axvora" / "src"

# --------------------------------------------------------------------------- #
# process helpers
# --------------------------------------------------------------------------- #


def run(command: list[str], *, check: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        command, cwd=REPO_ROOT, capture_output=True, text=True, check=False
    )
    if check and result.returncode != 0:
        sys.stderr.write(result.stdout)
        sys.stderr.write(result.stderr)
        raise SystemExit(f"command failed ({result.returncode}): {' '.join(command)}")
    return result


def cargo_metadata() -> dict:
    result = run(["cargo", "metadata", "--no-deps", "--format-version", "1"])
    return json.loads(result.stdout)


def package_metadata(metadata: dict, name: str) -> dict:
    for package in metadata["packages"]:
        if package["name"] == name:
            return package
    raise SystemExit(f"package `{name}` not found in cargo metadata")


def optional_dependencies(package: dict) -> dict[str, str]:
    """Map optional dependency key -> package name."""
    return {
        dependency.get("rename") or dependency["name"]: dependency["name"]
        for dependency in package["dependencies"]
        if dependency.get("optional")
    }


# --------------------------------------------------------------------------- #
# feature graph checks (pure)
# --------------------------------------------------------------------------- #


def feature_closure(features: dict[str, list[str]], start: str) -> set[str]:
    """Feature names reachable from ``start`` (``dep:``/``crate/f`` edges excluded)."""
    seen: set[str] = set()
    stack = [start]
    while stack:
        name = stack.pop()
        if name in seen:
            continue
        seen.add(name)
        for entry in features.get(name, []):
            if entry.startswith("dep:"):
                continue
            base = entry.split("/")[0]
            if base in features:
                stack.append(base)
    return seen


def feature_owners(
    features: dict[str, list[str]], optional: dict[str, str]
) -> dict[str, list[str]]:
    owners: dict[str, list[str]] = {dep: [] for dep in optional}
    for feature, entries in features.items():
        for entry in entries:
            if entry.startswith("dep:") and entry[4:] in owners:
                owners[entry[4:]].append(feature)
    return owners


def feature_cycles(features: dict[str, list[str]]) -> list[list[str]]:
    cycles: list[list[str]] = []
    visiting: list[str] = []
    done: set[str] = set()

    def visit(name: str) -> None:
        if name in done:
            return
        if name in visiting:
            cycles.append(visiting[visiting.index(name) :] + [name])
            return
        visiting.append(name)
        for entry in features.get(name, []):
            base = entry.split("/")[0]
            if not entry.startswith("dep:") and base in features:
                visit(base)
        visiting.pop()
        done.add(name)

    for name in features:
        visit(name)
    return cycles


def check_feature_graph(
    features: dict[str, list[str]],
    optional: dict[str, str],
    known_packages: set[str] | None = None,
) -> list[str]:
    """Return violations of feature minimality and completeness."""
    violations: list[str] = []
    known_packages = set(optional) if known_packages is None else known_packages

    owners = feature_owners(features, optional)
    default_closure = feature_closure(features, "default")
    for name in sorted(default_closure):
        for entry in features.get(name, []):
            if entry.startswith("dep:"):
                violations.append(
                    f"default feature reaches optional capability `{entry[4:]}` via `{name}`"
                )

    for dep in sorted(optional):
        if not owners[dep]:
            violations.append(
                f"optional dependency `{dep}` is not activated by any feature"
            )
        elif len(owners[dep]) > 1:
            violations.append(
                f"optional dependency `{dep}` has several owning features: {owners[dep]}"
            )
        activations = [
            feature
            for feature, entries in features.items()
            for entry in entries
            if entry == f"dep:{dep}"
        ]
        if len(activations) > 1:
            violations.append(
                f"optional dependency `{dep}` is re-activated with `dep:` in {activations}"
            )

    if "full" in features:
        full_closure = feature_closure(features, "full")
        for dep in sorted(optional):
            if not any(owner in full_closure for owner in owners[dep]):
                violations.append(f"aggregate feature `full` does not reach `{dep}`")

    for feature in features:
        for entry in features[feature]:
            if entry.startswith("dep:"):
                if entry[4:] not in optional:
                    violations.append(
                        f"feature `{feature}` activates unknown dependency `{entry}`"
                    )
            elif "/" in entry:
                base = entry.split("/")[0]
                if base not in features and base not in known_packages:
                    violations.append(
                        f"feature `{feature}` references unknown package `{base}`"
                    )

    for cycle in feature_cycles(features):
        violations.append(f"feature cycle: {' -> '.join(cycle)}")

    return violations


def capability_features(features: dict[str, list[str]]) -> list[str]:
    """Features that select a capability or provider (they activate something)."""
    return sorted(
        name
        for name, entries in features.items()
        if name != "default"
        and any(entry.startswith("dep:") or "/" in entry for entry in entries)
    )


def expected_direct_capabilities(
    features: dict[str, list[str]], optional: dict[str, str], feature: str
) -> set[str]:
    owners = feature_owners(features, optional)
    closure = feature_closure(features, feature)
    return {
        optional[dep]
        for dep, owning in owners.items()
        if any(owner in closure for owner in owning)
    }


# --------------------------------------------------------------------------- #
# facade source checks (pure)
# --------------------------------------------------------------------------- #


def _item_complete(text: str) -> bool:
    if text.count("{") == 0:
        return text.endswith(";")
    return text.count("{") == text.count("}")


def facade_items(source: str) -> list[tuple[list[str], str]]:
    """Split source into (attributes, item text) pairs, ignoring comments."""
    lines = source.splitlines()
    items: list[tuple[list[str], str]] = []
    attributes: list[str] = []
    index = 0
    while index < len(lines):
        stripped = lines[index].strip()
        if not stripped or stripped.startswith("//"):
            index += 1
            continue
        if stripped.startswith("#["):
            attribute = stripped
            while attribute.count("[") > attribute.count("]"):
                index += 1
                attribute += " " + lines[index].strip()
            attributes.append(attribute)
            index += 1
            continue
        text = stripped
        while not _item_complete(text):
            index += 1
            if index >= len(lines):
                break
            text += " " + lines[index].strip()
        items.append((attributes, text))
        attributes = []
        index += 1
    return items


MODULE_REEXPORT = re.compile(r"pub use\s+(axvora_[a-z0-9_]+)\s+as\s+([a-z0-9_]+)\s*;")


def check_facade_source(
    source: str, files: list[str], expected_crates: list[str]
) -> list[str]:
    """Return violations: non-composition items or duplicate/missing re-exports."""
    violations: list[str] = []
    extra_files = sorted(set(files) - {"lib.rs"})
    if extra_files:
        violations.append(
            f"facade source contains non-composition files: {extra_files}"
        )

    aliases: dict[str, list[str]] = {}
    for attributes, item in facade_items(source):
        if item.startswith("pub use "):
            match = MODULE_REEXPORT.match(item)
            if match:
                aliases.setdefault(match.group(1), []).append(match.group(2))
            continue
        if item.startswith("pub type "):
            if "=" not in item:
                violations.append(f"facade declares a non-alias type: {item}")
            continue
        if item.startswith("pub fn builder("):
            if "AxvoraBuilder::new()" not in item:
                violations.append(
                    f"facade builder is more than a constructor call: {item}"
                )
            continue
        if item.startswith("mod ") or item.startswith("pub mod "):
            if any("cfg(test)" in attribute for attribute in attributes):
                continue
        violations.append(f"facade contains a non-composition item: {item}")

    seen_aliases: dict[str, str] = {}
    for crate in expected_crates:
        found = aliases.get(crate, [])
        if len(found) != 1:
            violations.append(
                f"capability `{crate}` must be re-exported exactly once, found {found}"
            )
        for alias in found:
            if alias in seen_aliases and seen_aliases[alias] != crate:
                violations.append(
                    f"alias `{alias}` re-exports both `{seen_aliases[alias]}` and `{crate}`"
                )
            seen_aliases[alias] = crate
        if len(set(found)) > 1:
            violations.append(
                f"capability `{crate}` is re-exported under several aliases: {found}"
            )
    return violations


# --------------------------------------------------------------------------- #
# dependency minimality (pure comparison, real data from cargo tree)
# --------------------------------------------------------------------------- #


def check_direct_dependencies(
    feature: str, expected: set[str], actual: set[str]
) -> list[str]:
    violations: list[str] = []
    for package in sorted(actual - expected):
        violations.append(f"feature `{feature}` unexpectedly activates `{package}`")
    for package in sorted(expected - actual):
        violations.append(
            f"feature `{feature}` does not activate its declared `{package}`"
        )
    return violations


def parse_cargo_tree(output: str, root: str) -> set[str]:
    packages = set()
    for line in output.splitlines():
        parts = line.split()
        token = parts[0] if parts else ""
        if token.startswith("axvora-") and token != root:
            packages.add(token)
    return packages


# --------------------------------------------------------------------------- #
# real checks
# --------------------------------------------------------------------------- #


def git_revision() -> dict:
    commit = run(["git", "rev-parse", "HEAD"], check=False).stdout.strip()
    dirty = bool(run(["git", "status", "--porcelain"], check=False).stdout.strip())
    return {"commit": commit or None, "dirty": dirty}


def toolchain() -> dict:
    cargo = run(["cargo", "--version"], check=False).stdout.strip()
    rustc = run(["rustc", "--version"], check=False).stdout.strip()
    return {"cargo": cargo, "rustc": rustc}


def direct_axvora_dependencies(package: str, feature: str | None) -> set[str]:
    command = [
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
    ]
    if feature:
        command += ["--no-default-features", "--features", feature]
    else:
        command += ["--no-default-features"]
    return parse_cargo_tree(run(command).stdout, package)


def cargo_check(package: str, feature: str | None) -> dict:
    command = ["cargo", "check", "-p", package, "--no-default-features"]
    if feature:
        command += ["--features", feature]
    started = time.monotonic()
    result = run(command, check=False)
    return {
        "package": package,
        "feature": feature,
        "command": " ".join(command),
        "exit": result.returncode,
        "seconds": round(time.monotonic() - started, 2),
        "stderr_tail": result.stderr.strip().splitlines()[-3:]
        if result.returncode
        else [],
    }


def cargo_all_features(package: str) -> dict:
    command = ["cargo", "check", "-p", package, "--all-features"]
    started = time.monotonic()
    result = run(command, check=False)
    return {
        "package": package,
        "command": " ".join(command),
        "exit": result.returncode,
        "seconds": round(time.monotonic() - started, 2),
        "stderr_tail": result.stderr.strip().splitlines()[-3:]
        if result.returncode
        else [],
    }


def cargo_test(package: str) -> dict:
    command = ["cargo", "test", "-p", package, "--all-features"]
    started = time.monotonic()
    result = run(command, check=False)
    return {
        "package": package,
        "command": " ".join(command),
        "exit": result.returncode,
        "seconds": round(time.monotonic() - started, 2),
        "stderr_tail": result.stderr.strip().splitlines()[-3:]
        if result.returncode
        else [],
    }


def collect(metadata: dict, *, build: bool, tests: bool) -> dict:
    facade = package_metadata(metadata, FACADE)
    cli = package_metadata(metadata, CLI)

    evidence: dict = {
        "schema": SCHEMA,
        "requirement": "V-EVID-01",
        "title": "Modularity evidence",
        "repo": "axvora",
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "revision": git_revision(),
        "toolchain": toolchain(),
        "feature_graph": {},
        "facade_composition": {},
        "isolated_builds": {},
        "combined_builds": [],
        "package_tests": [],
        "summary": {},
    }
    failures: list[str] = []

    # ---- feature graph -----------------------------------------------------
    graph: dict = {}
    for package in (facade, cli):
        optional = optional_dependencies(package)
        known = {
            dependency.get("rename") or dependency["name"]
            for dependency in package["dependencies"]
        }
        violations = check_feature_graph(package["features"], optional, known)
        failures += [f"{package['name']}: {violation}" for violation in violations]
        graph[package["name"]] = {
            "features": len(package["features"]),
            "optional_capabilities": sorted(optional.values()),
            "capability_features": capability_features(package["features"]),
            "violations": violations,
        }
    evidence["feature_graph"] = graph

    # ---- facade composition ------------------------------------------------
    expected = sorted(
        name.replace("-", "_")
        for name in optional_dependencies(facade).values()
        if name.startswith("axvora-")
    )
    files = sorted(path.name for path in FACADE_SOURCE_DIR.iterdir() if path.is_file())
    source_violations = check_facade_source(
        (FACADE_SOURCE_DIR / "lib.rs").read_text(), files, expected
    )
    direct_facade = {
        dependency["name"]
        for dependency in facade["dependencies"]
        if dependency["name"].startswith("axvora-") and not dependency.get("optional")
    }
    for crate in sorted(direct_facade - FOUNDATIONAL_CRATES):
        source_violations.append(
            f"capability `{crate}` is a hard dependency; capabilities must stay optional"
        )
    failures += [f"facade: {violation}" for violation in source_violations]
    evidence["facade_composition"] = {
        "source_files": [f"crates/axvora/src/{name}" for name in files],
        "capability_re_exports": len(expected),
        "implemented_items": 0 if not source_violations else "see violations",
        "violations": source_violations,
    }

    # ---- isolated builds ---------------------------------------------------
    isolated: dict = {}
    if build:
        for package in (facade, cli):
            features = capability_features(package["features"])
            if package["name"] == FACADE:
                features = sorted(
                    set(features)
                    | {"full"}
                    | set(
                        entry
                        for entry in package["features"].get("full", [])
                        if entry in package["features"]
                    )
                )
            optional = optional_dependencies(package)
            results = []
            for feature in features:
                result = cargo_check(package["name"], feature)
                expected_direct = {
                    crate
                    for crate in {
                        "axvora-core",
                        "axvora-host",
                        "axvora-db",
                    }
                    | expected_direct_capabilities(
                        package["features"], optional, feature
                    )
                    if crate.startswith("axvora-")
                }
                actual_direct = direct_axvora_dependencies(package["name"], feature)
                minimality = check_direct_dependencies(
                    feature, expected_direct, actual_direct
                )
                failures += [
                    f"{package['name']}: {violation}" for violation in minimality
                ]
                if result["exit"]:
                    failures.append(
                        f"{package['name']}: feature `{feature}` does not build in isolation"
                    )
                results.append(
                    {
                        "feature": feature,
                        "exit": result["exit"],
                        "seconds": result["seconds"],
                        "unexpected_dependencies": [
                            violation
                            for violation in minimality
                            if "unexpectedly activates" in violation
                        ],
                        "stderr_tail": result["stderr_tail"],
                    }
                )
            isolated[package["name"]] = {
                "command": f"cargo check -p {package['name']} --no-default-features --features <feature>",
                "results": results,
                "total_seconds": round(sum(item["seconds"] for item in results), 2),
            }
            evidence["combined_builds"].append(cargo_all_features(package["name"]))
        for combined in evidence["combined_builds"]:
            if combined["exit"]:
                failures.append(
                    f"{combined['package']}: combined build failed ({combined['command']})"
                )
    evidence["isolated_builds"] = isolated

    # ---- package tests -----------------------------------------------------
    if tests:
        for package in (FACADE, CLI):
            result = cargo_test(package)
            evidence["package_tests"].append(result)
            if result["exit"]:
                failures.append(f"{package}: package test suite failed")

    builds = [item for value in isolated.values() for item in value["results"]]
    evidence["summary"] = {
        "status": "pass" if not failures else "fail",
        "isolated_features": len(builds),
        "combined_builds": len(evidence["combined_builds"]),
        "package_tests": len(evidence["package_tests"]),
        "failures": failures,
    }
    return evidence


# --------------------------------------------------------------------------- #
# self-test: prove every detector rejects a synthetic violation
# --------------------------------------------------------------------------- #


def self_test() -> int:
    cases: list[tuple[str, bool, object]] = []

    def record(name: str, expected_clean: bool, violations: list[str]) -> None:
        cases.append((name, (not violations) == expected_clean, violations))

    clean_features = {
        "default": [],
        "ai": ["dep:axvora-ai"],
        "api": ["dep:axvora-api"],
        "ai-mcp": ["ai", "axvora-ai/mcp"],
        "full": ["ai", "api"],
    }
    optional = {"axvora-ai": "axvora-ai", "axvora-api": "axvora-api"}
    record("feature graph: clean", True, check_feature_graph(clean_features, optional))
    record(
        "feature graph: default leaks a capability",
        False,
        check_feature_graph({**clean_features, "default": ["api"]}, optional),
    )
    record(
        "feature graph: two owners for one capability",
        False,
        check_feature_graph(
            {**clean_features, "api-extra": ["dep:axvora-api"]}, optional
        ),
    )
    record(
        "feature graph: full misses a capability",
        False,
        check_feature_graph({**clean_features, "full": ["ai"]}, optional),
    )
    record(
        "feature graph: cycle",
        False,
        check_feature_graph({**clean_features, "ai": ["api"], "api": ["ai"]}, optional),
    )

    expected_crates = ["axvora_ai", "axvora_api"]
    clean_source = (
        "//! facade\n"
        "pub use axvora_ai as ai;\n"
        '#[cfg(feature = "api")]\n'
        "pub use axvora_api as api;\n"
        "pub type Result<T> = std::result::Result<T, HostError>;\n"
        "pub fn builder() -> AxvoraBuilder { AxvoraBuilder::new() }\n"
        "#[cfg(test)]\n"
        "mod tests { impl Marker for Thing {} }\n"
    )
    record(
        "facade source: clean",
        True,
        check_facade_source(clean_source, ["lib.rs"], expected_crates),
    )
    record(
        "facade source: reimplemented struct",
        False,
        check_facade_source(
            clean_source + "pub struct LocalAi;\n", ["lib.rs"], expected_crates
        ),
    )
    record(
        "facade source: impl block",
        False,
        check_facade_source(
            clean_source + "impl LocalAi { pub fn run(&self) {} }\n",
            ["lib.rs"],
            expected_crates,
        ),
    )
    record(
        "facade source: duplicate alias",
        False,
        check_facade_source(
            "pub use axvora_ai as ai;\npub use axvora_api as ai;\n",
            ["lib.rs"],
            expected_crates,
        ),
    )
    record(
        "facade source: capability re-exported twice",
        False,
        check_facade_source(
            "pub use axvora_ai as ai;\npub use axvora_ai as other;\n",
            ["lib.rs"],
            expected_crates,
        ),
    )
    record(
        "facade source: missing capability re-export",
        False,
        check_facade_source("pub use axvora_ai as ai;\n", ["lib.rs"], expected_crates),
    )
    record(
        "facade source: extra implementation file",
        False,
        check_facade_source(clean_source, ["lib.rs", "ai.rs"], expected_crates),
    )

    record(
        "direct dependencies: minimal",
        True,
        check_direct_dependencies(
            "ai", {"axvora-core", "axvora-ai"}, {"axvora-core", "axvora-ai"}
        ),
    )
    record(
        "direct dependencies: capability leak",
        False,
        check_direct_dependencies(
            "ai",
            {"axvora-core", "axvora-ai"},
            {"axvora-core", "axvora-ai", "axvora-api"},
        ),
    )
    record(
        "direct dependencies: declared capability missing",
        False,
        check_direct_dependencies("ai", {"axvora-core", "axvora-ai"}, {"axvora-core"}),
    )

    failed = [name for name, ok, _ in cases if not ok]
    for name, ok, detail in cases:
        print(f"[{'ok' if ok else 'FAIL'}] {name}")
        if not ok:
            print(f"       unexpected result: {detail}")
    if failed:
        print(f"self-test: {len(failed)} detector(s) failed", file=sys.stderr)
        return 1
    print(f"self-test: {len(cases)} detectors reject their synthetic violation")
    return 0


# --------------------------------------------------------------------------- #
# entry point
# --------------------------------------------------------------------------- #


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", nargs="?", choices=["check"], default="check")
    parser.add_argument(
        "--self-test", action="store_true", help="prove the detectors reject violations"
    )
    parser.add_argument(
        "--no-build", action="store_true", help="skip compilation (graph + source only)"
    )
    parser.add_argument(
        "--no-tests", action="store_true", help="skip per-package test suites"
    )
    parser.add_argument(
        "--write-evidence",
        action="store_true",
        help=f"write {EVIDENCE_PATH.relative_to(REPO_ROOT)}",
    )
    args = parser.parse_args(argv)

    if args.self_test:
        return self_test()

    evidence = collect(
        cargo_metadata(),
        build=not args.no_build,
        tests=not args.no_tests and not args.no_build,
    )
    if args.write_evidence:
        EVIDENCE_PATH.parent.mkdir(parents=True, exist_ok=True)
        EVIDENCE_PATH.write_text(json.dumps(evidence, indent=2) + "\n")
        print(f"evidence written to {EVIDENCE_PATH.relative_to(REPO_ROOT)}")

    summary = evidence["summary"]
    print(f"feature graph: {len(evidence['feature_graph'])} packages")
    print(
        "facade composition: "
        f"{evidence['facade_composition']['capability_re_exports']} capability re-exports, "
        f"{len(evidence['facade_composition']['violations'])} violations"
    )
    for package, builds in evidence["isolated_builds"].items():
        failed = [item for item in builds["results"] if item["exit"]]
        print(
            f"isolated builds: {package}: {len(builds['results'])} features, "
            f"{len(failed)} failed"
        )
        for item in failed:
            print(f"  failed: {item['feature']}")
    for combined in evidence["combined_builds"]:
        print(
            f"combined build: {' '.join(combined['command'].split()[2:])}: exit {combined['exit']}"
        )
    for test in evidence["package_tests"]:
        print(f"package test: {test['package']} --all-features: exit {test['exit']}")
    print(f"summary: {summary['status']}")
    for failure in summary["failures"]:
        print(f"  - {failure}")
    return 0 if summary["status"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
