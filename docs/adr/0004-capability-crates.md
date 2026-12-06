# ADR 0004: Capability crates behind optional facade features

- Status: Accepted
- Date: 2026-12-05

## Context

The enterprise capability catalog spans API infrastructure, identity,
authorization, tenancy, messaging, jobs, storage, documents, transfer, audit,
notifications, integrations, workflow, calendar, feature flags, and i18n. A
minimal HTTP service must not compile or initialize any of them, and a
capability must be removable without touching framework internals.

## Decision

1. Each capability is a separate workspace crate with its own manifest,
   documentation, and unit tests.
2. The `axvora` facade re-exports each capability only behind a matching
   optional Cargo feature; `full` enables all of them.
3. Capability crates are peers. They do not depend on each other's internals;
   shared wire types live in the smallest crate that owns them.
4. Contracts come first: traits plus in-memory or filesystem implementations
   that are safe for tests and single-process hosts. Durable providers are
   added behind the same contracts without changing application code.
5. In-memory implementations must never be described as durable providers.

## Consequences

- `cargo check -p axvora` with no features stays minimal.
- Every capability is independently testable with `cargo test -p axvora-<capability>`.
- Removing a capability is a feature toggle, not a refactor.
- Cross-capability integration (for example HTTP authentication middleware)
  is composed in the host or facade, not by linking the capability crates to
  each other.
- Durable-provider work remains explicitly tracked in
  [implementation status](../implementation-status.md) and the
  [capability catalog](../architecture/capabilities.md).
