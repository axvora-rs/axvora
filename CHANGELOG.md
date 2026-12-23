# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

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

## [0.0.1] - 2026-12-19

### Added

- Initial `0.0.1` release.
- Packages: `axvora`, `axvora-cli`.

[0.0.1]: https://github.com/axvora-rs/axvora/releases/tag/v0.0.1
