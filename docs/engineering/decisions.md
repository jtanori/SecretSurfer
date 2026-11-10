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

## ADR-0011a — Manual release commits on `main` use the documented bypass
**Status**: clarifies ADR-0011 · **Date**: 2026-11-10

Manual `chore(release): X.Y.Z` commits pushed directly to `main` are part of
the documented release procedure (pre-release-plz). They are not bypasses in
spirit — but the `main guard` tripwire is intentionally strict and flags every
push to `main` without a merged PR (observed on `164a08b`, v0.1.0).

Resolution: keep the tripwire strict; the release procedure now includes the
literal `[direct-push-ok]` marker in the release commit message (see
development.md / distribution.md). From v0.2.0, release-plz routes release
commits through a merged PR, so this marker is only needed for manual
releases. The v0.1.0 tripwire failure is accepted as the expected signal, not
a defect; history is not rewritten (the tag points at that commit).

## ADR-0012 — Unknown schema keys are a hard parse error
**Status**: accepted · **Date**: 2026-11-10

Earlier, serde silently ignored unknown keys in `secretweaver.yaml`
(forward-compat habit, but hostile to typos: `requied:` would parse and do
nothing, leaving a required secret unenforced in CI).

**Decision**: reject unknown keys at every level, before serde sees the
document, via a YAML tree walk in `parse_schema` (`reject_unknown_fields`).
serde's own `deny_unknown_fields` was rejected as the mechanism because it
is not supported on the internally-tagged `ProviderConfig` enum
(`tag = "type"`) and would produce two divergent enforcement paths.

Covered levels: document root, `project`, `stages` (key set), per-provider
configuration (fields valid for that provider `type`), secret definitions,
`required_when[]`, `generate`, `provider_options` (provider name + `scope`
(`repository`/`environment` for `github_actions`) and `key_name` non-empty),
`groups`.

**Consequences**: typo'd or stale keys fail `secretweaver check` with a
precise path (`secrets.DATABASE_URL: unknown field 'requied'`). Schemas using
future-format keys error on old binaries — acceptable pre-1.0; the
`version` field remains the format-evolution signal. Known keys only; there
is intentionally no "allow unknown" escape hatch.

## ADR-0013 — `provider_options` keyed by provider type
**Status**: accepted · **Date**: 2026-11-10 · relates: FR-PRV-6

`secrets.<NAME>.provider_options` is a map of **provider type** →
`{ scope?, key_name? }` (e.g. `github_actions: { scope: environment, key_name:
STAGING_DB_URL }`), not stage-scoped and not free-form. The schema key stays
stable (dependencies, `.env` files, defaults); only the provider-facing name
and placement change. `secretweaver info` prints the effective overrides.
The GitHub Actions provider (#8, ADR-0014) consumes these — parse/validate/
`info` plumbing shipped first, the provider lands with ADR-0014.

## ADR-0014 — GitHub Actions provider: write-only values, scope resolution, wiring

**Status**: accepted · **Date**: 2026-11-10 · relates: ADR-0013, FR-PRV-4, FR-PRV-6, #8

Decided in the #8 implementation:

1. **Values are write-only.** GitHub never returns secret plaintext over
   the API. `get`/`get_all` return `****` placeholders;
   `SecretProvider::values_readable()` (default `true`) returns `false` for
   this provider. The validation engine skips format/pattern/length checks
   on write-only providers (presence/dependencies still enforced); `pull`
   refuses up front with guidance; the shared conformance suite is not
   wired up — wire-level tests use a mock HTTP server (`wiremock`) that
   decrypts the captured sealed box with the generated keypair.
2. **Scope resolution.** Per-secret `provider_options.github_actions.scope`;
   default is `environment` when the stage provider sets `environment:`,
   else `repository`. `scope: environment` without a stage-level
   `environment:` fails fast (before any HTTP call). `list_keys`/`diff`
   reverse-map provider-facing names back to schema keys; mixed-scope
   stages query both endpoints and merge. Duplicate effective
   `key_name`s across secrets are a provider-construction error.
3. **Token from the environment, never the schema.** `token_env_var`
   (default `GITHUB_TOKEN`). The automatic `GITHUB_TOKEN` cannot manage
   Actions secrets (no `secrets` job permission exists) — in Actions use a
   fine-grained PAT (*Repository permissions → Secrets (read and write)*)
   or classic PAT (`repo` scope) stored as a repository secret and exposed
   via `env:`.
4. **`SW_GITHUB_API_URL`** overrides the API base (GitHub Enterprise
   Server); default `https://api.github.com`.
5. **`push --dry-run` constructs no provider** — plans print effective
   `scope · key_name` and never need credentials.
6. **Secret names** must match `[A-Za-z_][A-Za-z0-9_]*`, no case-insensitive
   `GITHUB_` prefix — validated at provider construction and surfaced in
   422 hints.
7. Encryption is NaCl `crypto_box_seal` via libsodium
   (`sodiumoxide`); HTTP via `reqwest` (rustls). No system OpenSSL needed.
8. **Environment endpoints have no `/actions` segment**: repository secrets
   live at `/repos/{}/actions/secrets`, environment secrets at
   `/repos/{}/environments/{name}/secrets`. List endpoints paginate via
   RFC 5988 `Link` headers (`per_page=100`, followed to exhaustion).
