# APYRA capability comparison

This inventory records useful APYRA capabilities to preserve as optional AXVORA modules. It does not imply source code was copied.

| APYRA area | AXVORA direction | Current status |
|---|---|---|
| Core, domain, application | Keep business contracts transport and infrastructure independent | Partial: `axvora-core` is independent of Axum and providers. |
| FastAPI integration | Use Axum routers and allow embedding | Partial: HTTP service routers compose and can be embedded. |
| Database and repositories | Add service-owned provider crates and migrations | Deferred. |
| Auth, OAuth/OIDC, RBAC | Optional maintained integrations with explicit security boundaries | Deferred; no security claims. |
| Storage and cache | Optional provider contracts | Deferred. |
| Typed events and Redis Streams | Durable CloudEvents-compatible contracts, outbox/inbox and recovery | Deferred. |
| Background tasks and workflows | Independently runnable workers and durable workflow providers | Deferred. |
| Observability and security | Optional telemetry, redaction, audit and policies | Deferred. |
| CLI and examples | Real project and service generation with compile checks | Partial: read-only workspace inspection commands exist. |

APYRA's `LICENSE` file identifies its workspace as MIT licensed. AXVORA's pre-existing Cargo metadata selected Apache-2.0, and the canonical Apache-2.0 text is included. MIT-licensed source can be incorporated into an Apache-2.0 work with its applicable notices retained, but this implementation copied no APYRA source. Review attribution and notice requirements before any future reuse.
