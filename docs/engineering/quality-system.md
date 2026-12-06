# AXVORA engineering quality system

Enforceable quality rules for the AXVORA Rust workspace. This document is the
source of truth for how we decide trade-offs, which gates block a merge, and how
exceptions are recorded. It is intentionally opinionated and evidence-based:
nothing here claims production readiness that has not been verified.

## 1. Purpose and scope

Applies to every crate, binary, example, migration, and configuration file in
this workspace.

This file is the policy and exception register. Detailed guidance lives in
[engineering principles](principles.md), [Rust guidelines](rust-guidelines.md),
[clean code](clean-code.md), [architecture rules](architecture-rules.md),
[security standards](security-standards.md), [testing strategy](testing-strategy.md),
[dependency policy](dependency-policy.md), [performance policy](performance-policy.md),
[API compatibility](api-compatibility.md), [quality gates](quality-gates.md),
[review checklist](review-checklist.md), [external skill inventory](skill-inventory.md),
and [definition of done](definition-of-done.md).

Goals, in order:

1. Correct, secure behaviour at trust boundaries.
2. Reliable, data-safe operation under failure.
3. Simple, readable code that a new maintainer can change safely.
4. Testable seams and meaningful automated tests.
5. Extensibility without speculative abstraction.
6. Performance that is measured, not assumed.

## 2. Trade-off priority

When principles conflict, resolve in this order (highest first):

1. Correctness and security.
2. Reliability and data integrity.
3. Simplicity and readability.
4. Maintainability and testability.
5. Extensibility.
6. Measured performance.

Do not introduce an abstraction, trait, generic layer, or indirection unless it
solves a present, concrete problem. YAGNI beats theoretical purity. A copied
three-line block is preferable to a premature abstraction that leaks.

## 3. Authoritative references

Use current upstream sources, not memory:

- Microsoft Pragmatic Rust Guidelines
- Rust API Guidelines
- The Rust Book, the Rust Reference, and the Rustonomicon
- The Cargo Book and the Clippy lint list
- RustSec Advisory Database
- OWASP ASVS and OWASP API Security Top 10

When a library API, flag, or version is in question, consult current
documentation before writing code.

## 4. Non-negotiable rules

1. `unsafe` is forbidden workspace-wide (`unsafe_code = "forbid"`). Any future
   exception requires an ADR, a safety comment, and a focused test.
2. Library crates must not panic on attacker-controlled or configuration input.
   Return typed errors. `unwrap`/`expect` are denied by CI outside tests.
3. Do not log secrets, credentials, tokens, database URLs with passwords, or
   personal data. Redact at the type boundary.
4. Validate and bound all external input: HTTP bodies, headers, query strings,
   config files, environment variables, service manifests, migrations.
5. A database or broker provider must remain optional. No provider may become a
   hard dependency of the core contracts.
6. Do not claim production readiness without integration, security, and
   operational evidence recorded in `docs/implementation-status.md`.
7. Every public behaviour change updates its documentation and, where relevant,
   the implementation status.
8. New dependencies require justification: maintenance status, license,
   advisory history, and size. Prefer the standard library and existing crates.

## 5. Blocking quality gates

A change is mergeable only when every gate below passes on the exact commit
under review. "It passes locally" without the command output is not evidence.

| Gate | Command | Blocks merge |
|---|---|---|
| Format | `cargo fmt --all -- --check` | Yes |
| Compile (all targets) | `cargo check --workspace --all-targets` | Yes |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | Yes |
| Tests | `cargo nextest run --workspace` | Yes |
| Docs | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | Yes |
| Security and supply chain | `just security` (live `cargo audit` findings must exactly match the unexpired register; then `cargo audit` and `cargo deny check`) | Yes |
| Unused dependencies | `cargo machete` | Yes |
| Optional features | feature matrix (see below) | Yes |
| Architecture | `just architecture` | Yes |

`cargo test --workspace` is an acceptable fallback when `cargo nextest` is not
installed; CI uses nextest.

