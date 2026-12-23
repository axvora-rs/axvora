# AXVORA facade threat model

**Component:** `axvora` (composition facade and CLI)
**Parent model:** [../../../THREAT_MODEL.md](../../../THREAT_MODEL.md)

## Assets

- The composed public API surface exposed to applications.
- CLI filesystem effects on the operator's project.
- Re-exported capability contracts (database, workflow, host).

## Trust boundaries

- Applications depend on the facade instead of individual crates; the facade is
  a boundary of *composition*, not of enforcement.
- The CLI runs with the operator's filesystem authority.
- Every security decision is delegated to the capability crate behind the
  facade.

## Threats and controls

| STRIDE | Threat | Implemented control | Evidence |
|---|---|---|---|
| Elevation | Facade reimplements or diverges from capability enforcement | Facade stays a thin composition layer; full features re-export every capability module | `axvora/AGENTS.md`, `full_feature_reexports_every_capability_module` |
| Tampering | Builder wires an inconsistent application | Builder composes an application without services; workflow builder re-exported | `builder_composes_an_application_without_services`, `workflow_builder_is_reexported` |
| Tampering | Unintended CLI filesystem effects | CLI operations are bounded, deterministic and explicit about filesystem effects | `axvora/AGENTS.md` |
| Information disclosure | Secrets leaked through re-exported diagnostics | Errors actionable and secrets redacted; database alias exposes redacting contracts | `axvora/AGENTS.md`, `database_alias_exposes_contracts` |

## Residual risks / gaps

- The facade provides no security enforcement of its own; it inherits every
  residual risk of `foundation`, `identity`, `runtime`, `data`, `crypto`,
  `messaging`, `storage`, `enterprise` and `ai`.
- CLI misuse is a local-operator risk, not a remote attack surface.
- Feature combinations are validated by the workspace gates, but a given
  application's composition is not audited here.

**Reviewed:** 2026-12-22
