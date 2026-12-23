# Architecture

Framework structure, boundaries, and extension points. This section is
authoritative for how the `axvora` facade is composed; capability
implementations are documented in their own repositories.

## Documents

- [Capability catalog](capabilities.md) - the capabilities exposed by the
  facade and their optional features.
- [Typed service communication](service-communication.md) - service contracts,
  HTTP transport, and dependency rules.
- [APYRA capability comparison](apyra-parity.md) - parity assessment against
  APYRA.

## Related

- [Application configuration](../configuration.md)
- [Native binary deployment](../native-deployment.md)
- [Developer Workbench](../developer-workbench.md)
- [Architecture rules](../engineering/architecture-rules.md)
- [Framework threat model](../security/threat-model.md)

## Implementation sources

- `axvora/crates/axvora/` - facade and CLI composition.
- `axvora/docs/adr/` - decisions behind these boundaries.

## Verification

- `cargo test -p axvora`
- `cargo check --workspace --all-features`
