# SecretWeaver v0.2.0 "Environment Featured"

The second milestone release: three providers beyond local `.env` files
(GitHub Actions, Vercel, Shell), multi-provider stage orchestration, stage
inheritance for requirements and providers, a provider capability contract,
and a hard "a value is a real secret" write guard — verified by 364
automated tests and live-provider test runs against real GitHub and Vercel
projects.

> **Pre-1.0 milestone release.** Per ADR-0011, the server-side branch
> protection gate binds the first *production* release (1.0); v0.2.0 keeps
> the soft guardrails (local pre-push hook + `main-guard` CI tripwire).

## Headline fix — `pull` can no longer destroy a real local value

Live testing against a real Vercel project found that providers answer with
*stored forms* for values they will not return: `****` mask text, an empty
string (`sensitive` records), or the undecrypted encryption envelope
(`encrypted` records a token cannot decrypt). `pull` treated those as values
and wrote them over human-entered local secrets — silently replacing a real
secret with garbage. The frozen invariant now covers the read boundary
exactly as it covers the write boundary:

**mask text is never a value anywhere; an empty value is not a value where a
value is being protected.**

Withheld keys are reported by name (`⚠ N secret(s) not pulled — the provider
will not return their values: KEY (vercel)`), stale placeholder lines are
cleaned up, and a real local value is never deleted or overwritten.

## What's new

### Providers

- **Vercel provider** (#13) — project env variables through the REST API:
  `encrypted` writes that never delete-then-create and never downgrade a
  stricter type, production/preview/development targets, one managed record
  per key, and values readable only where Vercel returns them decrypted.
- **Shell provider** (#14) — the escape hatch: `push_command`/`pull_command`
  templates with injection-proof `{{key}}` substitution and the secret value
  delivered on the command's standard input, an exit-code contract, and
  process-group timeouts.
- **GitHub Actions provider** (#8) — repository and environment scopes via
  the encrypted-secrets API, verified end to end against a live repository.

### Orchestration and schema

- **Multi-provider stages** (#15) — `push` fans out to every provider in the
  stage chain; `pull` merges readable providers; `list`/`diff`/`validate`
  read a merged view where a placeholder never overrides a real value.
- **Stage inheritance** (#10, #72) — stages inherit requirements *and*
  providers through `inherits_from`.
- **Provider capability contract** (#71, ADR-0018) — every provider declares
  `capabilities()`; the conformance suite is capability-gated.
- **Schema strictness** (#24, ADR-0012) — unknown keys in
  `secretweaver.yaml` are a hard parse error with a precise path.

### Safety

- **Real-secret write guard** (#8) — `push` writes a value only if it is a
  real secret: never empty, never placeholder text, padded or not. A source
  whose every value is unwritable fails loudly instead of writing nothing.
- **RUSTSEC-2021-0137 recorded** (#74, ADR-0019) — `sodiumoxide` stays
  pinned at 0.2.0 with a tracked, expiring exception (2027-05-15).

### Developer experience

- `secretweaver completions <bash|zsh|fish|powershell|elvish>` generated
  from the live CLI definition, so completions never drift.
- `scripts/ci-local.sh` — the CI checks as a local script that prints a
  Markdown summary for pull requests.
- Offline builds for agent sandboxes (`scripts/crates-snapshot.py` +
  `scripts/agent-sandbox.py`): pinned toolchain, lockfile-verified crates,
  no network and no credentials.
- Documented agent-assisted review and promotion workflow (#66).

## Verification

- 364 automated tests (unit, CLI end to end, e2e, fixtures, property)
  green; fmt and clippy (`-D warnings`) clean.
- GitHub Actions live push: repeated runs against a throwaway repository —
  each secret reached exactly one scope (repository / environment).
- Vercel live checks 5a–5d: 30/30 green (type preservation, never-retarget,
  withheld-value pull semantics, write guards, the L2 empty-value policy).

## Security hardening (v0.2.0 audit)

An independent security and release-readiness audit of this release
(`docs/engineering/security-audit-2026-11-v0.2.0.md`) raised a NO-GO at
`9f0edbe` with eleven findings. All are fixed in this release:

- **No secret value reaches output or a child process (#102, #104, #105).**
  `validate` no longer echoes the value it rejected (a length only); every
  user-controlled string is sanitized before terminal and
  workflow-command output, so escapes and newlines cannot inject a workflow
  command; and the shell provider delivers the value on **stdin** — inline
  `{{value}}` substitution was removed because it put the secret in the
  child's argv.
- **Nothing already on disk is lost (#103, #107, #108).** `list` masks a
  `sensitive: true` `default:`; `env_file` writes are atomic and refuse to
  follow symlinks out of the trusted directory; rewrites merge in place,
  keeping your comments, blank lines and order; duplicate keys are an error
  that names both lines.
- **Provider boundaries are enforced (#106, #109).** `github_actions`
  validates and percent-encodes every runtime key before building a URL;
  `push` refuses source keys absent from the schema unless
  `--allow-undeclared`; provider errors carry no upstream body — only the
  status, a bounded request id and local guidance.
- **The release workflow is build-and-upload-only (#73, #7).** It cannot
  create, publish or undraft a release: the generated undraft step is
  replaced by fail-closed `isDraft` guards around the upload, a gate test
  enforces it against a real `cargo dist generate-ci` run in CI, every
  external action is pinned to a commit SHA (verified against the API), and
  a `main-guard` workflow plus a local pre-push hook add tripwires.

## Known exceptions

- RUSTSEC-2021-0137 (`sodiumoxide` 0.2.0): accepted per ADR-0019, tracked
  by #74, expires 2027-05-15.
- Server-side branch protection (ADR-0011): binds the first production
  release; see the note above.

See `CHANGELOG.md` for the full change list.
