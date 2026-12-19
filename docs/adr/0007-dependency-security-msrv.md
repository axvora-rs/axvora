# ADR 0007: Dependency security upgrades and MSRV

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The December 2026 RustSec audit found exploitable parser/archive advisories in
the optional spreadsheet transfer stack, an RSA timing advisory in the MySQL
driver graph, and vulnerable XML parser versions. The fixed spreadsheet and
driver releases require a newer compiler than the workspace's previous Rust
1.85 floor. The audit also identified a separate SQLite binding advisory and
maintenance warnings for `chrono` and `chrono-tz`. Those dependencies were
subsequently removed; see [ADR 0008](0008-jiff-date-time.md).

## Decision

Raise the declared workspace MSRV to Rust 1.94 and use the patched compatible
dependency lines: `calamine` 0.39, `quick-xml` 0.42, `rust_xlsxwriter` 0.105,
and SQLx 0.9.1. Adapt the transfer parser and SQLx migration-status calls to the
updated APIs. Keep every provider and spreadsheet capability behind its
existing optional feature. The refreshed feature matrix resolves patched
`libsqlite3-sys` 0.40.0, so no vulnerability exception remains.

Use the maintained Jiff date/time API and cronexpr schedule parser as recorded
in ADR 0008. No advisory exception is retained.

## Consequences

- Rust 1.85 through 1.93 are no longer supported by the workspace.
- Parser/archive/RSA/SQLite vulnerability findings and Chrono maintenance
  findings no longer appear in the resolved dependency graph.
- SQLx migration application and status calls use SQLx 0.9's migration API.
- SQLite provider behavior remains experimental until real-file/provider
  integration tests are run.
- Public date/time fields now use Jiff types; consumers migrating from Chrono
  must update their API integrations and serialization expectations.

## Verification

The original dependency upgrades and SQLite patch were verified in the prior
slice. The Jiff migration and current audit results are recorded in [ADR
0008](0008-jiff-date-time.md) and [implementation status](../implementation-status.md).