### 5.1 Feature matrix

Optional database providers and security/transfer capabilities must compile in
isolation and in supported combinations:

```sh
cargo check -p axvora-db --features sqlite
cargo check -p axvora-db --features postgres
cargo check -p axvora-db --features mysql
cargo check -p axvora-db --features 'sqlite,postgres,mysql'
cargo check -p axvora-cli --features 'sqlite,postgres,mysql'
cargo check -p axvora-auth --features jwt
cargo check -p axvora-transfer --features xlsx
cargo check -p axvora-host --features security
```

Features must be additive and must not silently change unrelated defaults.

## 6. CI pipeline

`.github/workflows/ci.yml` runs the gates in section 5 on every push and pull
request. CI is the authority; local `just` recipes mirror it. A red CI job must
be fixed or explicitly waived through the exception process, never bypassed.

## 7. Local workflow

`just` is the local entry point. It must stay behaviour-equivalent to CI.

```sh
just fmt        # apply formatting
just lint       # fmt --check + clippy -D warnings
just test       # cargo nextest run --workspace
just check      # cargo check --workspace --all-targets
just fmt-check  # non-mutating format check
just clippy     # clippy -D warnings
just test-nextest
just doc        # rustdoc with warnings denied
just security   # validate register and run RustSec + cargo-deny gates
just machete    # unused dependencies
just features   # optional feature matrix
just ci         # all blocking CI gates
just quality    # alias for the complete CI gate set
just coverage
just architecture
just integration
just mutation
just benchmark
just release-check
```

## 8. Supply-chain policy

`deny.toml` encodes the policy enforced by `cargo deny check`:

- Dependency graph: `[graph].all-features = true` includes optional providers,
  parsers, and transports in advisory, license, ban, and source checks.
- Advisories: deny vulnerable, yanked, and unmaintained dependencies, except
  entries explicitly listed in section 12 with an owner, reason, and expiry.
- Licenses: allowlist only; unlicensed crates are denied. MIT-0 is allowed
  because the all-feature optional JSON Schema dependency graph includes the
  OSI-approved `borrow-or-share` crate under that license.
- Sources: only crates.io and explicitly allowed git sources.
- Duplicate versions: warned, reviewed when they appear.

Do not add an advisory ignore without a matching entry in section 12.

## 9. Testing strategy

Match the test to the risk. Do not mirror implementation details.

- Unit tests: pure logic, parsers, validators, state transitions.
- Integration tests: host composition, lifecycle ordering, database providers,
  CLI parsing and output. Prefer real infrastructure when feasible; skip with a
  documented reason and never report a skipped test as passed.
- Property-based tests: encoders/decoders, normalizers, ordering, pagination,
  filter/sort construction, ID and config parsing.
- Fuzzing: untrusted parsers (config, manifests, request payloads, import
  formats). Keep fuzz targets in the workspace and run them in a scheduled job.
- Mutation testing: run periodically on security- and data-critical modules, not
  on every PR.
- Coverage: use coverage to find untested risk, not to chase a global number.
  No blanket percentage gate; require tests for every behaviour a change adds.

When a bug is fixed, add the regression test first.

## 10. Security review

At every trust boundary (HTTP handlers, config loading, database access,
authentication, authorization, tenancy, storage, import/export, notifications,
integrations):

- Map inputs to validation and outputs to encoding.
- Check authentication and authorization separately; never rely on frontend
  enforcement.
- Check tenant isolation and object-level authorization (IDOR).
- Check for injection: SQL, command, template, header, log injection.
- Check defaults are secure: no permissive CORS, no default credentials, no
  debug endpoints in production paths, identity verification enabled for TLS.
- Check secret handling and zeroization for key material where applicable.
- Record findings with severity and remediation; do not silently downgrade.

Installed review skills (invoke deliberately, one at a time):

- `sharp-edges` for footgun-prone APIs and insecure defaults.
- `zeroize-audit` for secret/key cleanup (review its scripts before first use).
- `spec-to-code-compliance` to check implementation against its stated contract.
- `property-based-testing`, `mutation-testing`, `coverage-analysis`,
  `cargo-fuzz` for test depth.

