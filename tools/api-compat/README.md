# API compatibility gate

Moved to the Rust binary `axvora-check`:

```sh
cargo run -p axvora-check -- api-compat check --self-test
cargo run -p axvora-check -- api-compat check
cargo run -p axvora-check -- api-compat snapshot
```

Or `just api-compat` / `just api-compat-snapshot` from this repository.
