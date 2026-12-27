# ADR 0002: Add optional database contracts and SQLx provider proofs

- **Status:** Accepted for the first database vertical slice
- **Date:** 2026-12-05

## Decision

Add one independently usable `axvora-db` crate. Keep its core free of concrete database drivers, expose a composition-root `ProviderRegistry`, represent database families and provider-declared capabilities explicitly, and ship SQLx-backed SQLite, PostgreSQL, and MySQL/MariaDB providers behind additive Cargo features. The facade re-exports lightweight database contracts by default while concrete drivers stay opt-in. Each provider exposes its SQLx pool as a deliberate escape hatch; AXVORA does not add a generic SQL or ORM layer in this slice. An additional `migrations` feature reuses SQLx's migration runner for service-owned SQL files and never runs on ordinary host startup.

`DatabaseConfig` redacts its URL in `Debug`, connection errors avoid driver text that can echo credentials, and provider capability declarations are checked against the connected engine. Named configurations can be validated against a process connection budget.

## Alternatives considered

1. **Make SQLx or an ORM mandatory:** rejected. It would add database driver dependencies to applications that do not use databases and couple all consumers to one ecosystem.
2. **Adopt RBDC as the core driver abstraction now:** deferred. Its reusable driver/value API is promising, but no AXVORA conformance POC, error mapping, cancellation, and transaction-affinity review has been completed.
3. **Implement driver, SQL AST, pool, migrations, and ORM contracts from scratch:** rejected. SQLx, SeaQuery, SeaSchema, and migration libraries already provide mature pieces; reproducing all layers would create premature and duplicated abstractions.

## Evidence and trade-offs

- SQLAlchemy's Engine combines a dialect and pool and supplies connections lazily; its transaction/session contracts are useful architectural references, not Rust dependencies.
- SQLx provides pooling, streaming, native transactions/savepoints, PostgreSQL/MySQL/MariaDB/SQLite drivers, and a migration module with checksums and locking enabled by default. The workspace now uses SQLx 0.9.1 and declares Rust 1.94. Migration application and repeatability are tested against SQLite. A generated-app CLI acceptance now verifies PostgreSQL 17 migration apply, row read, rollback, and reapply; full remote-provider conformance remains incomplete.
- SQLx is dual MIT/Apache-2.0. At the time this ADR was written, SQLite integration tests used an in-memory database. They now use temporary database files and cover transaction, migration, and reopen persistence behavior; this still does not verify remote providers or production readiness.
- RBDC 4.9.11 is Apache-2.0 and exposes a runtime driver abstraction; it remains a candidate pending the same proof and API review as other provider options.
- A provider-native pool avoids nested pooling and preserves driver-specific APIs. It also means the generic crate currently supplies metadata/lifecycle contracts, not cross-database SQL execution.

## Consequences and next decisions

- Database support remains opt-in; applications without database features do not compile SQLx.
- PostgreSQL, MySQL, and MariaDB remain experimental. PostgreSQL has a limited generated-app CLI acceptance against PostgreSQL 17 covering startup, catalog inspection, migration apply/rollback, bounded row read, and instance removal with data preservation. The broader provider concurrency, transaction, TLS, and conformance matrices remain incomplete; MySQL/MariaDB live-server behavior is not verified. Generic SQL execution inside the provider crate, typed error categories, ORM adapters, and operational observability remain unimplemented. Host lifecycle opens only referenced databases and injects service-scoped handles.
- Next, compare SQLx and RBDC with identical provider conformance tests, decide whether SeaQuery belongs in a separate SQL layer, then extend migration status/plan and test migration locks against real providers.
- Do not call any provider production-ready until real server integration, security, compatibility, and performance checks have passed.
