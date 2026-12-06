# ADR 0011: Supported service extraction slice

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The framework needs an inspectable path from an embedded service to an
independent process. The framework now provides typed in-process calls and a
configured HTTP endpoint map. However, the extractor cannot infer which
descriptor dependency has a corresponding typed call contract or prove that
the target endpoint, credentials, and deployment cutover are configured for
the extracted process. The framework facade is not published to a package
registry.

## Decision

`axvora service extract <name> --output <path>` prints a plan by default.
`--confirm` copies supported HTTP service source and migrations to a new
directory outside the AXVORA workspace, then generates a standalone manifest,
configuration, launcher, and extraction notes. The original workspace and
service remain unchanged. Configured database URLs are replaced with
service/database-specific environment references.

The first slice accepts the current service scaffold contract only. It rejects
service-to-service dependencies, required host capabilities, custom Cargo
dependencies or targets, and source layouts for which the launcher contract
cannot be proven. It must not pretend local-only dependencies have remote
failure semantics. This remains true even when a remote endpoint happens to
exist in the source application's configuration: extraction does not currently
rewrite the service graph or prove that the typed contract and target endpoint
match. The generated manifest uses a local path to the public facade crate
until a published package is available.

Extraction does not copy known credential/private-key files, migrate database
contents, change service activation, or route traffic. Operators must review
data ownership and manually plan and verify migration, routing cutover, and
rollback before decommissioning the embedded instance.

## Consequences

- The extractor is plan-first, refuses to overwrite an existing output, and
  requires explicit confirmation before copying.
- Source code, activation, and persistent data remain untouched.
- Current scaffold services can be built and run independently while the
  checkout remains available.
- Services with dependencies or custom runtime needs remain blocked until the
  extractor can validate typed contracts, preserve remote failure semantics,
  and produce a reviewable endpoint and cutover plan.
- Database migration, routing cutover, published-package builds, and rollback
  remain manual and are not represented as completed framework capabilities.

## Verification

Focused CLI tests cover planning, source preservation, refusal cases, generated
manifest structure, and secret URL redaction. A generated catalog service was
checked as a separate Cargo project and its copied HTTP route was exercised on
loopback. See [implementation status](../implementation-status.md) for the
current workspace gates and boundaries.
