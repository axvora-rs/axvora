# Security

Security documentation for the `axvora` framework facade.

## Documents

- [Threat model](threat-model.md) - assets, trust boundaries, and threats for
  the facade and host.

## Related

- [Security standards](../engineering/security-standards.md)
- [HTTP security guard ADR](../adr/0005-http-security-guard.md)

## Capability security documentation

Capability implementations own their own security documentation. Links point
at `master` and are **unreleased**; use the `v0.0.1` tag when citing published
behavior.

- [Crypto security](https://github.com/axvora-rs/crypto/tree/master/docs/security)
- [Identity documentation](https://github.com/axvora-rs/identity/tree/master/docs)
- [Data documentation](https://github.com/axvora-rs/data/tree/master/docs)
- [Runtime documentation](https://github.com/axvora-rs/runtime/tree/master/docs)
- [AI security](https://github.com/axvora-rs/ai/tree/master/docs/ai/security.md)

## Verification

- `cargo test --workspace --all-features`
