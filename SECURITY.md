# Security Policy

## Supported Versions

SecretWeaver is pre-1.0. Security fixes are provided for the latest
released version only.

| Version | Supported          |
|---------|--------------------|
| 0.1.x   | ✅ current          |
| < 0.1   | ❌ not supported     |

## Reporting a Vulnerability

**Please do not open a public issue for security reports, and never paste a
real secret value into an issue, pull request, or comment.**

| | Contact |
|---|---|
| Primary | GitHub private vulnerability reporting: **Report a vulnerability** on the repository's **Security** tab ([direct link](https://github.com/jtanori/SecretSurfer/security/advisories/new)). |
| Fallback | The public email address on the maintainer's GitHub profile, [@jtanori](https://github.com/jtanori). Use it if the button is missing, or if a report has had no acknowledgement after 48 hours. The first message only needs to say that you have a report; the details can follow in a private advisory. |

Include:

- the version (`secretweaver --version`) and platform,
- reproduction steps and a minimal schema/env file where applicable, with
  placeholder values,
- impact assessment (what an attacker gains).

Reports are handled by the maintainer, [@jtanori](https://github.com/jtanori).
There is no backup responder, so the times below are targets, not guarantees.

### Response Targets

| Step | Target, counted from receipt of the report |
|---|---|
| Acknowledgement | within **48 hours** |
| Triage verdict: accepted or declined, with a severity | within **7 days** |
| Critical and High: fix released, or a mitigation plan with a date | within **14 days** |
| Medium and Low: fix released | next release, at most **90 days** |
| Status update while a report is open | at least every **14 days** |

Severity levels are defined in
[security-response.md](docs/engineering/security-response.md#severity).

### Disclosure Timeline

We practise coordinated disclosure:

- The fix, a GitHub security advisory and a `Security` entry in
  [CHANGELOG.md](CHANGELOG.md) are published together. A CVE is requested
  through the advisory when a released version is affected.
- Reporters are credited in the advisory unless they prefer not to be.
- Please keep the report private until the fix is released, for up to
  **90 days** from the report. At 90 days we publish what is known, with any
  available mitigation, unless we have agreed an extension with you.
- An issue that is already public or being exploited has no embargo: an
  advisory with mitigation steps goes out as soon as the issue is confirmed.

## If a Secret Value Was Exposed

A real secret value that reaches this repository (a commit, a pull request,
an issue or comment, a CI log) is handled as an incident, whoever made the
mistake:

1. **Revoke or rotate it at its provider first.** Removing the line in a new
   commit, force-pushing, or closing the pull request does not un-leak it:
   the original commit stays fetchable through the pull request.
2. Tell the maintainer privately, through the channels above: what kind of
   credential it is and where it appears. Never repeat the value.
3. The maintainer follows the
   [leaked-secret runbook](docs/engineering/security-response.md#runbook-a-leaked-secret-value).

| Step | Maintainer's target, counted from reading the report |
|---|---|
| Credential owner told to revoke | within **1 hour** |
| Repository contained: pull request closed, branch deleted, CI logs and caches removed | within **4 hours** |
| History purge requested from GitHub Support, when one is needed | within **1 business day** |

### Rotation Duties

| Credential | Who rotates it | When |
|---|---|---|
| Your own credential, exposed here by mistake | You, at the provider. Nobody else can | Immediately, before anything else |
| Any GitHub token (`ghp_`, `github_pat_`, `gho_`, `ghu_`, `ghr_`) | Its owner. Failing that, anyone who has the token can revoke it through GitHub's credential revocation API, and the maintainer will | On sight |
| Project credentials (CI, release, package publishing) | The maintainer | On exposure or suspicion; at expiry, which is 90 days at most for a long-lived token; when someone with access leaves |

The workflows in this repository use only the per-job `GITHUB_TOKEN` today.
The inventory of project credentials is in
[security-response.md](docs/engineering/security-response.md#credential-inventory).

### Known Gaps

The first response exercise (2026-11-10) found two places where the tool does
not yet meet the posture stated below: `validate` prints the rejected value
in format and enum errors, and `list` prints schema `default:` values
unmasked. Until they are fixed, treat the output of a failing `validate` run
(terminal, CI log, pull-request annotation) as sensitive, and keep real
values out of `default:`. Details and tracking:
[security-response.md](docs/engineering/security-response.md#findings).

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
