# Clean code

Clean code means the next maintainer can locate a rule, understand its contract, and change it without surprising callers. Do not optimize for arbitrary line counts or extract a function that only renames the next line.

## Review signals

- Duplicate business rules drift independently; centralize only when they share an invariant or must change together.
- A module that exposes most of its internals is a weak boundary. Hide decisions behind a small interface when doing so reduces caller knowledge.
- Flag arguments, primitive identifiers, hidden I/O, broad error conversion, deep nesting, and repeated conditionals are prompts to inspect the design, not automatic defects.
- Remove dead code and unused dependencies when they are in scope. Do not fold unrelated cleanup into a feature.
- Comments should explain invariants, security assumptions, or non-obvious reasons. Keep them aligned with current code.

## Refactoring rule

Refactor in behavior-preserving steps. Define the externally visible behavior first, make one cohesive change, then run its focused regression checks. Tests should exercise public behavior and failure cases rather than freeze private implementation details.

See [architecture-rules.md](architecture-rules.md), [testing-strategy.md](testing-strategy.md), and the [review checklist](review-checklist.md) for boundaries and verification.
