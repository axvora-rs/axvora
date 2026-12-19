# Architecture rules

## Dependency direction

- `axvora-core` owns infrastructure-independent service descriptors and lifecycle contracts.
- `axvora-host` owns application composition, dependency validation, HTTP route assembly, and lifecycle orchestration. It may depend on core contracts and deliberately selected optional adapters.
- `axvora` is the public facade. `apps/cli` owns developer commands and filesystem interaction.
- Feature/provider crates own their domain-specific contracts and adapters. Database, broker, telemetry, and other providers remain optional.
- Examples and services consume public contracts; framework crates do not depend on examples or application code.

Dependencies must point toward stable contracts. Avoid cycles, hidden cross-crate state, and feature flags that silently activate unrelated providers. The composition root selects implementations; core contracts do not discover infrastructure globally.

## Existing evidence

- [ADR 0001](../adr/0001-framework-foundation.md) records the first host/core/facade boundary and deferred plugin loading.
- [ADR 0002](../adr/0002-database-provider-foundation.md) records optional SQLx adapters and why generic SQL/ORM layers were deferred.
- [ADR 0003](../adr/0003-application-configuration.md) records application configuration ownership.
- Concrete code: `crates/axvora-core/src/`, `crates/axvora-host/src/`, `crates/axvora/src/`, `crates/axvora-db/src/`, and `apps/cli/src/main.rs`.

## Change rule

Before adding a crate or abstraction, identify the caller, invariant, dependency direction, and test seam it improves. Record significant boundary changes in `docs/adr/`. Run `just architecture` after changing workspace dependencies.
