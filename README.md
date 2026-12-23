<div align="center">

# AXVORA

**The composable application framework for Rust.**

**Build backends. Not infrastructure.**

Write once. Compose freely. Deploy independently.

[![Language](https://img.shields.io/badge/Rust-native-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![HTTP](https://img.shields.io/badge/HTTP-Axum-475569?style=flat-square)](https://github.com/tokio-rs/axum)
[![License](https://img.shields.io/badge/License-Apache%202.0-2563eb?style=flat-square)](LICENSE)
[![Status](https://img.shields.io/badge/Status-Active%20Development-d97706?style=flat-square)](docs/implementation-status.md)

[Quickstart](#quickstart) · [Capabilities](#capabilities) · [Architecture](#architecture) · [Roadmap](#roadmap) · [Contributing](#contributing)

</div>

---

AXVORA is a modular, async-first application framework built on **Rust, Axum and Tokio**. It brings service composition, infrastructure integration and enterprise application capabilities into a single, extensible foundation.

Start with a small HTTP application. Add capabilities as your requirements grow. Build a modular monolith, then move selected services into independent processes when your deployment needs change.

Keep your business logic at the center — not the infrastructure surrounding it.

> [!IMPORTANT]
> AXVORA is under active development. The application host and several capability foundations are implemented; distributed deployment, production integrations and security verification are ongoing. The public API may change. See the [implementation status](docs/implementation-status.md) before adopting a capability in production.

## Why AXVORA?

| Principle | What it means for your application |
| :--- | :--- |
| **Business logic first** | Reuse infrastructure instead of rebuilding it for every service. |
| **Compose, don't inherit** | Assemble independent services and optional capabilities using explicit Rust interfaces. |
| **Deploy on your terms** | Design for embedded, standalone and hybrid deployment without rewriting domain logic. |
| **Bring your own infrastructure** | Choose database engines, identity providers, storage backends, brokers and AI models according to your needs. |
| **Pay for what you use** | Opt in to capabilities through Cargo features and provider configuration. Avoid mandatory infrastructure for simple applications. |
| **Security by design** | Make authorization, tenant boundaries, secure transport and cryptographic policy explicit. |

## Quickstart

### Prerequisites

- Rust **1.94 or newer** (MSRV; edition 2024). The repository's
  `rust-toolchain.toml` pins `stable`, which must satisfy the MSRV.
- Git, if working from a checkout.
- Docker or compatible infrastructure only for examples and integration tests that require external services.

### Install from crates.io

The authoritative line is `0.2.1`. Always pin it explicitly: a bare
`cargo add axvora` resolves the historical `0.2.0` artifact, which is a
premature release kept only for transparency (see
[`docs/version-policy.md`](docs/version-policy.md)). AXVORA is pre-1.0: APIs
may change between minor releases.

```toml
[dependencies]
axvora = "0.2.1"
# Opt in to capabilities, e.g.:
# axvora = { version = "0.2.1", features = ["sqlite", "security", "jobs"] }
```

The `axvora` facade's default feature set is empty beyond the host/core;
each capability (database providers, auth, messaging, storage, AI, …) is
an explicit feature. See [Capabilities](#capabilities) for the feature
map and maturity per capability. The `axvora` repo itself contains the
facade and CLI (`axvora-cli`); capability crates live in the sibling
repositories listed in the [organization profile](https://github.com/axvora-rs/.github/blob/main/profile/README.md).

### Run the minimal application

The runnable examples live in the
[integration repository](https://github.com/axvora-rs/integration), not in
this workspace (`axvora` + `axvora-cli` only). Clone it and run from its root:

```sh
git clone https://github.com/axvora-rs/integration
cd integration
cargo run -p example-minimal
```

In another terminal (the default development listener is `127.0.0.1:3000`;
override with `AXVORA_LISTEN_ADDR`):

```sh
curl http://localhost:3000/hello
curl http://localhost:3000/health/live
```

The minimal example demonstrates HTTP routing and service lifecycle without a database or message broker. Its source lives in the [integration repository](https://github.com/axvora-rs/integration/tree/master/examples/minimal).

### Explore the modular application and CLI

From the integration checkout above:

```sh
cargo run -p example-modular-monolith
```

```sh
cargo run -p axvora-cli -- --help
```

The [modular monolith example](https://github.com/axvora-rs/integration/tree/master/examples/modular-monolith) demonstrates composing services with declared dependencies. The CLI exposes the commands available in your checkout; consult its help before using optional or newly introduced commands.

Check an application before running it:

```sh
cargo run -p axvora-cli -- doctor
cargo run -p axvora-cli -- doctor --json
```

The doctor checks `Cargo.toml`, the selected `axvora.toml`, and service manifests and dependencies. It does not connect to databases or start external services.

## Architecture

AXVORA separates business logic from infrastructure through explicit service contracts, a composition root and optional providers.

```mermaid
flowchart TD
    APP[Business services] --> HOST[AXVORA Application Host]
    HOST --> MODEL[Configuration & service graph]
    HOST --> HTTP[HTTP / Axum]
    HOST --> CAP[Capability interfaces]
    CAP --> DATA[Data & transactions]
    CAP --> AUTH[Identity & authorization]
    CAP --> MSG[Messaging & jobs]
    CAP --> ENTERPRISE[Storage & enterprise capabilities]
    CAP --> AI[AI & MCP]
    CAP --> SEC[Cryptographic security]
    DATA --> PROVIDERS[Optional infrastructure providers]
    AUTH --> PROVIDERS
    MSG --> PROVIDERS
    ENTERPRISE --> PROVIDERS
    AI --> PROVIDERS
    SEC --> PROVIDERS
```

*Conceptual architecture: not every capability or provider shown is fully implemented.*

### One service model, multiple deployment targets

The deployment model is designed around the same application contracts in three topologies:

| Embedded | Standalone | Hybrid |
| :--- | :--- | :--- |
| Multiple services in one process. | A service running in its own process. | A combination of local and remote services. |
| Simple development and shared runtime resources. | Independent scaling and operational isolation. | Incremental extraction without replacing the application architecture. |
| Working example available. | Under development. | Under development. |

Remote communication has different failure and consistency guarantees from local calls. AXVORA aims to preserve domain logic while keeping those differences explicit.

### Architectural boundaries

- **Domain and application:** business rules, use cases and public service contracts.
- **Application Host:** dependency validation, configuration, initialization, HTTP composition and lifecycle.
- **Capabilities:** focused interfaces for infrastructure concerns.
- **Providers:** replaceable implementations backed by existing libraries and external systems.

A service should not depend on another service's private persistence or implementation details. Infrastructure choices belong in the composition layer.

## Capabilities

AXVORA is designed as a set of independently useful building blocks rather than a mandatory full-stack runtime.

| Capability | Scope | Current maturity |
| :--- | :--- | :--- |
| **Core & Host** | Service registration, dependency validation, HTTP composition, lifecycle | Implemented foundation |
| **Service Communication** | Typed requests, replaceable in-process and HTTP transports | Local handler dispatch and bounded authenticated HTTP calls; discovery remains pending |
| **Configuration & CLI** | TOML, service catalog, graph diagnostics, database commands | Partial |
| **HTTP & Query** | Problem Details, validation, pagination, conditional requests, filtering | Initial implementation |
| **Data** | Named connections, provider registry, transactions, migrations, optional ORMs | Partial / experimental providers |
| **Identity & Authorization** | Authentication contracts, JWT, API keys, RBAC, ABAC, tenancy | Initial implementation |
| **Messaging & Jobs** | Event contracts, outbox/inbox, retries, queues and scheduling | Initial implementation; durable providers pending |
| **Storage & Documents** | Streaming storage, filesystem provider, document utilities | Initial implementation |
| **Import & Export** | CSV, JSON Lines, XML and optional XLSX | Initial implementation |
| **Enterprise Services** | Audit, notifications, integrations, workflows, calendar, feature flags, i18n | Initial implementations |
| **Crypto** | Crypto policies, inventory, hybrid TLS and key-management contracts | Partial; targeted local tests reported |
| **AI & MCP** | Model providers, tools, MCP, RAG and agent execution | Roadmap / active development |
| **Observability & Resilience** | Tracing, metrics, health aggregation and resilience policies | Roadmap / active development |

The table is a high-level orientation, not a production support matrix. Check the [implementation status](docs/implementation-status.md) for precise guarantees, test evidence and known limitations.

Enable `service-communication` to inject a typed `ServiceClient` into services that declare its capability. Register typed handlers with `InProcessServiceTransportBuilder` for embedded calls, or add `service-http` to use the authenticated HTTP transport. Endpoint maps and bearer credentials are currently constructed in the application composition root; see [service communication](docs/architecture/service-communication.md).

## AXVORA Data

Data access is designed around the architectural separation of engines, drivers, pools, dialects, transactions and optional ORM integrations, inspired by SQLAlchemy.

- Named database connections scoped to individual services.
- Multiple database engines within an application.
- Provider-native access for database-specific operations.
- Explicit transaction ownership and service-owned migrations.
- Optional ORM integrations, without making one ORM a framework-wide requirement.

| Database | Reported verification |
| :--- | :--- |
| SQLite | Local in-memory query, transaction and migration tests |
| PostgreSQL | Optional provider compiled; real-server verification pending in the last database report |
| MySQL | Optional provider compiled; real-server verification pending in the last database report |
| MariaDB | Experimental; real-server verification pending in the last database report |
| SQL Server, Oracle and additional databases | Planned or subject to provider evaluation |

Portable operations must respect provider-specific semantics. AXVORA does not claim that all databases offer identical transaction, query or migration guarantees.

## AXVORA Crypto

AXVORA takes a crypto-agile approach: separate transport security, data encryption, digital signatures, identity and key management rather than binding the application to a single algorithm.

The current cryptographic foundation includes policy validation, service-scoped configuration, a machine-readable inventory and an optional Rustls/AWS-LC-RS adapter. Targeted local tests have covered hybrid TLS 1.3 negotiation, mutual TLS, certificate validation and downgrade rejection.

Envelope encryption, production KMS backends, key rotation and migration, SPIFFE integration and post-quantum signatures remain part of the security roadmap.

Hybrid post-quantum key exchange is not equivalent to complete post-quantum security. External transport paths and independent cryptographic review must be verified before high-assurance production use.

## AXVORA AI

AI is designed as an optional infrastructure capability, not a requirement for ordinary applications.

The roadmap includes:

- Local and cloud model providers with capability-aware routing.
- Model Context Protocol (MCP) clients and servers using the official Rust SDK.
- Explicitly registered, typed tools backed by existing application use cases.
- Retrieval-augmented generation, embeddings and pluggable vector stores.
- Bounded agent execution, durable workflows and evaluation.
- Authorization, tenant isolation, privacy policies and auditability outside the model.

A business service should remain usable with or without AI. AI-generated tool calls must never bypass the service's ordinary access controls.

## Developer workflow

AXVORA's development model combines Cargo workspaces, optional features, repository-local documentation and executable engineering checks.

Run the standard workspace checks from the repository root:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Additional checks, including dependency audits, feature combinations and real-provider integration tests, are documented in the repository. Some require optional Cargo tools or external test infrastructure.

The [Agentic Engineering Harness](AGENTS.md) approach uses repository-local instructions, structured requirements, quality gates and persistent verification evidence to support reliable agent-assisted development. AI tooling is not required to use the framework.

## Roadmap

The roadmap prioritizes working vertical slices over a large collection of unverified interfaces.

| Milestone | Focus |
| :--- | :--- |
| Foundation | Service composition, configuration, lifecycle and provider architecture |
| Developer experience | Scaffolding, service management, local development and safe extraction |
| Distributed runtime | Standalone and hybrid deployment, service communication and durable messaging |
| Data infrastructure | Real-provider verification, migrations, dialects and optional ORM integrations |
| Enterprise capabilities | Identity, authorization, storage, jobs, reports, notifications and workflows |
| Crypto & AI | External key management, encryption lifecycle, MCP, model providers and retrieval |
| Release readiness | End-to-end tests, failure recovery, independent security review and reproducible benchmarks |

Follow [implementation-status.md](docs/implementation-status.md) for the actual progress and current blockers. Roadmap entries are goals, not commitments to specific release dates.

## Documentation

| Resource | Purpose |
| :--- | :--- |
| [Examples](https://github.com/axvora-rs/integration/tree/master/examples) | Minimal and modular application examples |
| [Architecture](docs/architecture/) | Design decisions, contracts and boundaries |
| [ADRs](docs/adr/) | Architectural decisions and trade-offs |
| [Database documentation](https://github.com/axvora-rs/data/tree/master/docs/database) | Provider capabilities, transactions and migrations |
| [Engineering standards](docs/engineering/) | Quality requirements and development practices |
| [Implementation status](docs/implementation-status.md) | Verified behavior, unfinished work and limitations |
| [Agent instructions](AGENTS.md) | Repository conventions for coding agents and contributors |

## Contributing

Contributions should prioritize correctness, simplicity, secure defaults and practical extensibility.

Before submitting a change, review the applicable architecture decisions and [repository instructions](AGENTS.md), add tests for the changed behavior and run the relevant quality gates. Changes to public contracts, provider guarantees or security policies should include clear rationale and verification evidence.

For security-sensitive findings, use a private reporting channel when one is available. Avoid publishing credentials, confidential information or exploit details in public issues.

## License

AXVORA is licensed under the [Apache License, Version 2.0](LICENSE).

---

<div align="center">

**AXVORA** · Build the application. Compose the infrastructure.

</div>

## Release notes

See [CHANGELOG.md](CHANGELOG.md) for version changes.
