# Security standards

These standards cover AXVORA's documented trust boundaries. They do not claim ASVS, OWASP, or production compliance.

## Required review

For HTTP, configuration, authentication, authorization, tenancy, persistence, uploads, notifications, integrations, or deployment changes:

1. Trace untrusted data from entry to validation, authorization, use, and output encoding.
2. Check authentication separately from authorization; enforce object and tenant access server-side with deny-by-default behavior.
3. Use parameterized database operations. Bound payloads, query work, concurrency, retries, and external resource use.
4. Keep secrets out of logs, errors, `Debug`, CLI output, fixtures, and committed configuration. Resolve secret references at the boundary and redact before formatting.
5. Verify TLS identity checks, safe defaults, transaction behavior, replay protection, and service-to-service identity when those paths exist.
6. Review dependency advisories, licenses, and source changes. Do not suppress a finding without a registered owner, reason, expiry, and remediation.

## Current surfaces

- Configuration and environment resolution: `crates/axvora-host/src/configuration.rs`.
- Database URL redaction and provider TLS: `crates/axvora-db/src/` and `docs/database/configuration.md`.
- HTTP composition and route metadata: `crates/axvora-host/src/`.
- Dependency policy: `deny.toml` and `docs/engineering/dependency-policy.md`.

For absent capabilities, record them as not implemented or unverified. Use [OWASP ASVS](https://owasp.org/www-project-application-security-verification-standard/) and the [OWASP API Security Top 10](https://owasp.org/www-project-api-security/) as review references, not as badges.
