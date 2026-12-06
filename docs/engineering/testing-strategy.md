# Testing strategy

Choose tests by observable behavior and failure risk. Every new behavior needs a test or a recorded reason why automation cannot yet observe it.

## Test levels

- Unit: parsers, newtypes, validators, ordering, error redaction, and pure transformations.
- Integration: CLI/filesystem behavior, host composition and lifecycle, provider behavior, and application boundaries.
- Real-service integration: use a real database/broker when protocol, TLS, transaction, locking, or server behavior is part of the claim. Mark unavailable infrastructure as blocked; do not substitute a compile check.
- Property tests: invariants across broad input spaces such as identifiers, config parsing, filters, and serialization.
- Fuzzing: parsers and other untrusted, stateful input surfaces; keep targets reproducible and seed corpora reviewed.
- Mutation and coverage: periodic diagnostic tools for critical paths, not global vanity thresholds or routine PR blockers.
- Benchmarks: Criterion or another repeatable harness with a named workload and baseline. No performance claim without measured results.

Tests should assert public behavior, include error paths, avoid production credentials, and be independent of execution order. Keep expensive real-service suites separate from fast local checks.

## Commands

`just test` runs the workspace suite with nextest. `just integration` runs ignored integration tests and therefore requires their documented services. `just coverage`, `just mutation`, and `just benchmark` are explicit deeper checks. The exact tiers and CI boundary are in [quality-gates.md](quality-gates.md).

Repository integration evidence includes the minimal HTTP round-trip without infrastructure and file-backed SQLite provider, transaction, and migration tests. These establish local integration behavior; they do not establish support for remote database or broker providers.
