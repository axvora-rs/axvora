# Quality gates

The PR workflow is the blocking baseline. The `just` recipes are executable entry points; CI remains authoritative. Select the tier that matches the change, then run `just quality` for Rust changes before completion.

## Fast local and pre-commit

- `just fmt-check`: non-mutating rustfmt check.
- `just check`: workspace all-target compile check.
- `just lint`: formatting check plus Clippy with warnings denied.
- `just test`: workspace test suite with nextest.

## Pull request

`just quality` runs format, all-target check, Clippy, nextest, rustdoc warnings, dependency/advisory checks, unused dependency detection, architecture rules, and optional feature compilation. `just ci` is the CI mirror. CI installs its explicit tools; local contributors use installed tools and must not silently skip a missing gate.

## Deeper and scheduled/manual checks

- `just security`: RustSec audit and cargo-deny policy.
- `just coverage`: LLVM coverage with nextest.
- `just architecture`: check directed workspace crate boundaries.
- `just integration`: run ignored integration tests; required infrastructure must be available.
- `just mutation`: cargo-mutants campaign; run on selected critical crates, not every edit. The weekly/manual `.github/workflows/deep-quality.yml` covers `axvora-core` and `axvora-host`.
- `just benchmark`: Criterion workloads when present; no claim without results.
- `just release-check`: quality gates plus package and semver checks.

Fuzzing (`cargo fuzz`) and Miri (`cargo miri`) are targeted/manual until a repository target or unsafe code makes them applicable. Loom is for concurrency models where a concrete concurrent state machine exists. Do not install tools just to make a task appear complete.

## Failure states

Report each check as `PASS`, `FAIL`, `BLOCKED`, `UNVERIFIED`, or `NOT_APPLICABLE` with command and evidence. Register a narrowly scoped exception for a known baseline failure; do not convert it to a pass or disable the control. See [quality-system.md](quality-system.md) for the exception format.
