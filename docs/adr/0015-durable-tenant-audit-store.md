# ADR 0015: Durable tenant-scoped audit storage

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

`axvora-audit` computes tamper-evident per-tenant hash chains, but the current
tenant log is in memory. Restarting the process loses audit history. Tenant
isolation requires that a caller cannot append a record for another tenant or
read another tenant's events, and concurrent writers must not reuse a sequence
or fork a tenant's chain.

## Decision

Add an asynchronous `TenantAuditStore` contract and a memory implementation.
Add optional SQLx adapters for SQLite, PostgreSQL, and MySQL/MariaDB inside
`axvora-audit`; database pools remain caller-owned and installation is an
explicit operation. Each tenant has its own chain head and ordered event rows.
An append locks or serializes that tenant's head and writes the event and new
head in the same transaction. Reads are tenant-scoped, paginated to a fixed
maximum of 128 records, validate stored event ownership, and verify
sequence/hash linkage page-by-page on request. Event payload size is bounded
before persistence. MySQL tables explicitly use InnoDB, and installation rejects
existing audit tables that use another engine.

The framework does not initialize this schema automatically at application
startup. The adapter provides idempotent schema installation for an explicit
migration or setup step. Hash chains provide tamper evidence; they do not make
the database immutable. Deployments that need stronger evidence must export
chain heads or events to separately controlled append-only storage.

## Alternatives considered

1. **Keep the audit log in memory:** rejected for durable audit requirements;
   restart loses history.
2. **Implement only SQLite now:** rejected because the existing database
   adapter pattern already supports provider-specific optional SQLx features.
   SQLite receives file-backed integration evidence first; PostgreSQL and
   MySQL remain unverified until real-server conformance runs.
3. **Introduce a new general SQL abstraction:** rejected because `axvora-db`
   intentionally owns provider lifecycle and exposes native pools; existing
   capability crates implement focused SQL adapters over those pools.

## Consequences

- SQLx stays optional and provider features are additive; applications without
  audit persistence do not compile database drivers through `axvora-audit`.
- Transactional append preserves chain ordering per tenant. A database outage
  fails the operation; the adapter does not report an event as durable before
  commit.
- Tenant IDs remain validated by `TenantId`. Authorization to select a tenant
  remains the responsibility of the calling use case.
- Retention, export, external anchoring, and live PostgreSQL/MySQL conformance
  remain separate work.
