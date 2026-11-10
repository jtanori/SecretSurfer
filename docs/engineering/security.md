# Security Model

What SecretWeaver protects, what it can't, and how releases stay safe.
User-facing framing: [why the schema is safe](../user/explanation/why-schema-is-safe.md).

## Threat Model

| Asset | Threat | Mitigation | Residual risk |
|---|---|---|---|
| Secret values in `.env` | committed to git | `.gitignore` templates, docs guidance, Phase 3 CI scan | user error |
| Secret values in output | leaked to terminal/CI logs | masking by default (`list`, `validate`, `info`); `--show-values` is explicit. Not yet true everywhere: `validate` echoes a value it rejects and `list` prints `default:` unmasked (see Known Limitations) | user piping output; the two gaps until fixed |
| Secret values in memory | process inspection | out of scope (any CLI reads values); zeroization not attempted | local attacker |
| Schema file | leaks binding metadata | safe to commit by design (no value slot in format) | name disclosure |
| Binary distribution | tampered artifact | checksums + (M4) signatures; HTTPS installers; `cargo install --path .` is the auditable path | supply chain |
| CI/CD pipeline | `::error` injection | output formats sanitize nothing — but `::` comes from our templates with schema-supplied names; schema is repo-controlled | repo-controlled |
| Provider credentials | stolen tokens | provider env vars (`GITHUB_TOKEN`), never stored in schema | env hygiene |
| GitHub Actions secret values | offline recovery from GitHub | values are write-only; provider encrypts with sealed box and never sees plaintext after upload | least-privilege PAT (*Repository permissions → Secrets: read and write*), environment protection rules |

## Why the schema is safe to commit

The format has **no field capable of holding a value** — grep
`src/schema/types.rs` for a content field; everything is name/metadata.
`example:` is for obviously-fake placeholders; `default:` holds per-stage
defaults and is intended for non-sensitive values (reviewers treat it like
code). See [the full analysis](../user/explanation/why-schema-is-safe.md).

## .env Handling

- Classic dotenv semantics: plaintext, readable by the user. SecretWeaver is
  a *validator and contract*, not an access boundary.
- Writers normalize quirks safely (quotes/escapes), never broaden
  permissions; temp files not used (writes are direct to target — parents
  created with default umask).
- `.secretweaver/` sidecar (Phase 3) holds rotation/audit **state, never
  values**, and is gitignored by convention.

## Rotation & Policy (Phase 3)

- `rotate_every_days` in the schema + `.secretweaver/rotation.json` state →
  `secretweaver rotation status` lists overdue/soon secrets; CI can gate on it.
- `.secretweaver/policies.yaml`: per-stage rules (min score, forbidden
  patterns, required lint presets) enforced by `validate --strict`.
- Heuristic scanner (`src/security/scanner.rs`): critical weak-pattern
  matches, example/placeholder markers, JWTs, test keys/localhost in
  production — advisory today, enforced under policy in Phase 3.

## Release Security

- Annotated tags on CI-green `main` only; `gh release create` with artifacts.
- cargo-dist artifacts include checksums; M4 adds attestations/cosign.
- Dependabot (cargo + actions, weekly); `cargo audit` in CI is a **blocking,
  required** check (not advisory): vulnerabilities fail the build;
  informational advisories warn and must be acknowledged with an owner, a
  rationale and an expiry in `security/audit-exceptions.toml` (ADR-0016).
- `main` protection: soft guardrails (local `.githooks/pre-push`, `main-guard`
  CI tripwire) until server-side branch protection is enabled as a hard gate
  before the first production release (ADR-0011).

## Vulnerability Reporting

See [SECURITY.md](../../SECURITY.md): private reporting with a fallback
contact, response targets (48h acknowledgement, 7-day triage, 14 days to a
fix or mitigation plan for Critical/High), rotation duties and the disclosure
timeline. No public issues for security reports.

## Incident Response

[security-response.md](security-response.md) is the operational side: the
runbooks for a leaked secret value and for a vulnerability report, the
credential inventory, the pre-publication gate, and the log of incidents and
exercises. The first exercise ran on 2026-11-10; replay it with
`scripts/security-drill.sh`.

## Known Limitations

- Scanner is heuristic: it flags patterns, it does not prove entropy or
  uniqueness. Treat scores as tripwires, not proof.
- `.env` values pass through process memory; on shared machines use file
  permissions (`chmod 600`) as usual.
- Phase 1 `.env` writes are not atomic via rename — a concurrent reader can
  see a partial file. Phase 3 adds a lockfile if this bites in practice.
- `validate` copies a value that fails a `format:` or `enum` check into its
  message, in every output format and whether or not the secret is
  `sensitive`; `list` prints a schema `default:` unmasked. Both contradict
  FR-SEC-2 and FR-CLI-12. Until fixed, the output of a failing `validate` run
  is sensitive (findings F10 and F11 in
  [security-response.md](security-response.md#findings)).
- Nothing in this repository stops a real value from being committed in a
  schema `default:` or `example:`, or in a fixture: the parser checks only
  the shape of `default:`, the scanner is not wired into the CLI or CI yet
  (#30, #35), and GitHub secret scanning is not available while the
  repository is private. The one automated detector is the third-party
  GitGuardian check on pull requests, and what it catches there is untested
  (findings F1 and F2).
