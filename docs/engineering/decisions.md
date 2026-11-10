# Architecture Decision Records

Small ADR log — one decision per record. Numbered, dated, immutable: supersede
with a new ADR instead of editing history.

## ADR-0001 — Relative `env_file` paths resolve against the schema directory
**Status**: accepted · **Phase**: 1

Provider paths like `.env.local` are resolved relative to the directory
containing `secretweaver.yaml`, not the process CWD — so
`secretweaver -c dir/secretweaver.yaml validate --stage local` behaves
identically from anywhere. Deviates from the design docs' CWD assumption;
enables deterministic integration tests (`assert_cmd` CWD = crate root).
`-c/--config`, `--from`, `--output` remain CWD-relative (explicit paths).

## ADR-0002 — Only `env_file` ships in Phase 1
**Status**: accepted · **Phase**: 1

Other provider types (`github_actions`, `aws_secrets_manager`,
`hashicorp_vault`, `vercel`, `shell`) parse — so `check` validates
forward-looking schemas — but the factory rejects them with a Phase 2 error.
Scope control; matches the docs' phasing.

## ADR-0003 — Explicit serde renames on ProviderConfig
**Status**: accepted · **Phase**: 1

`#[serde(tag = "type")]` with plain `rename_all = "snake_case"` would yield
`git_hub_actions` / `hash_i_corp_vault`. Explicit `#[serde(rename = …)]`
per variant keeps the schema contract readable and stable.

## ADR-0004 — Output formatting lives in the CLI only
**Status**: accepted · **Phase**: 1

The engine returns `ValidationReport` (issues as an enum); `main.rs` renders
human/json/github-actions. Keeps the library usable without a terminal and
JSON serialization decoupled from the issue enum (issues are not
hand-`Serialize`d; the CLI builds `serde_json::json!` directly).

## ADR-0005 — `Cargo.lock` policy & first-build commitment
**Status**: accepted · **Phase**: 1

Binary crate → lockfile belongs in git. The environment that created the
project had no crates.io access, so `Cargo.lock` is **not** in the
repository yet — the first `cargo build` generates it and it must be
committed before any release. `.gitignore` explicitly allows it.

## ADR-0006 — Exit codes 0/1 only; warnings vs errors via `--strict`
**Status**: accepted · **Phase**: 1

`0` pass / `1` fail. `SkippedDueToDependency` is a warning (dependency
gated); every other issue is an error. `--strict` promotes warnings.
No exit code 2+; unknown stage / bad schema / I/O all exit 1 with a
message on stderr. CI behavior is predictable by construction.

## ADR-0007 — Integration tests use `tests/cli/main.rs` / `tests/e2e/main.rs` shims
**Status**: accepted · **Phase**: 1

The design docs' layout (`tests/cli/*.rs` without a `main.rs`) compiles
nothing on stable Cargo — test targets require an entry point. Each suite
gets a 3-line `main.rs` with `mod …;` lines. Fixture-backed library tests
live in `tests/fixtures.rs` with `mod common;` (helpers in `tests/common/`).

## ADR-0008 — `publish = false` until v1.0.0
**Status**: accepted · **Phase**: 1

Prevents accidental `cargo publish` before the crates.io story (name,
metadata polish, release automation) is an explicit decision. Revisit at
v1.0.0 (see M5 issue: 1.0.0 decision gate).

## ADR-0009 — Dependency-skipped required secrets are warnings, not errors
**Status**: accepted · **Phase**: 1

`STRIPE_WEBHOOK_SECRET` missing while `STRIPE_SECRET_KEY` is missing is
meaningless noise, not a failure. `SkippedDueToDependency` + `#[strict]`
gives operators the knob.

## ADR-0010 — Push-on-demand model
**Status**: accepted · **Phase**: all

SecretWeaver never writes automatically (not on validate, not on check, not
in CI). Mutation happens only via explicit `push`/`pull`/`generate`. See
`docs/user/explanation/faq.md`.

## ADR-0011 — Branch protection deferred on private free tier; soft guardrails + hard pre-production gate
**Status**: accepted · **Phase**: 1 / until first production release · **Date**: 2026-11-08

This repository is private on the GitHub Free plan. GitHub gates protected
branches and rulesets for private repos behind a paid plan ("Upgrade to
GitHub Pro or make this repository public to enable this feature", HTTP 403;
same for `/rulesets`). No weaker payload relaxes this — the gate is the
plan, not the configuration.

**Decision**: do not fake enforcement. Ship soft guardrails instead and
require real enforcement before the first production release:

1. Local `.githooks/pre-push` hook blocks direct pushes to `main`
   (opt-in per clone; `ALLOW_DIRECT_PUSH=1` emergency override with a
   documented reason).
2. `.github/workflows/main-guard.yml` — every push to `main` must resolve
   each commit to a merged PR, else the job fails loudly (cannot block the
   push; it is the alarm). `[direct-push-ok]` commit marker is the
   documented bypass for verified hotfixes.
3. CODEOWNERS + PR discipline as today.
4. **Before the first production release**: enable server-side enforcement —
   make the repository public (free) or upgrade the account plan. Payload
   prepared at `scripts/branch-protection.json` (PR + 1 approving review +
   `build-and-test` required, force pushes/deletions denied). Record the
   flip as an ADR superseding this one.

**Consequences**: merges to `main` are socially enforced, not technically.
Acceptable for a pre-v0.1.0 private project; unacceptable for anything
claiming production readiness — hence the hard gate.

## ADR-0005a — ADR-0005 resolved: Cargo.lock committed
**Status**: supersedes the interim state of ADR-0005 · **Date**: 2026-11-08

