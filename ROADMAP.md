# Roadmap

This is the public direction of AXVORA, not a commitment or a support claim.
Capabilities appear here before they are implemented. The source of truth for
what actually works is
[`docs/implementation-status.md`](docs/implementation-status.md); roadmap items
are marked done only when verified evidence exists.

## Now

- **Durable providers behind the contracts:** Redis/Valkey Streams broker with
  outbox tables, a worker process for `axvora-jobs`, S3-compatible storage, and
  SMTP/API mail transport.
- **Identity:** OIDC with JWKS rotation and a Keycloak adapter; integrate the
  existing API/query/auth contracts into `axvora-host`.
- **Database conformance:** real-server PostgreSQL, MySQL and MariaDB tests in
  CI, reversible down migrations, and schema inspection/diff.
- **Service extraction:** explicit local/remote adapter contracts and
  deployment cutover plans.
- **Project hygiene:** CONTRIBUTING, SECURITY, CHANGELOG, GOVERNANCE, roadmap,
  logo and social preview (in progress).

## Next

- **Observability and resilience:** tracing/metrics providers, OpenTelemetry
  export, rate limiting and circuit breakers.
- **Documentation experience:** documentation website and an interactive
  quickstart that runs without external infrastructure.
- **Evidence:** reproducible benchmarks against plain Axum and a published,
  fair comparison with other Rust frameworks.
- **Application envelope encryption** and a wired-in crypto provider.
- **Background import/export**, PDF export and notification delivery.

## Later

- Durable messaging providers beyond Redis Streams.
- OIDC/LDAP/AD enterprise identity integrations and SSO sessions.
- Workflow approval UX, RFC 5545 recurrence and calendar integration.
- External feature-flag providers and richer AI tooling (MCP, tools, memory,
  RAG) on top of the existing provider-neutral boundary.
- Deployment assets for Kubernetes/Helm, and a production reference application
  with synthetic enterprise data.
- Community showcase, governance expansion and a stable 1.0 API.

## How to influence the roadmap

Open an issue with the use case and constraints, or comment on an existing
one. Design-relevant decisions are recorded as ADRs under
[`docs/adr/`](docs/adr/). See [`CONTRIBUTING.md`](CONTRIBUTING.md).
