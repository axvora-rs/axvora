# Public API baseline

Implements [V-ARCH-04](../../../note/vision/registry.json) evidence for
"Interfaces are stable versioned and breaking changes are deliberate", together
with [CONTRACT_VERSIONING.md](../../../CONTRACT_VERSIONING.md) and
[API_STABILITY_REPORT.md](../../../API_STABILITY_REPORT.md).

## Artifacts

| Path | Purpose |
|---|---|
| `tools/axvora-check (api-compat)` | Snapshot, compare, classify and gate public API changes. |
| `api-baseline/axvora/<version>-<features>.json` | Facade baseline per crate version and feature set. |
| `api-baseline/axvora-cli/<version>.json` | CLI baseline per crate version. |
| `api-baseline/MIGRATION_NOTES.md` | Required note for every deliberate breaking change. |

The facade snapshot is extracted from nightly `rustdoc` JSON
(`-Z unstable-options --output-format json`, toolchain `nightly-2026-12-15`).
The CLI snapshot is extracted from clap `--help` for the root command and every
subcommand. The tool documents its limits in its module docstring; the main one
is that re-exports are tracked by target path and kind, while signature changes
*inside* a re-exported upstream item belong to that repository's semver gate.

## Release-baseline procedure

1. **Before changing a public item**, run the checker to see the current state:

   ```sh
   cargo run -p axvora-check -- api-compat check
   ```

2. **Make the change.** Additions are accepted automatically. A removal or a
   signature change fails with the exact identifier, for example
   `axvora(default):reexport AxvoraBuilder`.

3. **For a deliberate breaking change**, add an entry to
   `api-baseline/MIGRATION_NOTES.md` using the template there (reason,
   migration, rollback) and include the identifier in backticks. The checker
   passes only when every reported breaking identifier is covered.

4. **After a version bump or an accepted change**, refresh the baseline and
   review the diff before committing:

   ```sh
   cargo run -p axvora-check -- api-compat snapshot
   git diff -- api-baseline
   ```

5. **On release**, record the SemVer decision (patch/minor/major under the
   `0.x` rule where the minor is the breaking boundary) in the changelog and
   keep the previous baseline file until the release is tagged.

6. **Verify the checker itself** after editing it:

   ```sh
   cargo run -p axvora-check -- api-compat check --self-test
   ```

## Coverage today (local baseline)

Generated from the current dirty worktree at workspace version `0.0.1`:

| Target | Feature set | Items | Baseline file |
|---|---|---:|---|
| `axvora` facade | `default` | 21 | `api-baseline/axvora/0.0.1-default.json` |
| `axvora` facade | `full` | 52 | `api-baseline/axvora/0.0.1-full.json` |
| `axvora-cli` binary | `--all-features` | 252 | `api-baseline/axvora-cli/0.0.1.json` |

These baselines are **local**: they pin the current tree so subsequent changes
are classified. They are not a comparison against the published registry.

## Blocked: release baseline against published crates

`cargo semver-checks check-release` (`cargo-semver-checks 0.52.0` is installed)
cannot provide a trustworthy release baseline for the facade yet:

### Version contradiction (recorded 2026-12-23)

Three sources disagree about the current version:

| Source | Version | Checked how |
|---|---|---|
| Local manifests (`Cargo.toml`, workspace `0.0.1`) | `0.0.1` | `grep '^version' Cargo.toml` |
| Git tags in this checkout | `v0.0.1` (only tag) | `git tag --list` |
| crates.io registry | `0.1.0` (2026-12-06) and `0.2.0` (2026-12-17), `max_version = 0.2.0` | `https://crates.io/api/v1/crates/axvora` |

The published crate is therefore ahead of both the local manifest and the git
tags. SemVer checks need a released baseline on the same version line;
comparing the local `0.0.1` tree against published `0.2.0` would report noise,
not compatibility.

**Authoritative baseline for the next release:** published `0.2.0` on
crates.io. It is the highest published version and the one existing consumers
depend on, so `cargo semver-checks check-release --baseline-version 0.2.0`
(or the next version's `--baseline-rev` pointing at the `v0.2.0` tag) is the
correct comparison once the local tree is realigned to the `0.2.x` line. The
local `0.0.1` snapshot stays authoritative only as the per-commit gate until
that realignment happens; the two baselines answer different questions and
must not be conflated.

### Other blockers

- Facade manifests depend on peer crates that are unpublished at the pinned
  revisions (`branch = "main"` in committed manifests, rev pins locally). Until
  those peers are published at the pinned revs and the facade is repinned, the
  release baseline cannot be reproduced. This is the registry
  `external_blocker`: *Release baseline blocked by peer revisions*.
- The ten secondary repositories run their own semver gates; this repository
  only covers the `axvora` facade and the `axvora` CLI.

When the blocker clears, run `cargo semver-checks check-release -p axvora`
against the authoritative `0.2.0` baseline and attach the result next to the
local baselines; the snapshot checker stays as the per-commit gate.

## CI wiring

`.github/workflows/api-compat.yml` runs the checker on every pull request and
on pushes to `master`. The normal build stays on stable
(`rust-toolchain.toml`); the job installs `nightly-2026-12-15` only for rustdoc
JSON generation, then runs the checker self-test and
`cargo run -p axvora-check -- api-compat check`. A pull request fails when a
public item is removed or changed and its exact identifier is not recorded in
`api-baseline/MIGRATION_NOTES.md`.

