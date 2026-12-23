# API compatibility

Treat exported Rust types, methods, feature flags, CLI commands, configuration keys, service manifests, and migration formats as public contracts when consumers can depend on them.

## Rules

- Prefer additive changes and explicit deprecation periods. Do not silently change defaults, ordering, error meaning, serialization, or feature activation.
- Document invariants, errors, cancellation, lifecycle ordering, security assumptions, and MSRV where they affect consumers.
- A breaking change requires an ADR, migration notes, and review of all workspace callers and examples.
- Preserve unknown-field rejection for configuration unless forward-compatibility has a deliberate contract.
- Keep facade re-exports intentional; do not leak provider implementation types by accident.

## Verification

Run `cargo doc --workspace --no-deps` with warnings denied, public API tests, feature checks, and `cargo semver-checks check-release` where a prior published baseline exists. A first unreleased snapshot without a comparison baseline is `NOT_APPLICABLE`, not a compatibility pass. For the facade and CLI, run `python3 tools/api-compat/api_compat.py check` against the checked-in baseline and record deliberate breaks in `api-baseline/MIGRATION_NOTES.md`; see [api-baseline.md](api-baseline.md). See [ADR 0001](../adr/0001-framework-foundation.md), [ADR 0003](../adr/0003-application-configuration.md), and the [release skill](../../.agents/skills/axvora-release-quality/SKILL.md).
