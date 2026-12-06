# Dependency policy

Prefer the standard library, existing workspace crates, and maintained ecosystem libraries. Every new dependency needs a concrete use and a short review of maintenance, license, advisory history, source, feature selection, size, MSRV, and alternatives.

## Workspace controls

- Centralize shared versions in `[workspace.dependencies]` and use `workspace = true` where consistent.
- Keep optional providers behind additive features. Default features must not pull in a network driver or infrastructure service without a deliberate ADR.
- Keep `Cargo.lock` for the application workspace. Avoid git dependencies; a necessary one must be pinned and reviewed.
- `deny.toml` is authoritative for allowed licenses, sources, duplicate versions, yanked crates, and advisories.
- Run `cargo deny check`, `cargo audit`, and `cargo machete`. Review warnings; do not treat warnings as proof of safety or add blanket ignores.

## Review evidence

Record crate name/version, purpose, maintenance check date, license, advisory result, enabled features, and the decision in the change or dependency ADR. For security advisories, track a narrowly scoped exception with a named owner, near-term expiry, and remediation. Recheck before release.

See [RustSec](https://rustsec.org/) and [Cargo documentation](https://doc.rust-lang.org/cargo/). External agent skills are separately inventoried in [skill-inventory.md](skill-inventory.md); they are not Rust runtime dependencies.

## Reviewed AI provider dependencies

- `genai = 0.7.6` is pinned and optional behind the AI provider features; its crate license is `MIT OR Apache-2.0`. Rustls HTTPS enables `webpki-root-certs`, which distributes public CA certificate data under `CDLA-Permissive-2.0`. That data license permits use and redistribution when the agreement text accompanies shared data. The matching text is included in [`licenses/CDLA-Permissive-2.0.txt`](../../licenses/CDLA-Permissive-2.0.txt), and `deny.toml` allows this specific SPDX identifier. Provider calls do not log or return raw request/response payloads. Review date: 2026-12-06. See the [CDLA FAQ](https://cdla.dev/faq-resources/faq/) and [SPDX license text](https://spdx.org/licenses/CDLA-Permissive-2.0.html).
