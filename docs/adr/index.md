# Architecture Decision Records

Numbered decisions for the AXVORA framework and its contracts. The filenames
and this index are authoritative for numbering. Cross-repository decisions are
also tracked in the coordinator's `ARCHITECTURE_DECISIONS.md`.

## Records

| ADR | Decision | Area |
|---|---|---|
| [0001](0001-framework-foundation.md) | Start with a small host and explicit service contracts | Host |
| [0002](0002-database-provider-foundation.md) | Add optional database contracts and SQLx provider proofs | Data |
| [0003](0003-application-configuration.md) | Host-owned application configuration | Host |
| [0004](0004-capability-crates.md) | Capability crates behind optional facade features | Composition |
| [0005](0005-http-security-guard.md) | HTTP security guard in the host | Security |
| [0006](0006-transaction-lifecycle-contract.md) | Provider-neutral transaction lifecycle | Data |
| [0007](0007-dependency-security-msrv.md) | Dependency security upgrades and MSRV | Supply chain |
| [0008](0008-jiff-date-time.md) | Jiff date/time contracts and cron schedules | Platform |
| [0009](0009-safe-service-removal.md) | Safe service activation and removal | Composition |
| [0010](0010-ai-capability-boundary.md) | Optional AI capability boundary | AI |
| [0011](0011-supported-service-extraction.md) | Supported service extraction slice | Composition |
| [0012](0012-typed-service-communication.md) | Typed service communication and HTTP transport | Services |
| [0013](0013-openbao-transit-provider.md) | OpenBao Transit key provider | Crypto |
| [0014](0014-durable-key-reference-store.md) | Durable key-reference store | Crypto |
| [0015](0015-durable-tenant-audit-store.md) | Durable tenant-scoped audit storage | Enterprise |

## Conventions

- Numbering is sequential and permanent: `NNNN-kebab-title.md`.
- Accepted records are immutable in substance. Corrections of fact are allowed;
  a changed decision requires a new superseding record.
- Use [template.md](template.md) for new records.

## Known inconsistencies

- `0010-ai-capability-boundary.md` has the heading "ADR 0005".
- `0013-openbao-transit-provider.md` has the heading "ADR 0012".

The filenames and this index are authoritative. The headings are not corrected
in this migration to avoid rewriting accepted records; correct them only with an
explicit decision.
