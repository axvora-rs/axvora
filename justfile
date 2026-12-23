# Executable evidence for V-EVID-01 (modularity). See tools/modularity/modularity.py.
# Run from this repository; the ecosystem root justfile has no architecture/features targets.

# Feature graph and facade composition only (no compilation): fast, self-tested.
architecture:
    python3 tools/modularity/modularity.py --self-test
    python3 tools/modularity/modularity.py check --no-build

# Isolated build of every capability feature, combined builds, per-package tests.
features:
    python3 tools/modularity/modularity.py check

# Both, refreshing docs/engineering/modularity-evidence.json.
modularity:
    python3 tools/modularity/modularity.py --self-test
    python3 tools/modularity/modularity.py check --write-evidence

# V-FUT-05 learning docs: prove the checker rejects violations, then validate
# sections, local links, CLI grounding and the adoption measurement statement.
learning-docs:
    python3 tools/docs/check_learning_docs.py --self-test
    python3 tools/docs/check_learning_docs.py
