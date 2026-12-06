# ADR 0009: Safe service activation and removal

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The host already supports service activation from `axvora.toml`, but the CLI
could only scaffold and inspect service manifests. Service removal must not
silently delete durable data, violate startup dependencies, or leave workspace
and application configuration out of sync.

## Decision

Provide reversible `axvora service enable|disable` commands that validate the
resulting active graph before updating configuration. Disabling a required
dependency of an enabled service is rejected.

`axvora service remove <name>` prints a plan by default. `--confirm` moves the
service directory to `.axvora-removed-services/<name>`, removes the matching
explicit Cargo workspace member and application service entry, and validates
the remaining active graph first. Preserve named database configuration. If an
update fails after the move, attempt to restore the workspace manifest and
service directory. Refuse symlinked service, archive, and configuration paths.
Atomic file replacement preserves existing permission bits. Removal archives
files; permanent deletion and service extraction are separate operations.

## Consequences

- The CLI does not physically delete service code, migrations, or colocated
  data during removal.
- Service removal requires an explicit `--confirm` flag; the default is a
  read-only plan.
- A required enabled dependent blocks both disabling and removal.
- Archived service code is outside the `services/*` workspace glob and can be
  restored manually by moving it back and restoring the configuration entries.
- Multi-file updates are best-effort transactional with rollback. A rollback
  failure is reported explicitly for manual recovery.

## Verification

CLI tests verify read-only planning, explicit confirmation, dependency refusal,
comment and database-setting preservation, and archival of service files and
data. Full workspace gate results are recorded in [implementation
status](../implementation-status.md).
