<!-- Copy to .github/pull_request_template.md in each repository. Mirrors axvora/CONTRIBUTING.md. -->

## What changed

<!-- One concern per PR. Link the issue or ADR. -->

## Why

<!-- Problem, and why this approach. For contract/provider/security changes, state the rationale. -->

## Verification

<!-- Paste the exact commands you ran and their outcomes. Evidence, not assertions. -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo check --workspace --all-targets --all-features` (or the repo-local equivalent)
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo test --workspace --all-features`
- [ ] Docs updated (`docs/` and `implementation-status.md` where maturity changed)

## Not verified / out of scope

<!-- Be explicit: live providers, features not exercised, follow-ups. "None" is an acceptable answer only if true. -->

## Breaking-change note

<!-- Public contract, feature, or provider-guarantee change? Describe migration. Otherwise: none. -->
