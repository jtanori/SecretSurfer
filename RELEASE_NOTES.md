# SecretWeaver v0.2.0 "Environment Featured"

The second milestone release: three providers beyond local `.env` files
(GitHub Actions, Vercel, Shell), multi-provider stage orchestration, stage
inheritance for requirements and providers, a provider capability contract,
and a hard "a value is a real secret" write guard. Earlier testing included
automated checks and live-provider runs against real GitHub and Vercel
projects; release-candidate verification is tracked separately below.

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

- The #122 pre-merge checks reported 374 automated tests passing, with fmt
  and clippy (`-D warnings`) clean. This is prior-candidate evidence, not a
  substitute for checks on the final release commit.
- Earlier GitHub Actions live push runs used a throwaway repository; earlier
  Vercel checks 5a–5d reported 30/30 green. These are not the required
  release-candidate live re-runs.
- **Audit gate: NO-GO remains in force.** Fixes have landed, but SW-08
  release-integrity controls and release-candidate evidence in
  [the audit fix plan](plans/audit-fixes-2026-11.md#7-release-sequence-updates-plansrelease-73md-3)
  are not yet complete. The workflow now sets `SOURCE_DATE_EPOCH` before
  building and prepares a `SHA256SUMS` covering the upload set, including
  all build-input files. A release-build wrapper is intended to enforce
  `--locked`, reject incoming Rust flag overrides, and record cargo-dist's
  permitted target-specific `RUSTFLAGS`. The changed workflow, the wrapper
  with real cargo-dist, and every platform release build still require
  verification before tagging; local wrapper fixtures are not platform
  release evidence.
  Platform planning, blocking fuzz corpus replay, live-provider re-runs,
  signed release artifacts, and the independent same-image rebuild remain
  to be verified. Record results against the exact release candidate and tag
  on #73; do not infer GO from earlier runs.

### Verify the release assets

Before publication, obtain all draft assets and the signed tag on a clean
machine. Authenticate the maintainer's signing identity independently;
verify that the tag and manifest were signed by that same identity. With
`SHA256SUMS`, `SHA256SUMS.sig`, and the listed assets in the current
folder, use the commands for the selected signing method:

```bash
git tag -v v0.2.0
sha256sum -c SHA256SUMS
# On macOS, if sha256sum is unavailable, use instead:
# shasum -a 256 -c SHA256SUMS
# For a GPG signature:
gpg --verify SHA256SUMS.sig SHA256SUMS
# Or, for an SSH signature made with namespace secretweaver-release:
ssh-keygen -Y verify -f "$ALLOWED_SIGNERS" -I "$SIGNER_ID" \
  -n secretweaver-release -s SHA256SUMS.sig < SHA256SUMS
```

For SSH, `ALLOWED_SIGNERS` is a trusted allowed-signers file and
`SIGNER_ID` is the authenticated principal. Compare the release asset list
with the manifest (including every `BUILD-INPUTS-*.txt`), inspect the build
inputs against the workflow records, and verify the same-`ImageVersion`
independent rebuild hash-by-hash. A valid checksum alone does not
authenticate the manifest. Record the commands, signing identity and results
on #73 before publication.

## Security hardening (2026-11 audit)

The security and release-readiness audit
(`docs/engineering/security-audit-2026-11-v0.2.0.md`) raised a NO-GO at
`9f0edbe` with eleven findings. The fixes include:

- **Fix default-path secret disclosure (SW-01 and SW-02, #102 and #103).**
  `validate` no longer echoes rejected secret values in human, JSON or
  GitHub Actions output; it reports a length instead. `list` masks a
  `sensitive: true` schema `default:` unless `--show-values` is explicitly
  requested.
- **Harden output and child-process boundaries (#104, #105).** User-controlled
  strings are sanitized in terminal and workflow-command output to prevent
  escapes or newlines from injecting workflow commands. The shell provider
  delivers the value on **stdin**; inline `{{value}}` substitution was
  removed because it put the secret in the child's argv.
- **Protect local files (#107, #108).** `env_file` writes are atomic and
  refuse symlinks in the path; rewrites merge in place, keeping comments,
  blank lines and order. Duplicate keys are an error naming both lines. On
  non-Unix platforms the symlink checks have a TOCTOU limitation; see the
  [provider reference](docs/user/reference/providers.md#env_file-details).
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
- RUSTSEC-2024-0449 (`unsafe-libyaml` via `serde_yaml`): acknowledged,
  replacement tracked by #121, expires 2027-02-08. See the exception
  registry for the current status.
- Server-side branch protection (ADR-0011): binds the first production
  release; see the note above.

See `CHANGELOG.md` for the full change list.
