# Contributing to AXVORA

AXVORA is a composable application framework for Rust. Contributions are
welcome as focused changes that keep the framework correct, secure and easy to
compose.

## Before you start

1. Read [`AGENTS.md`](AGENTS.md) for the engineering rules of this repository.
2. Skim [`docs/index.md`](docs/index.md) and
   [`docs/implementation-status.md`](docs/implementation-status.md). The status
   file records what is actually implemented; a capability name in a design
   document is not evidence that it exists.
3. Search existing issues and pull requests before opening a new one.
4. For anything larger than a bug fix, open an issue first so scope and design
   can be agreed before implementation.

## Development setup

The toolchain is pinned by [`rust-toolchain.toml`](rust-toolchain.toml); `rustup`
installs it automatically. The task runner is [just](https://github.com/casey/just),
and the test runner is [cargo-nextest](https://nexte.st/).

```sh
just            # list all tasks
just check      # cargo check --workspace --all-targets
just lint       # format check + clippy with -D warnings
just test       # cargo nextest run --workspace
just quality    # full blocking gate set, mirrors CI
```

Docker is only needed for integration work that requires external services
(`just dev` starts PostgreSQL and Redis). The minimal example runs without any
infrastructure. It lives in the
[integration repository](https://github.com/axvora-rs/integration), not in this
workspace, so run it from that checkout:

```sh
git clone https://github.com/axvora-rs/integration
cd integration
cargo run -p example-minimal
```

## What a good change includes

- **Behavior and tests.** New behavior needs tests that prove the public
  guarantee, not the implementation detail. Bugs get a regression test.
- **Documentation.** Update the relevant page under `docs/`, plus
  `docs/implementation-status.md` when a capability's actual support changes.
- **An ADR for architecture decisions.** Significant contracts, boundaries or
  breaking changes belong in `docs/adr/`.
- **Feature isolation.** Optional capabilities must stay optional. Verify with
  the relevant `just features` combinations when touching Cargo features.
- **No weakened gates.** Do not silence lints, add blanket `allow`s, or lower
  quality settings to make a change pass.

## Commit and pull request style

- Use a short, imperative subject, optionally conventional prefixes:
  `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`.
- Keep pull requests small and about one concern.
- In the pull request description, state what changed, why, how it was
  verified, and what remains unverified or intentionally out of scope.
- Link the issue or ADR the change implements.
- Do not include generated build output, credentials or real customer data.

## Review process

Changes are reviewed for architecture, security, test quality, performance and
specification compliance. A pull request is ready to merge when `just quality`
passes and the review has no open blocking finding. Findings must cite concrete
evidence; see [`docs/engineering/review-checklist.md`](docs/engineering/review-checklist.md).

## Reporting bugs

Include the commit or version, a minimal reproduction, expected versus actual
behavior, and redacted logs. Never paste secrets, tokens or personal data.

Security issues do not belong in a public issue. Follow [`SECURITY.md`](SECURITY.md).

## License

AXVORA is licensed under Apache-2.0. By submitting a contribution you agree
that it is your own work and that it is licensed under the same terms. Do not
copy code from projects with incompatible licenses; APYRA (MIT) is a read-only
reference and no source has been copied from it.
