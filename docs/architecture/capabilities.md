# Capability catalog

The capability surface is optional and composable. Each capability is its own
crate, re-exported by the `axvora` facade behind a matching Cargo feature. This
catalog records what actually exists in the repository; it does not promise
providers or integrations that are not implemented.

| Capability | Crate | Facade feature | Implemented now | Not implemented yet |
|---|---|---|---|---|
| HTTP API primitives | `axvora-api` | `api` | RFC 9457 problem details, field validation, bounded pagination, entity tags and `If-Match`/`If-None-Match` preconditions with RFC 9110 comparison rules, idempotency-key middleware with a pluggable store and bounded buffers | Scalar UI, batch endpoints, WebSocket/SSE; OpenAPI document generation exists for declared route contracts via `axvora-host` (`openapi` feature) and `axvora api openapi` (no automatic public endpoint/UI) |
| Query filtering | `axvora-query` | `query` | Allow-listed fields, typed coercion, bound placeholders (`?`/`$n`), sort whitelist, limit/offset validation, injection tests, tenant-predicate compilation that rejects caller-supplied tenant filters | Repository-wide mandatory tenant enforcement, cursor pagination, full-text search, provider-specific indexes |
| Authentication | `axvora-auth` | `auth` | `Principal`, bearer-token parsing, SHA-256 hashed API keys with constant-time comparison, optional asymmetric JWT/OIDC verification (`jwt` feature) with issuer/audience/time checks and rate-limited JWKS refresh via an injected source, OIDC metadata parsing, optional `oidc-http` discovery/JWKS fetch with an exact configured issuer check, issuer-origin trust by default, explicit exact-origin opt-in for other endpoints, HTTPS enforcement, redirect rejection, and bounded response bodies; Keycloak realm/claim helpers, OAuth2 authorization-code exchange with PKCE and an injected token transport, optional LDAP account lookup and user rebind (`ldap` feature) | Host OIDC callback/session wiring, live browser-based IdP interoperability, LDAP TLS/LDAPS, service-to-service identity |
| Authorization | `axvora-authz` | `authz` | Transport-independent deny-by-default RBAC/ABAC via `Authorizer` and `PolicyChain`, `Permission` (`resource:action`), fail-closed tenant matching and `ensure_same_tenant` boundary guard | Resource-level and organization-level policy stores, permission inheritance providers |
| Multi-tenancy | `axvora-tenancy` | `tenancy` | Validated `TenantId`, tenant store, header resolver, `TenantContext`, `ensure_tenant`; tenant-scoped job operations, storage view, and memory/SQL audit stores | Schema-per-tenant and database-per-tenant routing, tenant-aware caches, enforcement across every persistence and background-work boundary |
| HTTP security guard | `axvora-host` (`security` module) | `security` | Bearer authentication via `TokenVerifier`, explicit tenant resolution with principal/tenant mismatch rejection, deny-by-default `RequestAuthorizer`, RFC 9457 responses, `RequestContext` extractor; session cookies and double-submit CSRF are available behind their optional features | Direct JWT/JWKS verifier registration, host OIDC callback wiring, request rate limiting |
| Service communication | `axvora-communication` | `service-communication`, optional `service-http` | Typed request/response contracts, replaceable transport, capability-gated host injection; HTTP endpoints use profile-aware `${ENV}` bearer secrets, HTTPS outside loopback, deadlines, request/response byte caps, per-service concurrency limits, and no automatic retries | Local in-process adapter, typed server-side route generation, dynamic discovery and health, service token issuance/rotation, mTLS, gRPC, contract version negotiation |
| Resilience | `axvora-resilience` | `resilience` | Circuit breaker with half-open probing, bounded per-key token-bucket rate limiter, bounded-concurrency limiter, and explicit timeout helper | Distributed circuit state, adaptive load shedding, provider-specific retry orchestration |
| Observability | `axvora-observability` | `observability`, optional `observability-otlp`, `observability-logging` | Bounded metrics registry with Prometheus exposition and readiness/liveness aggregation; optional OTLP/HTTP export and structured logging | Live collector verification and additional exporter backends |
| Messaging | `axvora-messaging` | `messaging` | Outbox/inbox contracts, tenant-validated outbox enqueue, tenant-scoped inbox deduplication, transaction-scoped SQL writes, retry/DLQ storage, retryable handler failures, Redis Streams consumer groups with pending reclaim, dead-lettering and replay | Migration of unscoped inbox history, live Redis and remote SQL provider conformance |
| Jobs | `axvora-jobs` | `jobs` | Queue contracts, leases, bounded retry backoff, cron schedules, in-memory and SQL queues, explicit tenant-scoped enqueue/claim/read/mutate operations | Worker process, priorities, deduplication |
| Storage | `axvora-storage` | `storage` | Streaming `ByteStream` contracts, path-traversal-safe local filesystem provider, and tenant-bound `TenantObjectStore` view | S3/MinIO, Azure Blob, multipart uploads, presigned URLs, quotas, lifecycle policies |
| Documents | `axvora-documents` | `documents` | Typed-block documents, `{{name}}` placeholders, Markdown/HTML/plain rendering with escaping, JSON value flattening | Version history, retention, categories, document search |
| Import / export | `axvora-transfer` | `transfer`, `transfer-xlsx` | Streaming CSV, JSON-lines and XML import/export, XLSX export/import behind the `xlsx` feature, bounded rows/columns/bytes, formula-injection neutralisation | PDF, background reports, dry runs, conflict handling, progress |
| Audit | `axvora-audit` | `audit`, `audit-sqlite`, `audit-postgres`, `audit-mysql` | SHA-256 hash-chained events; `TenantAuditStore` has in-memory and optional SQLx adapters with per-tenant transactional append, scoped reads, verification, and bounded event size | Live PostgreSQL/MySQL conformance, immutable external anchoring, retention policy, export |
| Notifications | `axvora-notifications` | `notifications` | Templates, catalogs, recipient preferences, router, in-memory transport | SMTP/API email, webhooks, push, in-app read state |
| Integrations | `axvora-integration` | `integration` | Retry policy with bounded backoff, retryable-status rules, HMAC request signing with constant-time verification | HTTP client adapter, circuit breaker, rate limiting, checkpoints, ETL |
| Workflow | `axvora-workflow` | `workflow` | Validated state machines, event-driven transitions, history | Approval steps, task assignment, compensation handlers, versioned definitions, external engine adapters |
| Calendar | `axvora-calendar` | `calendar` | UTC events with timezone rendering, daily/weekly recurrence, overlap detection, availability computation | RFC 5545 RRULE, reminders, business calendars |
| Feature flags | `axvora-flags` | `flags` | Deterministic bucketing, targeting rules, typed evaluation reasons | External flag providers, tenant-specific evaluation stores |
| i18n | `axvora-i18n` | `i18n` | Locale negotiation (q-values), CLDR plural categories, catalogs with fallback, `{arg}` interpolation, date/number formatting | Currency formatting, localized email/report pipelines |

## Composition rules

- Capabilities never depend on each other's internals; the facade composes
  them as peers.
- A capability crate compiles and tests on its own
  (`cargo test -p axvora-<capability>`).
- Removing a capability means disabling its facade feature; no other
  capability changes.
- Flags select behaviour, never access. Authentication and authorization
  decide whether a caller may act.
- In-memory implementations are for tests and single-process hosts. They must
  not be presented as durable providers.
