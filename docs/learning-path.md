# Learning path

An ordered way for a developer to learn AXVORA, from the first HTTP service to
a deployed, composable application. Each step links the maintained reference
instead of repeating it.

Outcome: you can create a project, explain the core concepts, run the
tutorials that match your goal, and decide whether to adopt AXVORA with
measurable evidence.

The complete reference index is [docs/index.md](index.md).

## Getting started

Prerequisites: Rust 1.94 or newer (`rust-toolchain.toml` pins `stable`) and
`just` for repository tasks. Docker is only needed for examples and integration
tests that use external services.

### Create and run a project

```sh
axvora new my-app --directory ~/src/my-app
cd ~/src/my-app
axvora doctor                 # Cargo.toml, axvora.toml, service graph
axvora config check           # validate configuration
axvora dev                    # test, build, run, watch, readiness-check
```

In another terminal:

```sh
curl http://127.0.0.1:3000/
curl http://127.0.0.1:3000/health/live
```

Then:

```sh
axvora test                   # workspace tests with bounded Cargo output
axvora build --release        # build the application binary
```

`axvora new --sqlite` configures a local SQLite database and isolated
lifecycle tests when you want persistence from the start.

### Run the reference examples

The runnable examples live in the
[integration repository](https://github.com/axvora-rs/integration):

```sh
git clone https://github.com/axvora-rs/integration
cd integration
cargo run -p example-minimal
```

See the [repository README](../README.md) for the full quickstart and the
[developer workbench](developer-workbench.md) for every CLI workflow.

## Concepts

Read these in order; each row resolves to the owning document.

| Concept | What it means | Start with |
|---|---|---|
| Application host | Composes configuration, services, HTTP and lifecycle. | [ADR 0001](adr/0001-framework-foundation.md), [capabilities](architecture/capabilities.md) |
| Service | A bounded unit with a typed contract and declared dependencies. | [service communication](architecture/service-communication.md) |
| Capability and provider | A focused interface plus a replaceable implementation (database, identity, storage, AI, crypto). | [capabilities](architecture/capabilities.md), [ADR 0004](adr/0004-capability-crates.md) |
| Feature | An explicit Cargo opt-in; the default graph stays minimal. | [README capabilities](../README.md), [configuration](configuration.md) |
| Configuration | Typed TOML with secure defaults and validated precedence. | [configuration](configuration.md), [ADR 0003](adr/0003-application-configuration.md) |
| Data and transactions | Named connections, explicit transaction ownership, versioned migrations. | [ADR 0002](adr/0002-database-provider-foundation.md), [ADR 0006](adr/0006-transaction-lifecycle-contract.md) |
| Security and tenancy | Fail-closed authorization, tenant scoping, redacted diagnostics. | [ADR 0005](adr/0005-http-security-guard.md), [threat model](security/threat-model.md) |
| Contract and compatibility | Public API, features, CLI and manifests are contracts. | [API compatibility](engineering/api-compatibility.md) |
| Lifecycle and maturity | What "implemented", "partial" and "experimental" actually mean. | [implementation status](implementation-status.md) |

## Tutorials

Pick the track that matches your goal. All commands are real CLI commands in
this checkout; run `axvora --help` for the current surface.

| # | Goal | Command or example | Reference |
|---|---|---|---|
| 1 | Serve one HTTP endpoint | `cargo run -p example-minimal` (integration checkout) | [README quickstart](../README.md) |
| 2 | Compose dependent services in one process | `cargo run -p example-modular-monolith` | [service communication](architecture/service-communication.md) |
| 3 | Learn the developer loop | `axvora dev`, `axvora test`, `axvora build` | [developer workbench](developer-workbench.md) |
| 4 | Add persistence and migrations | `axvora add database --dry-run`, `axvora add database`, `axvora db migrate --service <name>`, `axvora remove database <name>`, `axvora recover` (conflict-aware rollback of interrupted database composition) | [ADR 0002](adr/0002-database-provider-foundation.md) |
| 5 | Add authentication | `axvora add auth` adds the deny-by-default API-key layer; JWT/OIDC/session/CSRF flags are reserved and fail explicitly until their wiring is implemented | [ADR 0005](adr/0005-http-security-guard.md) |
| 6 | Add structured logging | `axvora add observability` enables the optional logging feature and wires the supported application entry point; removal preserves features and source it does not own | [Developer workbench](developer-workbench.md) |
| 7 | Validate module metadata | `axvora module validate` checks the strict embedded-module metadata contract offline; validation does not load or execute module code | [Module metadata v1](architecture/module-manifest-v1.md) |
| 6 | Scaffold a CRUD resource | `axvora resource scaffold accounts` | [developer workbench](developer-workbench.md) |
| 7 | Inspect and exercise the API | `axvora api routes`, `axvora api openapi`, `axvora api request`, `axvora api test-draft` | [developer workbench](developer-workbench.md) |
| 8 | Deploy | `axvora deploy dockerfile`, `axvora deploy compose`, `axvora deploy native` | [native deployment](native-deployment.md) |
| 9 | Try a hybrid topology | `cargo run -p example-hybrid` | [integration README](https://github.com/axvora-rs/integration) |
| 10 | Explore optional AI capabilities | `cargo run -p example-contracts` | [capabilities](architecture/capabilities.md), [ADR 0010](adr/0010-ai-capability-boundary.md) |

Before relying on a tutorial for production, check
[implementation-status.md](implementation-status.md): it separates verified
behaviour from roadmap items.

## Adoption

Adoption is a decision backed by evidence, not a download count.

| Stage | Question | Evidence to collect |
|---|---|---|
| **Evaluate** | Does it fit the problem? | The minimal example runs; `axvora doctor` is clean; you have read the capability maturity table. |
| **Pilot** | Does it work in one real service? | One non-critical service, pinned versions, tests, and a measured time-to-first-endpoint. |
| **Adopt** | Can the team own it? | Upgrade and rollback rehearsed, an owner assigned, and the gates in the release checklist recorded. |
| **Scale** | Does it keep paying off? | Upgrade cost per release, incident count, and the services that depend on it. |

**How adoption is measured.** The ecosystem's privacy-conscious analytics plan
is `marketing/ANALYTICS.md` in the coordinator checkout. It reports a funnel
(Discover, Try, Succeed, Contribute, Adopt) from first-party facts: GitHub
stars/forks/issues and traffic, crates.io download totals, docs page versions,
and named external projects that depend on `axvora-*`. It explicitly treats
crates.io downloads as verification-era noise, **not users**, and forbids
modelled conversion rates or "estimated users". AXVORA adds **no telemetry** to
the crates; teams measuring their own adoption should track pilot services,
time to first endpoint, upgrade effort and incidents rather than sending data
to the project.

## Where to get help

- [Implementation status](implementation-status.md) for what actually works.
- [ADRs](adr/) for why a boundary exists.
- The documentation site generated from `axvora-rs.github.io/` in the
  ecosystem checkout.
- The capability repository READMEs for provider-specific setup.
- Issues and discussions on the owning GitHub repository; security reports
  follow [SECURITY.md](../SECURITY.md).
