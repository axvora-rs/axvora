# AXVORA documentation

Documentation for the `axvora` framework repository.

| Field | Value |
|---|---|
| Layer | Framework (see the ecosystem documentation standard) |
| Profile | Advanced - framework facade, CLI, public contracts, compatibility guarantees |
| Authority | Framework architecture and contracts. Capability implementation details are owned by the capability repositories. |
| Status | Prose and contracts describe `master`. Version sources disagree: workspace `0.2.1`, crates.io max `0.2.0`, git tags `v0.0.1`, release-policy line `0.2.1`. See the coordinator's version policy; treat unreleased links as unreleased. |

## Start here

- [Learning path](learning-path.md) - guided reading and hands-on path.
- [Implementation status](implementation-status.md) - what is implemented and
  what is verified, per requirement.
- [Capability catalog](architecture/capabilities.md) - what the facade exposes.
- [Module metadata v1](architecture/module-manifest-v1.md) - strict metadata validation and embedded-only trust boundary.
- [Architecture rules](engineering/architecture-rules.md) - how to change it.

## Sections

| Section | Owns | Index |
|---|---|---|
| Architecture | Framework structure, boundaries, extension points | [architecture/](architecture/index.md) |
| Engineering | Development, contracts, quality gates, supply chain | [engineering/](engineering/index.md) |
| Security | Facade threat model and capability security pointers | [security/](security/index.md) |
| Decisions | Numbered architecture decision records | [adr/](adr/index.md) |

## Application documentation

- [Application configuration](configuration.md) - typed TOML, precedence, and
  validation.
- [Native binary deployment](native-deployment.md) - building and shipping a
  native binary.
- [Developer Workbench](developer-workbench.md) - the `axvora dev`, `test`,
  `build`, and scaffolding loop.

## Capability repositories

The framework composes capabilities that are documented and owned by their own
repositories. These links point at `master` and are **unreleased**. When citing
behavior, state which source you mean (tag, registry version, or commit).

- [Database architecture and providers](https://github.com/axvora-rs/data/tree/master/docs/database)
- [AI architecture and provider guides](https://github.com/axvora-rs/ai/tree/master/docs/ai)
- [Cryptographic architecture and security guides](https://github.com/axvora-rs/crypto/tree/master/docs/security)
- [Identity and authentication](https://github.com/axvora-rs/identity/tree/master/docs)
- [Runtime and operations](https://github.com/axvora-rs/runtime/tree/master/docs)
- [Agentic engineering harness](https://github.com/axvora-rs/harness/tree/master/docs)
- [Cross-repository examples and integration verification](https://github.com/axvora-rs/integration/tree/master)

## What this layer does not own

- Capability implementation and provider behavior (see the capability repos).
- Ecosystem-wide governance (see the coordinator `docs/`).
- Public presentation and localization (see `axvora-rs.github.io`).

## Verification

- `cargo test --workspace --all-features`
- `cargo test --doc`
- `cargo doc --workspace --all-features --no-deps`

## Release

- [Version policy](version-policy.md) - authoritative release line (`0.2.1`,
  maintainer decision 2026-12-23) and pinning guidance; the generated
  `ecosystem.json` was regenerated from its source manifest on 2026-12-23
  (33 packages at `0.2.1`) and matches this line.
