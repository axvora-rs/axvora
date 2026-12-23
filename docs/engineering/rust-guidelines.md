# Rust guidelines

Use the workspace toolchain in `rust-toolchain.toml` and the declared MSRV in `Cargo.toml`. Current upstream guidance informs decisions, but examples and APIs must still compile on AXVORA's MSRV.

## Ownership and types

- Prefer borrowing (`&str`, `&Path`, slices) at read-only boundaries. Clone only to establish ownership, cross a task boundary, or share state.
- Use newtypes for identifiers and validated settings where they protect a real invariant. Parse untrusted strings into valid domain values once at the boundary.
- Prefer exhaustive enums and explicit `Option`/`Result` over sentinel values, boolean modes, and implicit defaults.
- Use static dispatch by default; add `dyn Trait` only for an open extension boundary that needs runtime selection.

## Errors and panics

- Library crates expose errors that preserve useful causes and do not leak secrets. Application boundaries may add operation context.
- Propagate recoverable errors. Do not ignore `Result`, unwrap user/config/network/database input, or convert an error into a success-shaped fallback.
- A panic is for a violated internal invariant, not malformed input or ordinary service failure. CI denies `unwrap` and `expect` outside tests.

## Async and resources

- Track spawned tasks and define cancellation/shutdown behavior. Bound channels and concurrency when work or input can grow.
- Do not block a Tokio executor thread with synchronous I/O or CPU-heavy work. Keep resource creation and shutdown ownership explicit.
- Avoid locks across `.await` unless the lock and critical section are deliberately designed for it.

## Unsafe and public APIs

- `unsafe_code = "forbid"` is enforced at workspace level. Do not weaken it locally.
- Keep public surfaces small. Document invariants, failure modes, ordering, security assumptions, and stability; do not restate signatures.
- Respect additive feature design, MSRV, and semantic versioning. A public breaking change needs an ADR and a migration note.

## References

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- [The Rust Book](https://doc.rust-lang.org/book/)
- [The Rust Reference](https://doc.rust-lang.org/reference/)
- [The Rustonomicon](https://doc.rust-lang.org/nomicon/)
- [Cargo Book](https://doc.rust-lang.org/cargo/)
- [Clippy lint list](https://rust-lang.github.io/rust-clippy/master/index.html)
- [Microsoft Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines/)
- [Tokio](https://docs.rs/tokio/latest/tokio/), [Tower](https://docs.rs/tower/latest/tower/), and [Axum](https://docs.rs/axum/latest/axum/)
