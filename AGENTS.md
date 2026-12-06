# AXVORA framework repository instructions

- Keep `axvora` a thin composition facade; do not duplicate capability implementations.
- Preserve independent capability crates, explicit optional features, and a minimal default dependency graph.
- Keep CLI operations bounded, deterministic, and explicit about filesystem effects.
- Keep unsafe code forbidden, errors actionable, and secrets redacted.
- Validate default and composed features and all workspace tests before changing releases.
