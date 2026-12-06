# ADR 0006: Provider-neutral transaction lifecycle

- **Status:** Accepted for the initial transaction slice
- **Date:** 2026-12-05

## Context

The provider registry and service-scoped `DatabaseHandle` select engines at runtime, but SQLx transactions were available only after downcasting the engine and borrowing its native pool. Repositories need explicit begin, commit, and rollback semantics without an AXVORA-owned ORM or a second pool.

## Decision

Add an object-safe `DatabaseTransaction` lifecycle returned by `DatabaseEngine::begin_transaction`. The provider-owned transaction retains its physical connection until consumed by commit or rollback. The API exposes that transaction-bound native connection as `Any` for typed driver access. Commit errors are reported as `CommitOutcomeUnknown`, since callers cannot safely infer that non-idempotent work may be retried.

Keep SQL execution, row/value conversion, ORM sessions, savepoints, and isolation-level selection out of the initial slice. Provider-native APIs remain the query escape hatch until conformance evidence supports a stable portable contract.

## Follow-up implementation (2026-12-06)

The transaction contract has since added requested isolation levels and provider-backed savepoint create, release, and rollback operations. `DatabaseHandle` wraps transactions with an opaque pool identity; the wrapper forwards all savepoint operations while preserving consuming commit and rollback. SQLite file-backed tests cover the handle path, commit, rollback, savepoint rollback, and unsupported read-uncommitted isolation. PostgreSQL and MySQL/MariaDB implementations compile, but live-server behavior remains unverified. Portable SQL execution, typed row decoding, and ORM sessions remain out of scope.

## Alternatives

- Make SQLx or an ORM transaction type public: rejected because that would couple consumers to one provider implementation.
- Hide the native connection behind a custom generic SQL/value model: deferred until the runtime-value, type-fidelity, cancellation, and error-mapping contracts are proven.
- Keep transactions reachable only by downcasting engines: rejected because begin/commit/rollback are common lifecycle semantics across relational providers.

## Evidence and consequences

- SQLite integration coverage exercises both commit and rollback through the provider-neutral lifecycle, then checks persisted state through its pool.
- The PostgreSQL and MySQL/MariaDB implementations use their existing SQLx pools and compile behind the same optional features; no server behavior is claimed.
- Applications still use provider-specific connection types for statements. This is a lifecycle abstraction, not a portable query API or production-readiness claim.
