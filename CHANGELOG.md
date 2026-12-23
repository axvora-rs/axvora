# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Release target

- `0.2.1` - Stabilization & Hardening (supersedes the unpublished `0.0.2`).

### Added

- `axvora add auth [--jwt] [--oidc] [--session] [--csrf]` enables the `security` facade feature, generates deny-by-default authentication/authorization wiring, and wires it into `src/lib.rs`; `--remove` reverts the managed features and generated files.
- `axvora add database` configures a database, attaches it to a service, and enables the matching facade feature.
- `axvora test [--package NAME]` runs workspace tests with bounded Cargo output.
- `axvora build [--package NAME] [--bin NAME] [--release]` builds the selected application binary.
- `axvora deploy dockerfile` generates a reviewable multi-stage OCI Dockerfile without overwriting an existing path.
- `axvora deploy container` generates the same OCI Dockerfile and, with `--build`, builds a tagged image only after validating Docker availability.
- `axvora deploy compose` generates a Docker Compose topology for the application and selected local services.
- `axvora deploy native` builds the release binary and can install it at a new path or emit a JSON artifact manifest.
- `axvora crypto status` validates the configured crypto policy and an optional inventory file behind the `crypto-config` feature.

### Changed

- Coordinated workspace version bump to `0.0.2` (superseded by the `0.2.1` stabilization release) (`526ce8b`)
- Version policy: `0.0.1 -> 0.0.2 -> 0.2.1` is authoritative; the crates.io `0.1.0`/`0.2.0` artifacts are premature and preserved, never yanked.

## [0.0.1] - 2026-12-19

### Added

- Initial `0.0.1` release.
- Packages: `axvora`, `axvora-cli`.
- Initial commit (`1c6f715`).

### Changed

- Pin first-party dependencies to 0.0.1 commits (`49e3dc4`).
- Rename default branch from main to master (`c06d90c`).
- Record first-party git sources in lockfiles (`8277584`).

## Published crates.io artifacts (no matching tag)

- `0.1.0` - published 2026-12-06.
- `0.2.0` - published 2026-12-16.

These artifacts predate the corrected version policy. No `v0.1.0` or `v0.2.0` tag exists in this repository, and they are preserved for transparency - never yanked or deleted without explicit maintainer authorization. Their archive `.cargo_vcs_info.json` commits do not exist in this history (see `release/historical-archives.json`).

[Unreleased]: https://github.com/axvora-rs/axvora/compare/v0.0.1...HEAD
[0.0.1]: https://github.com/axvora-rs/axvora/releases/tag/v0.0.1
