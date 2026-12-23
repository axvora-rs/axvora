# Executable evidence for V-EVID-01 (modularity). See tools/axvora-check (Rust).
# Run from this repository; the ecosystem root justfile has no architecture/features targets.

# Feature graph and facade composition only (no compilation): fast, self-tested.
architecture:
    cargo run --offline --quiet -p axvora-check -- modularity --self-test
    cargo run --offline --quiet -p axvora-check -- modularity --no-build

# Isolated build of every capability feature, combined builds, per-package tests.
features:
    cargo run --offline --quiet -p axvora-check -- modularity

# Both, refreshing docs/engineering/modularity-evidence.json.
modularity:
    cargo run --offline --quiet -p axvora-check -- modularity --self-test
    cargo run --offline --quiet -p axvora-check -- modularity --write-evidence

# V-FUT-05 learning docs: prove the checker rejects violations, then validate
# sections, local links, CLI grounding and the adoption measurement statement.
learning-docs:
    cargo run --offline --quiet -p axvora-check -- learning-docs --self-test
    cargo run --offline --quiet -p axvora-check -- learning-docs

# V-ARCH-04 public API baseline.
api-compat:
    cargo run --offline --quiet -p axvora-check -- api-compat check --self-test
    cargo run --offline --quiet -p axvora-check -- api-compat check

api-compat-snapshot:
    cargo run --offline --quiet -p axvora-check -- api-compat snapshot
