# ADR 0001: Start with a small host and explicit service contracts

- **Status:** Accepted for the initial implementation
- **Date:** 2026-12-05

## Decision

Build the first public surface around `axvora-core`, `axvora-host`, and a facade crate. Keep the service descriptor and lifecycle contract independent of Axum; expose HTTP as a host extension trait. Validate registered startup dependencies and declared route conflicts before startup. Use Axum's native `Router` and Tokio's graceful shutdown primitives.

## Alternatives considered

- **Port APYRA package structure directly:** rejected because AXVORA targets Rust and has no Rust implementation to preserve; copying framework boundaries would create premature crates.
- **One large framework crate:** rejected for now because a separate infrastructure-independent core gives domain-facing contracts a meaningful dependency boundary.
- **Dynamic plugin loading:** deferred; Rust ABI compatibility and dynamic activation are not assumed.

## Trade-offs

The first host has no typed DI container, config loader, provider initialization, dependency version constraints, OpenAPI aggregation, or durable infrastructure. It deliberately does not claim production readiness. Route conflicts are detectable only for routes declared in metadata; Axum remains the routing authority.

## References

- [Axum Router](https://docs.rs/axum/latest/axum/struct.Router.html) for router composition and serving.
- [Tower ServiceBuilder](https://docs.rs/tower/latest/tower/builder/struct.ServiceBuilder.html) for layered request services; no custom middleware stack is introduced yet.
- [Tokio graceful shutdown](https://tokio.rs/tokio/topics/shutdown) for signal-driven shutdown.
- APYRA's README and package manifests in the reference checkout were inspected to inventory parity.

## Verification

The initial workspace check failed because referenced server and worker manifests were absent. This ADR records the first foundation, not a verified release decision; compile and lifecycle checks remain required after the implementation lands.
