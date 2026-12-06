# ADR 0012: OpenBao Transit key provider

- Status: Accepted for the initial provider slice
- Date: 2026-12-06

## Context

AXVORA has provider-neutral key-management contracts but no concrete KMS
adapter. Stored-data encryption needs short-lived plaintext data keys and
provider-wrapped ciphertext, with key administration kept separate from
request-serving credentials. The workspace must not require a KMS dependency
for applications that do not opt in.

## Decision

- Add an optional `openbao-transit` feature to `axvora-crypto`, backed by the
  maintained typed `openbao-sdk` with default features disabled and Rustls TLS
  selected. Expose it through the facade's `crypto-openbao-transit` feature.
- Require operator-provisioned Transit AES-256-GCM keys with derivation
  enabled, and export/plaintext backup disabled. Bind tenant, resource, and
  attributes as the Transit derivation context.
- Accept separate authenticated SDK clients for data and admin adapters, and
  bound concurrent requests per adapter instance.
- Use Transit rewrap for key-version changes. For changes between Transit key
  names, decrypt and re-encrypt only inside the adapter; this makes the DEK
  transiently process-resident during cross-key migration.
- Return `UnsupportedOperation` for revocation rather than mapping it to
  deletion or a minimum-decryption-version change. Key deletion remains behind
  the AXVORA retention lease and OpenBao's deletion setting.
- Test protocol behavior against an isolated real OpenBao instance. The
  loopback HTTP test feature is explicit and must not be enabled in application
  binaries.

## Consequences

OpenBao is an optional dependency and the first tested KMS provider, not a
framework default. Operators provision keys and ACL policies outside the data
plane. Complete least-privilege ACL conformance, provider audit/recovery, TLS
deployment and hybrid negotiation verification, host registry integration,
and application envelope encryption remain future work. Policies that require
hybrid or post-quantum-preferred KMS transport fail closed. Cross-key rewrap has a different in-process exposure
profile from native same-key Transit rewrap and must be included in migration
authorization and threat analysis.
