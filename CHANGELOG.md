# Changelog

All notable changes to AXVORA are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org/). Before
1.0, minor releases may contain breaking changes; they are listed under
**Changed**.

## [Unreleased]

No tagged release exists yet. The entries below summarize the implemented
slices in the current workspace. Capability names describe the actual
contracts and providers; see
[`docs/implementation-status.md`](docs/implementation-status.md) for the
evidence and limitations behind each one.

### Added

- **Host and application model:** builder, lifecycle ordering, typed injection,
  route-conflict and dependency-cycle validation, reverse shutdown, rollback of
  partial startup, and graceful HTTP serving through Axum.
- **Service composition:** embedded services with required/optional
  dependencies, a modular-monolith example, and CLI commands to list, inspect
  and export the service graph (Mermaid/JSON).
- **Scaffolding and extraction:** `axvora new`, `service scaffold`,
  `service enable|disable`, plan-first `service remove`, and plan-first
  `service extract` with a verified standalone HTTP slice.
- **Configuration:** typed TOML application model, `${ENV_VAR}` resolution,
  named profiles with deep merge, and `axvora config check --profile`.
- **HTTP and API foundation:** RFC 9457 problem details, field validation,
  bounded pagination, ETags with RFC 9110 preconditions, idempotency keys,
  allow-listed query filters/sorts with bound placeholders, and an optional
  bearer/tenant/authorization security guard.
- **Data:** optional SQLx providers for SQLite (verified) and PostgreSQL,
  MySQL and MariaDB (compile-verified), named per-service connections,
  provider-neutral transactions, and service-owned SQL migrations with
  checksums and status.
- **Capability crates:** messaging (outbox/inbox contracts), jobs, storage,
  documents, transfer (CSV/JSON-lines/XML, optional XLSX), audit
  (hash-chained), notifications, integration, workflow, calendar, flags, and
  i18n.
- **AI boundary:** optional provider-neutral `axvora-ai` contracts with a
  deterministic test provider; no network provider, agent, memory or RAG
  implementation is claimed.
- **Crypto:** optional policy/inventory foundation, hybrid post-quantum TLS
  (X25519MLKEM768, SecP256r1MLKEM768) verified on loopback, and OpenBao Transit
  key adapters integration-tested against an ephemeral instance.
- **Facade composition:** every capability behind its own optional Cargo
  feature, with additive-only dependencies between capabilities.
- **Engineering system:** architecture-boundary checks, feature-matrix checks,
  RustSec/deny policy, documentation gates, an evidence-based harness under
  `.harness/`, ADRs, and `just quality` mirroring CI.

### Known limitations

- PostgreSQL, MySQL and MariaDB real-server conformance tests are not yet run
  in this environment.
- No durable broker, worker process, S3/Azure storage, SMTP transport or OIDC
  provider is implemented.
- Telemetry, rate limiting and circuit breakers are deferred.
- No production readiness, security audit or performance evidence is claimed.

## Release links

- Repository: <https://github.com/axvora-rs/axvora>
- Security policy: [`SECURITY.md`](SECURITY.md)
- Roadmap: [`ROADMAP.md`](ROADMAP.md)
