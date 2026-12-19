# Review checklist

Use the checks relevant to the change. Significant changes receive independent perspectives for architecture, clean code, Rust idioms, security, tests, performance, and specification compliance. Each finding needs severity, file/line, evidence, requirement, remediation, and regression-test guidance. Drop speculative findings.

## Correctness and architecture

- Does the behavior match the request and current ADRs? Are errors, lifecycle order, transactions, cancellation, and partial failure explicit?
- Does each crate own one cohesive responsibility? Are dependencies directed and providers optional?
- Are invalid states rejected at boundaries? Are panics limited to programmer invariants?

## Security and reliability

- Is input validated and bounded? Are authentication, authorization, and tenant isolation enforced server-side?
- Are SQL/commands parameterized, secrets redacted, TLS identity verified, and defaults restrictive?
- Can unbounded work, retries, queues, file sizes, pools, or tasks exhaust resources?
- Are errors and logs actionable without exposing secrets or user data?

## Code and tests

- Is there duplicated business logic, hidden I/O, an unclear name, an over-wide public API, or speculative abstraction?
- Do tests prove externally visible success and failure behavior without overfitting implementation details?
- Are examples, feature combinations, docs, and implementation status updated?

## Supply chain, performance, compatibility

- Are new dependencies justified, maintained, licensed, advisory-checked, and feature-scoped?
- Is a performance claim backed by a repeatable baseline and result?
- Are public Rust/CLI/config/manifest contracts additive or accompanied by a migration note and ADR?

Finish with [definition-of-done.md](definition-of-done.md) and [quality-gates.md](quality-gates.md).
