#!/usr/bin/env python3
"""Learning documentation gate (V-FUT-05).

Validates ``docs/learning-path.md``: required sections, resolvable local links,
CLI commands grounded in the real ``axvora`` command surface, and an adoption
section that states how adoption is measured without inventing metrics.
``--self-test`` proves each check accepts a compliant fixture and rejects a
synthetic violation.

Stdlib only. Exit codes: 0 pass, 1 a check failed, 2 bad input.
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path
from typing import Callable

ROOT = Path(__file__).resolve().parents[2]
DOC = "docs/learning-path.md"
CLI_SOURCE = "apps/cli/src/cli.rs"

REQUIRED_SECTIONS = ("## Getting started", "## Concepts", "## Tutorials", "## Adoption")

REQUIRED_LINKS = (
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
)

LINK = re.compile(r"\[[^\]]*\]\(([^)]+)\)")
CLI_COMMAND = re.compile(r"\baxvora ([a-z][a-z0-9-]*)")

ADOPTION_TERMS = ("ANALYTICS.md", "crates.io", "GitHub", "no telemetry", "not users")


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def doc_text(root: Path) -> str | None:
    path = root / DOC
    return read(path) if path.is_file() else None


def local_links(text: str) -> list[str]:
    links: list[str] = []
    for target in LINK.findall(text):
        target = target.strip().split("#", 1)[0]
        if not target or "://" in target or target.startswith(("mailto:", "#")):
            continue
        links.append(target)
    return links


def check_sections(root: Path) -> list[str]:
    text = doc_text(root)
    if text is None:
        return [f"missing {DOC}"]
    return [
        f"{DOC} is missing section {section!r}"
        for section in REQUIRED_SECTIONS
        if section not in text
    ]


def check_links(root: Path) -> list[str]:
    text = doc_text(root)
    if text is None:
        return [f"missing {DOC}"]
    base = (root / DOC).parent
    errors = [
        f"{DOC} links missing local path {target!r}"
        for target in local_links(text)
        if not (base / target).exists()
    ]
    errors.extend(
        f"{DOC} does not link {target!r}"
        for target in REQUIRED_LINKS
        if target not in local_links(text)
    )
    return errors


def check_cli_commands(root: Path) -> list[str]:
    text = doc_text(root)
    if text is None:
        return [f"missing {DOC}"]
    cli = root / CLI_SOURCE
    if not cli.is_file():
        return [f"missing {CLI_SOURCE}"]
    source = read(cli).lower()
    commands = sorted(set(CLI_COMMAND.findall(text)))
    return [
        f"{DOC} names unknown axvora command {command!r}"
        for command in commands
        if command not in source
    ]


def check_adoption(root: Path) -> list[str]:
    text = doc_text(root)
    if text is None:
        return [f"missing {DOC}"]
    if "## Adoption" not in text:
        return [f"{DOC} has no adoption section"]
    section = text.split("## Adoption", 1)[1]
    lowered = section.lower()
    return [
        f"adoption section does not state {term!r}"
        for term in ADOPTION_TERMS
        if term.lower() not in lowered
    ]


CHECKS: tuple[tuple[str, Callable[[Path], list[str]]], ...] = (
    ("sections", check_sections),
    ("links", check_links),
    ("cli-commands", check_cli_commands),
    ("adoption", check_adoption),
)


def run_checks(root: Path) -> list[str]:
    errors: list[str] = []
    for _, check in CHECKS:
        errors.extend(check(root))
    return errors


GOOD_DOC = """# Learning path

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
"""


def fixture_root(
    tmp: Path,
    *,
    drop_section: str | None = None,
    omit_link: str | None = None,
    bad_command: bool = False,
    drop_adoption_term: str | None = None,
) -> Path:
    root = tmp / "axvora"
    root.mkdir()
    text = GOOD_DOC
    if drop_section:
        text = text.replace(f"## {drop_section}\n", "")
    if omit_link:
        text = text.replace(f"({omit_link})", "(missing.md)")
    if bad_command:
        text = text.replace("axvora doctor", "axvora frobnicate")
    if drop_adoption_term:
        text = text.replace(drop_adoption_term, "")
    doc = root / DOC
    doc.parent.mkdir(parents=True)
    doc.write_text(text, encoding="utf-8")
    (root / "README.md").write_text("# readme\n", encoding="utf-8")
    for rel in REQUIRED_LINKS:
        path = (root / "docs" / rel).resolve()
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"# {rel}\n", encoding="utf-8")
    cli = root / CLI_SOURCE
    cli.parent.mkdir(parents=True)
    cli.write_text("enum Command { New, Doctor, Dev }\n", encoding="utf-8")
    return root


def self_test() -> bool:
    ok = True
    cases = (
        ("control", {}, False),
        ("missing adoption section", {"drop_section": "Adoption"}, True),
        ("broken local link", {"omit_link": "configuration.md"}, True),
        ("unknown CLI command", {"bad_command": True}, True),
        ("adoption not measured from facts", {"drop_adoption_term": "crates.io"}, True),
    )
    print(
        "V-FUT-05 learning-docs gate self-test (control accepted, violations rejected)"
    )
    for label, options, should_reject in cases:
        with tempfile.TemporaryDirectory() as tmp:
            errors = run_checks(fixture_root(Path(tmp), **options))
        rejected = bool(errors)
        passed = rejected == should_reject
        ok = ok and passed
        detail = f" ({errors[0]})" if errors else ""
        print(
            f"[self-test] {'PASS' if passed else 'FAIL'} {label}: "
            f"{'rejected' if rejected else 'accepted'}{detail}"
        )
    print(f"[self-test] {'PASSED' if ok else 'FAILED'}")
    return ok


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="V-FUT-05 learning documentation gate."
    )
    parser.add_argument("--root", default=str(ROOT), help="axvora repository root")
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="prove each check rejects a synthetic violation",
    )
    args = parser.parse_args(argv)
    if args.self_test:
        return 0 if self_test() else 1
    root = Path(args.root).resolve()
    errors = run_checks(root)
    if errors:
        for error in errors:
            print(f"FAIL {error}")
        print("LEARNING-DOCS GATE FAILED")
        return 1
    text = doc_text(root) or ""
    print(
        f"LEARNING-DOCS GATE PASSED ({DOC}: {len(CHECKS)} checks, "
        f"{len(REQUIRED_SECTIONS)} sections, "
        f"{len(set(CLI_COMMAND.findall(text)))} CLI commands grounded)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
