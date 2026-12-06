# ADR 0005: HTTP security guard in the host

- Status: Accepted
- Date: 2026-12-05

## Context

Authentication (`axvora-auth`), authorization (`axvora-authz`), and tenancy
(`axvora-tenancy`) are independent capability crates. Enforcing them on HTTP
requests requires all three plus the shared problem response types
(`axvora-api`). A separate glue crate would add a package without owning any
domain concept.

## Decision

1. The application host owns a `security` module behind the optional
   `security` Cargo feature. The module depends optionally on
   `axvora-api`, `axvora-auth`, `axvora-authz`, and `axvora-tenancy`.
2. The guard is deny-by-default: a request must present a verifiable bearer
   credential, resolve a valid tenant when a resolver is configured, and be
   allowed by the application's `RequestAuthorizer`.
3. Tenant resolution is explicit. When both the principal and the resolver
   name a tenant, they must match; a mismatch is rejected rather than
   silently trusted.
4. Authentication failures share one generic RFC 9457 challenge and never
   reveal whether a credential was unknown, disabled, or expired.
5. The guard is a transport-level check. Use cases must still authorize
   domain operations with `axvora-authz` before touching data.

## Consequences

- No new workspace crate; the composition root owns the HTTP glue.
- Applications without the feature compile no security code and pull no
  authentication dependencies.
- The facade exposes the module through the `security` feature, which enables
  `api`, `auth`, `authz`, `tenancy`, and `axvora-host/security`.
- Custom identity providers plug in through `TokenVerifier` and
  `TenantResolver` without changing the host.
