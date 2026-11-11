# Contributing to SecretWeaver

Thanks for helping make SecretWeaver better. This document is the short
path to a landed change; deeper material lives in `docs/engineering/`.

## Development Setup

See [docs/engineering/development.md](docs/engineering/development.md) —
in short: Rust 1.89+ (`rustup`), then `git clone`, `cargo build`,
`cargo test`.

## Ground Rules

1. **The schema file must always be safe to commit.** Never introduce a
   change that causes secret values to leak into logs, error messages,
   diffs of committed files, or the schema itself.
2. **Exit codes are a contract**: `0` = pass, `1` = fail. CI depends on it.
3. **Providers must pass the conformance suite** (`cargo test` runs it for
   `.env`; new providers must too).
4. Keep `secretweaver.yaml` out of this repository — it is user data.

## Code Style and Formatting

Formatting is `rustfmt` with the repository's committed configuration,
[`rustfmt.toml`](rustfmt.toml) — rustfmt's default style on **edition 2021**,
matching `edition` in `Cargo.toml`. It is deliberately minimal (ADR-0015):

- **Run `cargo fmt` before every push.** CI enforces `cargo fmt --all -- --check`
  in the `fmt` job; formatting diff = red build.
- **Do not hand-format around rustfmt.** If rustfmt output looks wrong, change
  the code (split the expression, extract a function) — the layout is not
  yours to optimize.
- **`#[rustfmt::skip]` is a last resort**, for generated or table-like code
  only, and needs a comment saying why.
- **Never add a nightly-only option** to `rustfmt.toml`: stable rustfmt warns
  and ignores it, so local and CI results would silently diverge. Any new
  option needs a comment explaining why the default was insufficient, and a
  reformatting change lands as its own `style:` commit.
- Editors: enable format-on-save with rust-analyzer. It picks up the committed
  `rustfmt.toml` automatically, so no per-editor configuration is needed.

## Workflow

Follow the canonical [code review and promotion procedure](docs/engineering/review-and-promotion.md)
for pre-PR checks, agent review, base updates, merge and post-merge verification.
Use the existing PR template and a Conventional Commit-style title. All PRs
need passing applicable CI, even documentation-only PRs; a reviewer classification
is informational. Keep tests, docs and the Unreleased changelog current or
explain why they do not apply. Agent instructions are summarized in [AGENTS.md](AGENTS.md).

`scripts/ci-local.sh` runs the CI checks locally and prints a summary to paste
into the pull request as local evidence; `scripts/ci-local.sh --help` also
prints the commands that bring your branch up to date first. See
[development.md](docs/engineering/development.md#the-ci-checks-locally). While
GitHub Actions cannot start jobs, that summary can stand in for CI under the
[temporary exception](docs/engineering/review-and-promotion.md#temporary-exception-github-actions-cannot-start-jobs)
of the procedure.

Server-side enforcement is deferred for this private free-tier repository;
CI and the soft safeguards below do not prevent a merge. See ADR-0011 and #7.

For property tests and fuzzing:

- **Invariant changes deserve a property.** If you touch the dependency graph,
  the requirement evaluator or the `.env` provider, add or extend a property in
  `tests/property/` (see `docs/engineering/testing.md`) and commit any
  `proptest-regressions/` file it produces.
- **Changing a fixture changes the fuzz corpus.** Run `scripts/fuzz_seed.sh`
  after adding or editing anything in `tests/fixtures/schemas/`; the fuzz
  workflow fails if `fuzz/corpus/` is stale. Fuzzing itself is opt-in locally
  (`scripts/fuzz.sh`, nightly + `cargo-fuzz`).

## Dependency Advisories

If the `audit` job goes red, fix the dependency first (`cargo update`, or a
bump/replacement PR). Suppressing an advisory is possible but never anonymous:
add a record to [`security/audit-exceptions.toml`](security/audit-exceptions.toml)
with the advisory ID, crate, owner, rationale, tracking link and an expiry no
more than 180 days out — and mirror it into `.cargo/audit.toml` when the
action is `ignore`. `python3 scripts/check_audit_exceptions.py` is the same
check CI runs. Full policy: [SECURITY.md](SECURITY.md#dependency-advisories-cargo-audit).

## Branch protection (private free tier)

GitHub only offers protected branches / rulesets for private repos on paid
plans (or for public repos on any plan). Until then, `main` is guarded by
three layers instead of one server-side rule:

1. **Convention**: every change lands via a PR; merges are never direct
   pushes. Review output lives in the PR.
2. **Local hook**: `.githooks/pre-push` rejects direct pushes to `main`.
   Enable once per clone:

   ```bash
   git config core.hooksPath .githooks
   ```

   Emergency override: `ALLOW_DIRECT_PUSH=1 git push origin main`, with the
   reason written into the commit message.
3. **CI tripwire** (`.github/workflows/main-guard.yml`): on every push to
   `main`, each commit must resolve to a merged PR, else the `main guard`
   workflow fails loudly. Bypass: literal `[direct-push-ok]` in the commit
   message (e.g. a verified hotfix).

**Hard gate**: before the first production release, server-side enforcement
MUST be enabled — either make the repository public (unlocks branch
protection on the free tier) or upgrade the account to a plan that includes
private-repo protected branches. Enforce either via the web UI (Settings →
Branches) using `scripts/branch-protection.json` as the payload (require PR +
one approving review + CI `build-and-test`, no force pushes, no deletions).
This requirement is tracked in `docs/engineering/decisions.md` (ADR-0011) and
in the M5 spike review.

## Release Process

Releases are tagged from `main` after CI is green. See
[docs/engineering/development.md](docs/engineering/development.md#release-procedure)
for the checklist (and `docs/engineering/distribution.md` for installers and
artifacts). Tags are annotated, `vX.Y.Z`, SemVer.

## Reporting Bugs / Requesting Features

Use the issue templates. For security reports, see
[SECURITY.md](SECURITY.md) — do **not** open public issues.

## License

By contributing, you agree your contributions are licensed under the MIT
license, like the rest of the project.
