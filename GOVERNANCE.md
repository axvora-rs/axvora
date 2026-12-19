# Governance

AXVORA is a maintainer-led open source project. This document describes how
decisions are made while the project is small; it will be revised as the
community grows.

## Roles

| Role | Responsibilities |
| :--- | :--- |
| **Maintainer** | Reviews and merges changes, owns releases and security response, makes final calls in disputes. Currently: [@amariwan](https://github.com/amariwan). |
| **Contributor** | Anyone submitting issues, documentation, tests or code under the terms of [`CONTRIBUTING.md`](CONTRIBUTING.md). |
| **Reviewer** (optional, by invitation) | Trusted contributor who can approve changes in specific areas without merge rights. |

There is no CLA. Contributions are accepted under Apache-2.0.

## Decision making

1. **Lazy consensus.** Most changes proceed through issues and pull requests
   without a formal vote. Silence is not approval; the maintainer or a
   reviewer must explicitly approve.
2. **Design first for significant work.** Public API changes, new
   capabilities, dependency additions and architecture changes start as an
   issue and, when a decision is durable, become an ADR in [`docs/adr/`](docs/adr/).
3. **Evidence over preference.** Technical disagreements are settled with the
   project's priority order (correctness and security first, then
   maintainability, then measured performance), documentation, tests or
   benchmarks, not seniority.
4. **Final call.** If consensus fails, the maintainer decides and records the
   rationale in the issue or ADR.
5. **Security decisions** are never made in public while an advisory is open;
   see [`SECURITY.md`](SECURITY.md).

## Releases

The maintainer cuts releases from `master` after `just quality` passes, updates
[`CHANGELOG.md`](CHANGELOG.md), and tags with semantic versioning. Pre-1.0,
minor versions may contain breaking changes; they are called out in the
changelog.

## Changing this document

Propose changes in a pull request with a short rationale. Governance changes
take effect when merged.
