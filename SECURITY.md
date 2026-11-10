# Security Policy

## Supported Versions

SecretWeaver is pre-1.0. Security fixes are provided for the latest
released version only.

| Version | Supported          |
|---------|--------------------|
| 0.1.x   | ✅ current          |
| < 0.1   | ❌ not supported     |

## Reporting a Vulnerability

**Please do not open a public issue for security reports.**

Report vulnerabilities privately via GitHub's private vulnerability
reporting ("Report a vulnerability" on the repository's **Security**
tab), or by opening a draft security advisory. Include:

- the version (`secretweaver --version`) and platform,
- reproduction steps and a minimal schema/env file where applicable,
- impact assessment (what an attacker gains).

We aim to acknowledge reports within **48 hours** and to ship a fix or a
mitigation plan within **14 days** for Critical/High issues. Please give
us a reasonable window before public disclosure.

## Scope

In scope: the `secretweaver` binary and its handling of secret values
(masking, file permissions, logs, error messages), default configuration,
and the documented installers.

Out of scope: vulnerabilities in third-party dependencies (report those
upstream; we do track them with Dependabot and `cargo audit`), and risks
when the operator commits real secret values into git — see
[why-schema-is-safe](docs/user/explanation/why-schema-is-safe.md) and the
`.gitignore` hygiene guidance.

## Our Security Posture

- The schema file is safe to commit by design: it contains metadata, never
  values (values flow through providers).
- Values are masked in `list`/`validate` output unless `--show-values` is
  explicitly passed.
- CI runs `cargo audit` (non-blocking until first green run); Dependabot
  watches `Cargo` and GitHub Actions dependencies weekly.
- Secrets are never logged; error messages include paths, not values.
