# ADR 0003: Host-owned application configuration

- Status: Accepted
- Date: 2026-12-05

## Context

AXVORA had database configuration at the host builder and service activation only in code. The framework needs one application model consumed by composition and CLI validation without introducing a second registry or a mandatory configuration runtime.

## Decision

The `axvora-host` composition root owns the typed TOML loader. It resolves database and remote-service endpoint environment references during parsing, validates database settings through the existing `axvora-db` contracts, and applies application name, service activation, database declarations, and optional HTTP service endpoints to `AxvoraBuilder`. The CLI calls the same parser for `axvora config check`. `axvora-core` remains independent of configuration formats and concrete infrastructure.

## Consequences

- There is one TOML parser/model shared by host composition and CLI validation.
- Database initialization remains demand-driven by active service declarations; HTTP service clients are created only when endpoints are configured and the optional feature is enabled.
- Environment substitution happens once at parse time; errors identify the setting without printing resolved secrets.
- Named profiles deep-merge typed service, database, remote service, and optional crypto settings over the base document. Endpoint tokens are redacted from debug formatting and CLI output. The application environment selects the default profile; callers may explicitly select another declared profile. Unknown fields in every profile are rejected. General CLI setting overrides, live reload, arbitrary provider schemas, and richer project-wide initialization remain future work. The CLI's `service scaffold` command adds one generated service entry while preserving this application document.