CI ran the crate for the first time (no local Rust toolchain available at
creation time). A `lockfile` job auto-generated `Cargo.lock` (version = 3,
registry git index) and committed it as `019f23a` on
`arena/29457f79-secretsurfer`. `cargo check --locked` works; the msrv job uses
`--locked`. ADR-0005's "not committed" clause is retired; the lockfile policy
(binary crate → commit the lock) now holds.

## ADR-0014 — CI caching via Swatinem/rust-cache, one writer per shared key
**Status**: accepted · **Phase**: 2 · **Date**: 2026-11-10 · **Issue**: #26

Cargo's dependency build dominated every CI job (full dependency compile on
every run, plus a multi-minute `cargo install cargo-audit`). The first caching
attempt used `actions/cache` with a hand-rolled key over `Cargo.lock` /
`Cargo.toml` and the raw `target/` directory — which caches incremental and
workspace artifacts that should never be persisted, and is keyed by nothing
else, so a toolchain bump silently restores stale artifacts.

**Decision**: use `Swatinem/rust-cache@v2` in every job that invokes cargo.
It understands cargo: it caches `$CARGO_HOME` (index, crate archives, git
checkouts, and — via `cache-bin` — binaries installed during the job) plus
`target/`, and prunes non-dependency and incremental artifacts before saving.
Its key already includes the toolchain version, the lockfile/manifest hash and
compiler-relevant env vars.

Sharing is explicit, because **a cache key can only be written once**: whoever
saves first wins, and later saves are no-ops. Each shared key therefore has
exactly one designated writer; every other job sharing it sets
`save-if: "false"`, and jobs that compile nothing set `cache-targets: "false"`
so they cannot overwrite a good `target/` snapshot with an empty one
(`debug` → written by `build-and-test`, read by `doc`/`fmt`/`fmt-fix`;
`clippy`, `check-<toolchain>`, `release`, `audit` each own their key).

**Consequences**: warm runs skip dependency compilation entirely; the `audit`
job reuses the compiled `cargo-audit` binary. Two properties are relied on and
documented: GitHub scopes caches to the writing branch (a PR cannot read or
poison another PR's cache, and no PR cache is visible to `main`), and the
lockfile/toolchain hashes in the key prevent cross-dependency-set restores.
Job summaries report cache hits and step timings, so a regression in cache
effectiveness is visible without downloading logs.

## ADR-0015 — Formatting policy: committed rustfmt.toml, default style
**Status**: accepted · **Phase**: 2 · **Date**: 2026-11-10 · **Issue**: #28

**Decision**: commit a `rustfmt.toml` containing `edition = "2021"` and nothing
else — rustfmt's default style, on the same edition as `Cargo.toml`.

Rejected alternatives considered:

- *No config file*: formatting is whatever the local rustfmt default is, and a
  future rustfmt "style edition" would silently reformat the whole tree on the
  first CI run after the toolchain moved.
- *A rich config file*: every non-default option is a taste argument in code
  review, and options that are unstable on the MSRV (1.89) or on stable are
  warned about and ignored locally — which makes `cargo fmt` diverge between
  developer machines and the `fmt` gate.

Pinning `edition` pins `style_edition` (it follows `edition`), so a future
style-edition bump becomes a deliberate, reviewable PR instead of a surprise
reformat. Rules for changing the file (stable options only, comment for the
deviation, reformatting commits separated) live in CONTRIBUTING.md.

**Consequences**: zero formatting churn when this lands (the values match what
`cargo fmt` already inferred from `Cargo.toml`); the `fmt` gate and local
editors provably use the same configuration.

## ADR-0016 — `cargo audit` exceptions are time-boxed and owned
**Status**: accepted · **Phase**: 2 · **Date**: 2026-11-10 · **Issue**: #29

`cargo audit` is a blocking, required check, so sooner or later an advisory
will need to not fail a build — a dev-only dependency, an unreachable code
path, an unmaintained transitive crate with no drop-in replacement. Silencing
that inline (`--ignore` on the command line, or an uncommented ID in
`.cargo/audit.toml`) loses the only two facts that matter later: who decided,
and when the decision lapses.

**Decision**: split the mechanism in two and make drift between the halves a
CI failure.

- `security/audit-exceptions.toml` — the policy record: advisory ID, crate,
  kind, `action`, owner, rationale, `added` / `expires`, tracking link.
  - `acknowledge` = keep reporting it, but the acceptance is on record (used
    for informational advisories such as "unmaintained").
  - `ignore` = suppress it; requires a corresponding entry in
    `.cargo/audit.toml` and a tracking link to the removal work.
- `.cargo/audit.toml` — the machine-readable half consumed by `cargo audit`
  (`[advisories].ignore`).

`scripts/check_audit_exceptions.py` (same script locally and in the `audit`
job) fails on malformed records, expired records, and any drift between the two
files; it warns 30 days before expiry, when a suppression has no tracking link,
and when a record's crate is no longer in `Cargo.lock`. Exceptions are capped
at 180 days: an exception is renewed with a fresh justification, not granted
once.

**Consequences**: no advisory is suppressed today — the one live informational
advisory (`RUSTSEC-2024-0449`, `unsafe-libyaml` unmaintained via the deprecated
`serde_yaml`) is *acknowledged*, so it stays visible in CI output while the
YAML-stack migration is tracked. Tightening the gate (`deny = ["warnings"]`)
is a separate, deliberate change that requires promoting every `acknowledge`
record to `ignore` or removing the dependency. The `audit` job joins
`build-and-test` in the required-check list (`scripts/branch-protection.json`);
it needs network access to fetch the advisory database, so a fetch failure is
re-run, not excused.