Review scripts from third-party skills before execution. Skills do not override
this document or the trade-off order.

## 11. Documentation and API stability

- Public items carry `///` docs. `cargo doc` with warnings denied is a gate.
- Document invariants, error modes, ordering constraints, and security
  assumptions, not restatements of the type signature.
- Breaking public API changes require an ADR and a migration note.
- Keep `docs/implementation-status.md` accurate; status is evidence-based.

## 12. Exceptions register

An exception is valid only with: advisory/rule ID, reason, owner, expiry, and
remediation. During local ecosystem verification, the coordinator's
`just security` target parses this register, rejects expired or malformed rows,
requires exact parity with `deny.toml`, and compares it with live
`cargo audit --json` findings. It fails on new or resolved advisories until the
register is deliberately updated. Only registered IDs are passed to
`cargo audit --ignore`; no broad category is suppressed. The current register
contains two timeboxed unmaintained-dependency notices. Any exception requires
a matching `deny.toml` entry. No license, source, or lint exceptions are
approved.

| Advisory | Reason | Owner | Expires | Remediation |
|---|---|---|---|---|
| RUSTSEC-2026-0374 | `basic-toml` is unmaintained, not a known vulnerability. `cargo tree -i basic-toml --all-features` traces it through `i18n-config` used by the `age` localization proc-macro stack; current registry metadata has no newer `i18n-config` or `i18n-embed-fl` release. | AXVORA maintainers | 2027-01-05 | Reassess the transitive i18n stack and replace or remove the dependency when a maintained upstream path is available; keep this build-time-only path isolated and re-run `just security`. |
| RUSTSEC-2026-0543 | `chrono` is unmaintained, not a known vulnerability. It is active in the all-features graph through optional A2A protocol/client/server crates and `pbjson-types`; default features do not enable those paths. | AXVORA maintainers | 2027-01-05 | Reassess the A2A/`serde_with` feature graph and remove this lockfile advisory when upstream or provider choices permit. Keep `chrono_0_4` disabled. |

## 13. Definition of Done

A change is done only when all are true:

1. The behaviour is implemented within the agreed scope.
2. Every gate in section 5 passes on the final commit.
3. New behaviour has tests, including a regression test for bug fixes.
4. Security implications at trust boundaries were reviewed.
5. Public docs and `docs/implementation-status.md` are updated.
6. No new dependency lacks a justification.
7. No unresolved exception was added without a register entry.

## 14. Review checklist

- Does the change preserve the trade-off priority in section 2?
- Are errors typed, propagated, and actionable? Any new panic path?
- Is untrusted input validated and bounded?
- Are authn, authz, and tenant isolation enforced server-side?
- Are secrets redacted, and is key material cleaned up?
- Are optional providers still optional and feature-gated correctly?
- Do tests assert observable behaviour, not internals?
- Is the public interface smaller or clearer than before?
- Could this be simpler without losing correctness?

## 15. Current baseline (2026-12-06)

Recorded honestly for the current snapshot; re-run these gates after subsequent
workspace changes.

- Format: `cargo fmt --all -- --check` passes.
- Compile and Clippy: workspace check and warning-denied Clippy passed. Tokio
  is optional behind the HTTP transport feature.
- Tests: default-feature quality run passes 205 tests. The all-feature run
  passes 258 tests; four tests are skipped because OpenBao and database service
  URLs/servers are unavailable.
- Documentation: workspace rustdoc and doctests pass.
- Supply chain: current live audit reports no known vulnerabilities and one
  unmaintained `chrono` package in an inactive optional feature. It is recorded
  with an expiry and a matching narrow `deny.toml` exception. Duplicate-version
  warnings remain.
- Dependency hygiene and architecture: `cargo machete`, `just features`, and
  `just architecture` pass for all 30 workspace packages. No production
  readiness is claimed.

Update this section whenever the baseline materially changes.
