# Security Policy

AXVORA is a framework for building services, so security defects can affect
every application built on it. Reports are taken seriously and handled
privately until a fix is available.

## Supported versions

AXVORA is pre-1.0 and under active development. Only the current `main` branch
(and the latest published `0.1.x` pre-release, once one exists) receives
security fixes. There are no LTS branches, and the public API may change
between minor versions. No version is production-ready: the project does not
claim production readiness without real-infrastructure, security and
fault-recovery verification.

| Version | Supported |
| :--- | :--- |
| `main` (current) | Yes |
| Older snapshots, forks, example apps | No |

## Reporting a vulnerability

**Do not open a public issue, discussion or pull request for a suspected
vulnerability.**

Use GitHub's private vulnerability reporting: on
<https://github.com/axvora-rs/axvora>, open the **Security** tab and choose
**Report a vulnerability**. This creates a private advisory visible only to
you and the maintainers.

Please include:

- The affected crate(s), commit or version.
- A description of the impact and the trust boundary it crosses.
- A minimal reproduction or proof of concept, if possible.
- Any known mitigations or configuration that avoids the issue.
- Redacted logs or traces. Never send live credentials, tokens or personal
  data.

## What to expect

- Acknowledgement of the report within three business days.
- An initial triage and severity assessment within ten business days.
- A fix or a documented mitigation plan as soon as practical, coordinated
  with you on disclosure timing.
- Credit in the advisory unless you ask to stay anonymous.

These are best-effort targets for a small maintainer team, not a commercial
SLA.

## Scope

In scope: the framework crates (`crates/`), the CLI, the host lifecycle,
database/provider adapters, HTTP security guard, authentication and
authorization contracts, cryptographic policy, messaging, storage and the
documented examples.

Out of scope: third-party dependencies (report upstream, but tell us if
AXVORA needs a pin), misconfiguration of your own deployment, findings that
require a compromised host or credentials, and purely theoretical issues
without a demonstrable impact.

## Security model

Before reporting, it helps to read:

- [`docs/engineering/security-standards.md`](docs/engineering/security-standards.md)
- [`docs/security/cryptographic-architecture.md`](docs/security/cryptographic-architecture.md)
- [`docs/architecture/capabilities.md`](docs/architecture/capabilities.md)

Known limitations are tracked in
[`docs/implementation-status.md`](docs/implementation-status.md); a known,
documented gap is still worth reporting if it is worse than documented, but it
is not a surprise finding.

## Disclosure

Advisories are published through GitHub Security Advisories (GHSA) after a fix
or mitigation is available. Please give maintainers a reasonable window
before public disclosure. We will not take legal action against researchers
who act in good faith, test only against their own deployments, and avoid
privacy violations or service disruption.
