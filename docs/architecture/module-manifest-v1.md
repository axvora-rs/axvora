# AXVORA module metadata v1

`axvora module validate --file axvora-module.toml` validates a local TOML
metadata file with a 64 KiB input limit. Validation is offline and does not
resolve Cargo dependencies, build packages, load artifacts, or run module code.
It does not install a module.

## Trust boundary

Version 1 describes official modules whose implementation is embedded in an
AXVORA CLI. The `official` publisher value is a declaration, not publisher
authentication; the validator does not verify signatures or provenance. The
manifest is metadata; it cannot name shell commands, source
patches, network operations, or arbitrary artifact paths. The `trust` section
must declare `publisher = "official"` and `artifact = "embedded"`. Remote and
community distribution, signatures, publisher governance, and revocation are
outside this contract.

## Structure

The root requires `schema_version = 1`, `[module]`, `[compatibility]`,
`[composition]`, `[lifecycle]`, `[[resources]]`, `[[inputs]]`, and `[trust]`.
Unknown fields are rejected at every level.

`[module]` contains a lowercase dot-separated stable ID, stable
`MAJOR.MINOR.PATCH` version, name, kind, description, and license.
`[compatibility]` declares an inclusive AXVORA minimum, exclusive maximum, and
minimum Rust version. All versions use the stable three-number form.

`[composition]` declares applicable Cargo workspace/package, application,
service, provider, or provider-instance scopes; required and provided
capabilities; conflicts; and before/after ordering references. Lists are
bounded, duplicate-free, and cannot order or conflict a module with itself.
Conflicts and ordering references must use qualified module IDs. A module also
cannot place the same module both before and after itself. The validator does
not resolve a multi-module graph or prove that a referenced module/version is
available; cross-manifest cycle detection and composition-plan compatibility
remain engine/catalog responsibilities.

Each `[[resources]]` entry describes one semantic resource ID, its scope,
sharing (`exclusive` or `shared`), removal policy (`remove_when_unshared` or
`preserve`), and drift policy (`refuse` or `adopt_explicitly`). Runtime
provenance and ownership are recorded by the composition engine; manifest text
does not establish ownership. Each `[[inputs]]` entry has a typed ID, required
flag, and one of `string`, `boolean`, `integer`, or `secret_reference`.

`[lifecycle]` is restricted to the embedded operation boundary, ownership-aware
removal, and declared compile/runtime verification modes. `[trust]` only
accepts the official embedded class. This version does not define executable
activation steps or a remote artifact format.

## Versioning

The schema version is independent from a module's stable SemVer version. A CLI
must reject unsupported schema versions and unknown fields. Incompatible
changes require a new schema version. Module compatibility bounds declare the
range of AXVORA versions whose contract the module was qualified against.

The Rust validator in `apps/cli/src/module_manifest.rs` is the canonical v1
semantic validator. Other AXVORA consumers must reuse that contract and
verified metadata through the Composition Engine; they must not implement
separate activation or ownership algorithms.
