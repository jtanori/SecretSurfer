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
upstream; we do track them with Dependabot and `cargo audit` — see
[Dependency Advisories](#dependency-advisories-cargo-audit)), and risks
when the operator commits real secret values into git — see
[why-schema-is-safe](docs/user/explanation/why-schema-is-safe.md) and the
`.gitignore` hygiene guidance.

## Our Security Posture

- The schema file is safe to commit by design: it contains metadata, never
  values (values flow through providers).
- Values are masked in `list`/`validate` output unless `--show-values` is
  explicitly passed.
- CI runs `cargo audit` as a **blocking** check on every push/PR and weekly on
  a schedule; Dependabot watches `Cargo` and GitHub Actions dependencies
  weekly. Dependency-advisory exceptions are governed below.
- Secrets are never logged; error messages include paths, not values.

## Dependency Advisories (`cargo audit`)

**Gate.** The `audit` CI job is blocking and is one of the two required status
checks (`build-and-test`, `audit`). A reported vulnerability fails the build.
Informational advisories (`unmaintained`, `unsound`, `notice`) are reported as
warnings in every run and do not fail it — but each one must be acknowledged
in the registry below, with an owner and an expiry.

**Exceptions.** An advisory is suppressed only when it cannot fail this build
*and* not fixing it is a decision, not a delay. Two files implement this:

| File | Role |
|---|---|
| [`security/audit-exceptions.toml`](security/audit-exceptions.toml) | The policy record: advisory ID, crate, kind, action, **owner**, **rationale**, added/expires dates, tracking link. |
| [`.cargo/audit.toml`](.cargo/audit.toml) | The machine-readable half: the `[advisories].ignore` list `cargo audit` consumes. |

`action` is either:

- `ignore` — `cargo audit` must not report it. Requires an `ignore` entry in
  `.cargo/audit.toml` and a tracking link for the removal work.
- `acknowledge` — keep reporting it; the acceptance decision is on record.

The two files must agree. `scripts/check_audit_exceptions.py` (run by the
`audit` job, also runnable locally) fails CI when:

- a record is malformed (bad ID, missing owner/rationale, unknown action);
- a record is **expired** — exceptions are renewed, never permanent (max 180
  days, with a warning 30 days before they lapse);
- a record is dated in the future, or its window exceeds 180 days measured
  from today as well as from `added` (a backdated `added` cannot buy time);
- the registry and `.cargo/audit.toml` drift apart in either direction;
- a required `.cargo/audit.toml` field is missing (`[output].quiet`,
  `[database].stale` have no default in cargo-audit, so a table that omits
  them fails the run with a TOML parse error).

**Current state.** No advisory is suppressed. `cargo audit` reports zero
vulnerabilities against the committed `Cargo.lock`; the one informational
advisory (`RUSTSEC-2024-0449`, `unsafe-libyaml` unmaintained, reached through
the deprecated `serde_yaml`) is **acknowledged, not silenced** — it stays
visible in CI output, with a migration as the removal path. See ADR-0016 in
[docs/engineering/decisions.md](docs/engineering/decisions.md).

**Tightening.** Setting `deny = ["warnings"]` in `.cargo/audit.toml` would make
informational advisories fail the build too. That flip requires every
`acknowledge` record to become an `ignore` record (with a tracking link) or the
dependency to be replaced — a deliberate, separate change.
