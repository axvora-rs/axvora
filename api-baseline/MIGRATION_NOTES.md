# Migration notes

Every breaking change reported by `tools/axvora-check (api-compat) check` must be
covered here before the change can land. The checker treats a breaking item as
covered when its exact identifier appears in backticks anywhere in this file.

Identifiers are formatted as:

```
<target>(<features>):<kind> <item>
```

Examples: `axvora(default):reexport ExampleType`,
`axvora-cli(all):option axvora dev --example-option`,
`axvora(full):module example-capability`.

## Template

```markdown
## <crate> <from-version> -> <to-version>

Reason: <why the change is necessary>
Migration: <what a consumer must do>
Rollback: <how to revert safely>

- `axvora(default):reexport OldName` removed; use `NewName` instead.
- `axvora-cli(all):option axvora dev --example-option` changed; the new value is ...
```

Run the checker to get the exact identifiers for the current diff.

## Recorded breaking changes

None. The checked-in baselines were captured from the current `0.0.1` tree, so
the first comparison is expected to be empty.
