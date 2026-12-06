# Engineering principles

These principles apply across the AXVORA workspace. Resolve conflicts in this order: correctness and security; reliability and data integrity; simplicity and readability; maintainability and testability; practical extensibility; measured performance. The source of truth for gates and exceptions is [quality-system.md](quality-system.md).

## Design

- Keep `axvora-core` infrastructure-independent. Put composition, dependency validation, routes, and lifecycle orchestration in `axvora-host`; keep `axvora` as the public facade and `apps/cli` as the command-line application.
- Prefer explicit contracts, validated domain types, ownership, and composition. Use traits, generics, macros, and dynamic dispatch only where a current use case needs them.
- Keep providers optional. A framework consumer must be able to use service contracts without adopting a database, broker, telemetry backend, or deployment platform.
- Make invalid states hard to construct and failures visible. Validate at input boundaries; propagate typed errors; avoid request-path panics, silent fallbacks, and hidden side effects.
- Preserve observable behavior unless the change explicitly documents a behavior change and migration path.

## Implementation

- Apply SOLID, DRY, KISS, YAGNI, separation of concerns, information hiding, least privilege, and dependency inversion pragmatically. They are design prompts, not quotas for abstractions or module count.
- Avoid cloning and allocation when borrowing is sufficient. Measure before optimizing. Bound queues, concurrency, request sizes, and other resources at external boundaries.
- Keep unsafe code forbidden. Reopening that rule requires an ADR, a narrowly scoped justification, documented invariants, and focused verification.
- Do not add a dependency for convenience alone. Review maintenance, license, advisories, feature/size impact, and alternatives first.

## Evidence

Treat source, tests, CI output, and documented ADRs as evidence. Separate implemented, compile-verified, integration-verified, and production-observed behavior in [implementation-status.md](../implementation-status.md). Absence of a finding is not proof of security or compliance.

## Repository decisions

- [ADR 0001](../adr/0001-framework-foundation.md) defines the core, host, and facade boundary.
- [ADR 0002](../adr/0002-database-provider-foundation.md) keeps database contracts/provider implementations optional and records the SQLx boundary.
- [ADR 0003](../adr/0003-application-configuration.md) defines the initial application configuration model.
