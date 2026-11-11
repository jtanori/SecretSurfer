#!/usr/bin/env python3
"""SecretSurfer backlog bootstrap — creates the M1-M5 milestones' issues in jtanori/SecretSurfer.

Milestones (1-5) and labels (area:*, kind:*) already exist (created 2026-11-08).

This file holds the original backlog of 2026-11-08. Phase 2 was re-scoped on
2026-11-11 (plans/phase-2-environment-featured.md): milestone 2 was retitled,
which the M2 constant below follows, and scripts/phase2-backlog.py rewrites
the bodies of #8, #13, #14 and #15, moves issues to Phase 2.1 and to
milestone 4 and adds new ones. The bodies and milestone assignments below are
the original ones; every title still exists, so a re-run creates nothing.

Usage:
    python3 create-backlog.py            # create all issues
    python3 create-backlog.py --dry-run  # print what would be created

Idempotent: skips titles that already exist (any state).
Requires: gh CLI authenticated with `issues: write` on the repo.
(This session's token was able to create labels and milestones but received
HTTP 403 "Resource not accessible by integration" on issue creation — hence
this script for an interactive operator to run.)
"""
import subprocess, sys, json

REPO = "jtanori/SecretSurfer"
DRY_RUN = "--dry-run" in sys.argv

M1 = "Phase 1 — Build, CI & v0.1.0"
M2 = "Phase 2 — Environment Featured (v0.2.0)"
M3 = "Phase 3 — Security & Compliance (v0.3.0)"
M4 = "Distribution & Ecosystem (v1.0.0 candidate)"
M5 = "Exploratory"

ISSUES = [
(M1, "kind:chore,area:ci", "[P0] Verify the first clean build and fix defects",
"""## Scope
The project has never been compiled. Run `cargo build` (fresh clone, Rust 1.89) on a clean machine or CI, fix any defects that surface (type errors, borrow issues, dead code warnings), and record the result in this issue. Dependencies called out in review: uuid Display impl, IndexMap serde, colored, base64.

## Docs
- docs/engineering/development.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] `cargo build` succeeds on Linux/macOS/Windows
- [ ] `cargo test` passes (unit + integration + e2e)
- [ ] Any fixes committed as small `fix:` commits
- [ ] Notes on remaining warnings posted here

**FRD**: FR-DIST-1, FR-DEV-1"""),
(M1, "kind:chore,area:ci", "Commit Cargo.lock after the verified build",
"""## Scope
Binary crates should commit their lockfile. Generate it with the verified build and commit it. ADR-0005 explains why it is absent today (no crates.io access at creation).

## Docs
- docs/engineering/decisions.md (ADR-0005)
- docs/engineering/development.md (Release Procedure)

## Acceptance criteria
- [ ] `Cargo.lock` committed
- [ ] `cargo build --locked` passes on CI
- [ ] `.gitignore` still allows lockfile

**FRD**: FR-DIST-1"""),
(M1, "kind:chore,area:distribution", "Merge PR #1, cut v0.1.0 (tag, changelog, GitHub Release)",
"""## Scope
After PR #1 is approved and CI is green: date CHANGELOG.md ([0.1.0] - YYYY-MM-DD), commit `chore(release): 0.1.0`, annotated tag `v0.1.0` on `main`, `gh release create v0.1.0`, verify `cargo install --path .` + smoke test against examples/.

## Docs
- docs/engineering/development.md (Release Procedure — v0.1.0)
- docs/engineering/distribution.md (Release Checklist)
- CONTRIBUTING.md

## Acceptance criteria
- [ ] PR #1 merged with green required CI
- [ ] v0.1.0 tag on main; release published with notes
- [ ] `cargo install --path .` smoke test passes on a clean checkout
- [ ] README version badge updated (if introduced)

**FRD**: FR-DIST-6"""),
(M1, "kind:chore,area:ci", "Flip fmt/clippy CI gates from advisory to required",
"""## Scope
CI currently runs fmt and clippy as continue-on-error advisory gates because the code has never been built. After a green build (issue above), remove `continue-on-error` so `cargo fmt --check` and `cargo clippy -- -D warnings` block merges.

## Docs
- .github/workflows/ci.yml (header comment)
- docs/engineering/development.md

## Acceptance criteria
- [ ] `cargo fmt --check` clean in CI
- [ ] `cargo clippy -- -D warnings` clean in CI
- [ ] Header comment in ci.yml updated

**FRD**: FR-DEV-1"""),
(M1, "kind:chore,area:ci", "Flip audit/MSRV/rustdoc CI gates from advisory to required",
"""## Scope
Same treatment for the remaining advisory gates: `cargo audit` (decide on a checked-in exceptions policy first), MSRV check (`cargo check` on Rust 1.89), and `cargo doc --no-deps -D warnings`.

## Docs
- .github/workflows/ci.yml
- docs/engineering/trd.md (Compatibility Policy — MSRV 1.89)

## Acceptance criteria
- [ ] `cargo audit` runs and any allowed exceptions are documented
- [ ] MSRV cargo check required in CI
- [ ] `cargo doc --no-deps -D warnings` passes

**FRD**: FR-DEV-3"""),
(M1, "kind:chore,area:ci", "main guardrails: hook + main-guard tripwire; branch protection on plan/visibility upgrade (hard gate pre-production)",
"""## Scope
Private free-tier repo: server-side branch protection and rulesets are plan-gated (HTTP 403; verified 2026-11-08). Soft guardrails are already committed (.githooks/pre-push, .github/workflows/main-guard.yml) — this issue enables Dependabot alerts, verifies the guardrails work, and hard-gates real enforcement before the first production release (make repo public OR upgrade the plan; payload: scripts/branch-protection.json). See ADR-0011.

## Docs
- CONTRIBUTING.md (Branch protection section)
- docs/engineering/decisions.md (ADR-0011)
- docs/engineering/development.md (Release Procedure — pre-production hard gate)
- scripts/branch-protection.json

## Acceptance criteria
- [ ] Dependabot alerts enabled (or explicitly accepted as off)
- [ ] pre-push hook blocks direct push to main (verified by trying it once)
- [ ] main-guard workflow fails correctly on a direct-push test (then restored)
- [ ] Before the first production release: repo public or upgraded plan; branch protection ON with required `build-and-test` + PR; ADR-0011 superseded

**FRD**: FR-DEV-2"""),
# ---------- M2 ----------
(M2, "kind:feature,area:providers", "GitHub Actions provider (environment/repository scopes)",
"""## Scope
Implement the `SecretProvider` contract for GitHub Actions: fine-grained PAT / `GITHUB_TOKEN`, repository and environment secret scopes, `exists()` support, write-only values (get returns masked placeholder), set/update via the public REST API, dry-run mode.

## Docs
- docs/user/reference/providers.md
- docs/engineering/trd.md (Provider contract)
- docs/engineering/roadmap.md

## Acceptance criteria
- [ ] Push updates/creates secrets via API; dry-run prints plan
- [ ] Environment scope tested against a real repo/environment
- [ ] Conformance suite passes (where get is meaningful) or is documented as write-only
- [ ] Errors are actionable (401/403/404 with remediation hints)

**FRD**: FR-PRV-4, FR-PRV-1"""),
(M2, "kind:feature,area:providers", "provider_options: scope and key_name overrides",
"""## Scope
Support `provider_options.<provider>.{scope,key_name}` per secret — e.g. push `STAGING_DB_URL` in the environment `staging` while keeping the schema key stable.

## Docs
- docs/user/reference/schema-reference.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] Schema parses provider_options; unknown keys rejected gracefully
- [ ] GitHub Actions provider honors scope + key_name
- [ ] `info` shows the effective provider keys

**FRD**: FR-PRV-6"""),
(M2, "kind:feature,area:schema", "Wire stage inheritance (inherits_from) into CLI",
"""## Scope
The resolver exists in the library (`src/stage/resolver.rs`) but validate/diff/list ignore it. Resolve effective requirement trees base-first; Required wins over Optional; cycles already rejected by check.

## Docs
- docs/engineering/trd.md (Stage resolution)
- docs/user/reference/schema-reference.md

## Acceptance criteria
- [ ] `validate --stage production` validates inherited requirements too
- [ ] Dependency evaluation sees merged effective requirements
- [ ] Integration tests cover a 2-level chain

**FRD**: FR-SCH-6"""),
(M2, "kind:feature,area:providers", "AWS Secrets Manager provider",
"""## Scope
`aws_secrets_manager` provider using the AWS SDK: create/update/get/exists/list/delete against a configured region and (optional) KMS key. STS/creds via default chain. Conformance suite integration.

## Docs
- docs/user/reference/providers.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] All contract methods incl. list_keys (names only)
- [ ] Works with default credential chain (env, shared config, instance profile)
- [ ] Error messages pinpoint missing/invalid credentials

**FRD**: FR-PRV-5, FR-PRV-1"""),
(M2, "kind:feature,area:providers", "HashiCorp Vault provider (token, AppRole, Kubernetes auth)",
"""## Scope
`hashicorp_vault` provider with configurable mount/path prefix and KV-v2 support; auth methods token, AppRole, and Kubernetes (ServiceAccount JWT). Conformance suite integration where meaningful.

## Docs
- docs/user/reference/providers.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] KV v2 read/write round-trip
- [ ] Three auth methods: token, AppRole, Kubernetes
- [ ] Path prefix configurable; default `secret/`

**FRD**: FR-PRV-5, FR-PRV-1"""),
(M2, "kind:feature,area:providers", "Vercel provider (project env variables)",
"""## Scope
`vercel` provider: read/create/update/delete project environment variables scoped to preview/production/development. Uses Vercel REST API with a project+team token. list_keys by name.

## Docs
- docs/user/reference/providers.md

## Acceptance criteria
- [ ] Push creates/updates env vars per target
- [ ] list shows names only
- [ ] Error messages include Vercel API request IDs

**FRD**: FR-PRV-5, FR-PRV-1"""),
(M2, "kind:feature,area:providers", "Shell provider (escape hatch)",
"""## Scope
`shell` provider: `push_command`/`pull_command`/`check_command` with `{key}` and `{value}`/`{file}` placeholders; exec without shell injection (direct argv or sh -c with strict escaping); exit code semantics; dry-run support.

## Docs
- docs/user/reference/providers.md
- docs/user/how-to/examples.md (Scenario C)

## Acceptance criteria
- [ ] Runs user-defined commands; stdout/stderr captured
- [ ] Injection-resistant placeholder substitution
- [ ] Timeout + non-zero exit reported clearly

**FRD**: FR-PRV-5, FR-PRV-1"""),
(M2, "kind:feature,area:providers", "Multi-provider orchestration per stage",
"""## Scope
Stages may declare multiple providers; define read (first-hit) and write (fanout or first-only) semantics, ordered by schema order, with clear conflict errors and dry-run output.

## Docs
- docs/user/reference/schema-reference.md
- docs/engineering/trd.md
- docs/engineering/roadmap.md

## Acceptance criteria
- [ ] Read merge order documented and implemented
- [ ] Write policy: all-or-first configurable per provider block
- [ ] Conflicting values detection with explicit error

**FRD**: FR-PRV-7"""),
(M2, "kind:feature,area:cli", "Diff expansion: created/updated/unchanged",
"""## Scope
Extend `secretweaver diff --stage` beyond missing/extra to classify provider keys into created / updated / unchanged (when the provider supports values; masked comparison otherwise).

## Docs
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] json output includes created/updated/unchanged arrays
- [ ] human output shows a compact summary table
- [ ] Masked providers report created/extra only (documented)

**FRD**: FR-CLI-14"""),
(M2, "kind:feature,area:providers", "env_file provider hardening: export prefix, inline comments, multiline",
"""## Scope
Support `export KEY=value` lines (read+write with keep-export), ` #`-separated inline comments after unquoted values, and multiline values via double-quoted blocks containing escaped newlines.

## Docs
- docs/user/reference/schema-reference.md (env_file semantics)
- docs/engineering/trd.md (env_file Provider Semantics)

## Acceptance criteria
- [ ] Round-trips every new construct without corruption
- [ ] Conformance suite extended
- [ ] Edge cases covered: quoted values containing #, export with quotes, empty values

**FRD**: FR-PRV-8, FR-PRV-2"""),
(M2, "kind:feature,area:cli", "`secretweaver doctor` — environment diagnostics",
"""## Scope
New command: discovers schema, runs provider `health_check`s for the stage, verifies PATH resolution of the binary, Rust/MSRV, writable output paths, git presence; prints a checklist with pass/fail and remediation hints; exit 0/1.

## Docs
- docs/user/reference/cli-reference.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] `doctor --stage local` prints actionable checks
- [ ] json output format supported
- [ ] Failing check exits 1

**FRD**: FR-CLI-13"""),
(M2, "kind:feature,area:distribution", "npm wrapper package @secretweaver/cli",
"""## Scope
Publish a thin npm wrapper that downloads the correct release binary for the platform/arch and exposes `secretweaver`. Pin versions to the GitHub release; verify checksums.

## Docs
- docs/engineering/distribution.md (npm Wrapper)

## Acceptance criteria
- [ ] `npm i -g @secretweaver/cli` installs and runs
- [ ] Postinstall picks correct artifact + verifies SHA256
- [ ] Publish pipeline documented (manual for now)

**FRD**: FR-DIST-3"""),
(M2, "kind:chore,area:distribution", "cargo-dist: plan, artifacts, installers",
"""## Scope
Run `cargo dist init`, review generated CI, enable on a tag: shell/PowerShell installers, checksums, Homebrew formula generation, GitHub Release artifacts. Verify on the v0.2.0 dry run.

## Docs
- docs/engineering/distribution.md (cargo-dist)
- dist-workspace.toml

## Acceptance criteria
- [ ] `cargo dist plan` passes locally
- [ ] Tag build produces installers + checksums
- [ ] Install one-liners verified on Linux/macOS/Windows

**FRD**: FR-DIST-2"""),
(M2, "kind:feature,area:distribution", "Docker image (distroless, GHCR)",
"""## Scope
Multi-stage build → `gcr.io/distroless/cc`. Publish to GHCR on tag as `ghcr.io/jtanori/secretweaver:{latest,MAJOR.MINOR.PATCH,MAJOR.MINOR}`.

## Docs
- docs/engineering/distribution.md (Docker)

## Acceptance criteria
- [ ] Image < 20 MB, runs as nonroot
- [ ] `docker run ... secretweaver --help` works
- [ ] Publish on tag via CI

**FRD**: FR-DIST-4"""),
(M2, "kind:feature,area:distribution", "Composite GitHub Action for PR validation",
"""## Scope
`uses: jtanori/secretweaver-action@v1`: inputs `stage`, `strict`, `config`; downloads the pinned release binary (with cache), runs `secretweaver validate ... --format github-actions`, propagates annotations.

## Docs
- docs/engineering/distribution.md (Composite GitHub Action)

## Acceptance criteria
- [ ] Action marketplace-ready README + action.yml
- [ ] Annotated errors appear in PR checks
- [ ] Works on forked PRs (no secrets required)

**FRD**: FR-DIST-5"""),
(M2, "kind:chore,area:distribution", "release-plz: automated release PRs",
"""## Scope
Wire release-plz: on each merge to main it opens a release PR bumping Cargo.toml version from Conventional Commits and rolling CHANGELOG.md; merge triggers tag + GitHub Release. v0.1.0 is manual; this covers v0.2.0+.

## Docs
- docs/engineering/development.md (Release Procedure)
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] release-plz workflow committed
- [ ] Release PR opens automatically on conventional commits
- [ ] CHANGELOG generated correctly for breaking changes

**FRD**: FR-DIST-7"""),
(M2, "kind:chore,area:schema", "Decision: deny_unknown_fields for schema strictness",
"""## Scope
Currently serde tolerates unknown keys (forward compat). Evaluate & decide: switch to `deny_unknown_fields` (catches typos; breaks forward-compat) vs keep-tolerant + warn. Document in ADR + implement warnings if keeping.

## Docs
- docs/engineering/trd.md (Schema format compatibility)
- docs/engineering/decisions.md

## Acceptance criteria
- [ ] ADR recorded with rationale
- [ ] Behavior implemented per decision
- [ ] Tests cover typo'd key handling

**FRD**: FR-SCH-1"""),
(M2, "kind:chore,area:cli", "Shell completions (clap_complete) for bash/zsh/fish/pwsh",
"""## Scope
Generate completions at build time or via `secretweaver completions <shell>`; document install in development.md.

## Docs
- docs/engineering/development.md

## Acceptance criteria
- [ ] `secretweaver completions zsh` emits valid script
- [ ] Docs updated with install snippets

**FRD**: FR-CLI-11"""),
(M2, "kind:chore,area:ci", "CI speed: cargo caching (rust-cache)",
"""## Scope
Add Swatinem/rust-cache to all CI jobs; share registry/build caches; target < 4 min warm builds.

## Docs
- .github/workflows/ci.yml

## Acceptance criteria
- [ ] Cache hit on second run measurably faster
- [ ] No cache poisoning between PRs (keys scoped)

**FRD**: FR-DEV-1"""),
(M2, "kind:chore,area:schema", "Property-based tests: dependency graph, evaluator, env round-trip",
"""## Scope
Re-introduce proptest (dropped for MVP): no input yields a valid cycle as acyclic; topological order is a fixpoint; env_file read(write(x)) == x for generated values.

## Docs
- docs/engineering/testing.md (Property-Based Testing)

## Acceptance criteria
- [ ] proptest module with >= 3 properties
- [ ] Seeds documented; failures shrink automatically

**FRD**: FR-VAL-6, FR-PRV-2"""),
(M2, "kind:chore,area:ci", "rustfmt.toml + documented formatting policy",
"""## Scope
Commit a minimal rustfmt.toml (edition 2021, default style) and document it; ensure `cargo fmt --check` matches CI gate.

## Docs
- CONTRIBUTING.md

## Acceptance criteria
- [ ] rustfmt.toml committed
- [ ] CI fmt gate passes

**FRD**: FR-DEV-1"""),
(M2, "kind:chore,area:ci", "cargo audit exceptions policy",
"""## Scope
Define the policy for `cargo audit` advisories that cannot/should not fail builds: documented exceptions file with owner + rationale + expiry; flip the audit gate accordingly.

## Docs
- .github/workflows/ci.yml
- SECURITY.md

## Acceptance criteria
- [ ] Policy documented in SECURITY.md
- [ ] Exceptions file (if any) with expiry dates
- [ ] Audit gate flips to required after this lands

**FRD**: FR-DEV-3"""),
# ---------- M3 ----------
(M3, "kind:feature,area:security", "Wire heuristic scanner into `validate --strict`",
"""## Scope
Phase 3 core: run the scanner on present values (env_file stages) inside validate; score < threshold fails under --strict; threshold configurable via policies.yaml; report lists findings without values.

## Docs
- docs/engineering/security.md
- src/security/scanner.rs

## Acceptance criteria
- [ ] Scanner runs under --strict; issues appear in report
- [ ] Values are never echoed
- [ ] Unit + integration tests for threshold behavior

**FRD**: FR-SEC-4, FR-SEC-3"""),
(M3, "kind:feature,area:security", "Rotation tracking: rotate_every_days + state file",
"""## Scope
Schema `rotate_every_days` per secret; `.secretweaver/rotation.json` (gitignored) records last-rotated; `secretweaver rotation status|mark` commands; CI-friendly output (json) + exit codes.

## Docs
- docs/engineering/security.md (Rotation & Policy)

## Acceptance criteria
- [ ] rotation status lists overdue/soon secrets
- [ ] mark updates state file atomically
- [ ] state file contains no values

**FRD**: FR-SEC-5"""),
(M3, "kind:feature,area:security", "Policies enforcement (.secretweaver/policies.yaml)",
"""## Scope
Load per-stage policies: min_score, forbidden_patterns, allowed_enums?; validate --strict fails on breach; `secretweaver policies check` for CI; clear error messages and docs.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Policies parse, validate, enforce
- [ ] Unknown policy keys rejected
- [ ] Example policies committed under examples/

**FRD**: FR-SEC-6"""),
(M3, "kind:feature,area:security", "Pre-commit hook integration",
"""## Scope
`secretweaver scan --staged` (or pre-commit framework snippet): scans staged files for likely secrets + validates schema; documented install via pre-commit config and manual hook.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Hook fails commit on critical findings
- [ ] Bypass documented with warning
- [ ] pre-commit config snippet verified

**FRD**: FR-SEC-7"""),
(M3, "kind:feature,area:security", "Audit log for push/pull/delete (opt-in)",
"""## Scope
Append-only `.secretweaver/audit.log` (JSON lines): timestamp, command, stage, key names (never values), actor (env USER). Opt-in via policies/config. rotation commands included.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Log written on mutations
- [ ] No secrets in log (tested)
- [ ] Rotate/truncate guidance documented

**FRD**: FR-SEC-8"""),
(M3, "kind:feature,area:ci", "Schema-aware secret-scan CI job",
"""## Scope
CI job that scans the repo for committed secrets with awareness of secretweaver.yaml (ignore declared var names, focus on .env*, flag schema-like values). Builds on gitleaks or a vendored scanner.

## Docs
- docs/engineering/security.md
- .github/workflows/ci.yml

## Acceptance criteria
- [ ] Job fails on committed .env with values
- [ ] False-positive tuning documented

**FRD**: FR-SEC-3, FR-SEC-4"""),
(M3, "kind:feature,area:security", "`secretweaver scan` standalone command",
"""## Scope
Standalone advisory scan of a stage's provider: prints per-secret score + findings; json output; exit 0 always unless --strict (then 1 on below-threshold).

## Docs
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] scan --stage works against env_file fixture
- [ ] json output schema-stable
- [ ] Documented in CLI reference

**FRD**: FR-SEC-9"""),
(M3, "kind:feature,area:security", "Production safety rules pack (test keys/localhost/example values)",
"""## Scope
Built-in rule pack active for production-like stages: flags sk_test_*/pk_test_*, localhost URLs, EXAMPLE/PLACEHOLDER markers; configurable severity; off in local stage.

## Docs
- docs/engineering/security.md
- src/security/scanner.rs

## Acceptance criteria
- [ ] Rules fire only in production stages
- [ ] Findings grouped by secret in output
- [ ] Unit tests for each rule

**FRD**: FR-SEC-10"""),
(M3, "kind:chore,area:security", "Security response tabletop exercise",
"""## Scope
Run one tabletop: simulated leaked schema+value in a PR; time the response; refine SECURITY.md contacts, rotation duties, and disclosure timeline.

## Docs
- SECURITY.md
- docs/engineering/security.md

## Acceptance criteria
- [ ] Tabletop notes committed (docs/engineering/security-response.md or similar)
- [ ] SECURITY.md updated with contact SLA

**FRD**: SECURITY.md (process)"""),
(M3, "kind:chore,area:ci", "Run the security-response drill in CI (guard the runbook's assumptions)",
"""## Scope
`docs/engineering/security-response.md` records what happened in the 2026-11-10 exercise, and `scripts/security-drill.sh` exits 1 when a step the runbook relies on stops behaving as recorded. Nothing runs the script: CI does not, and the next exercise is only due before publication, after a real incident, or in 12 months. A runbook assumption that silently becomes false would therefore be discovered mid-incident.

Two failures of that kind have already happened once each, and both are invisible today unless someone runs the drill by hand:

- **Finding F5** - the documented purge under-counts. GitHub's article prescribes a plain clone; with it, `git-filter-repo` 2.47.0 reported 0 affected pull requests instead of 2. That is the number GitHub Support asks for. The runbook therefore clones with `--mirror`. Replacing that `--mirror` with a plain clone plus an explicit `refs/pull/*` fetch makes the drill fail.
- The stand-in server models GitHub's read-only pull-request refs with `receive.hideRefs refs/pull`. Removing that makes the drill fail the check that a closed pull request keeps serving the value.

Add a CI job that runs `scripts/security-drill.sh`. It needs `git-filter-repo` >= 2.47 (`pip install git-filter-repo`) and about a second: the script is hermetic (temp dir, bare stand-in server, random canary that is never printed) and never contacts the real remote.

Decide and record how it reports. The drill guards documentation, not the binary, so a failure should probably not block a merge - but it must be visible. Options: a required check, a non-blocking job, or a weekly `schedule` run that opens an issue on failure.

## Docs
- docs/engineering/security-response.md (Runbook A, Findings, Replay)
- scripts/security-drill.sh
- .github/workflows/ci.yml
- SECURITY.md (process)

## Acceptance criteria
- [ ] A workflow job runs `scripts/security-drill.sh`, installing `git-filter-repo` >= 2.47 first
- [ ] A drill failure reaches the maintainer: a failing check or an opened issue. Whether it blocks a merge is decided here and recorded in the runbook
- [ ] The job's runtime is added to the Timings table in the runbook if it differs from the local measurements (0.8 to 1.2 s)
- [ ] The runbook's "Exercise again" line and the header of `scripts/security-drill.sh` say that CI runs the drill

**FRD**: FR-DEV-1 (CI); guards docs/engineering/security-response.md"""),
# ---------- M4 ----------
(M4, "kind:chore,area:docs", "mdBook documentation site + GitHub Pages",
"""## Scope
Port docs/ to mdBook (src structure, book.toml with search), deploy via GitHub Pages on tag/main; sidebar generated from Diátaxis tree; versioned for each release?

## Docs
- docs/README.md
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] mdbook build passes
- [ ] Pages site live at https://jtanori.github.io/SecretSurfer
- [ ] Links verified in CI

**FRD**: FR-DEV-5"""),
(M4, "kind:feature,area:distribution", "Scoop and winget manifests",
"""## Scope
Add Windows distribution: Scoop bucket manifest (auto-updated on release) and winget PR submission; checksums from release artifacts.

## Docs
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] `scoop install secretweaver` works from bucket
- [ ] winget manifest merged (or PR open)
- [ ] Update automation documented

**FRD**: FR-DIST-2"""),
(M4, "kind:chore,area:docs", "CI examples: GitLab CI and Bitbucket Pipelines",
"""## Scope
Document SecretWeaver in GitLab CI and Bitbucket Pipelines (with runner config and artifacts caching), mirroring the GitHub Actions guide; add both to the mdBook site when it lands.

## Docs
- docs/user/how-to/ci-cd.md
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] Both examples validated on real pipelines
- [ ] Docs PR merged

**FRD**: FR-DIST-8"""),
(M4, "kind:chore,area:distribution", "Homebrew tap automation on release",
"""## Scope
Extend release workflow to bump `jtanori/homebrew-secretweaver`: formula with checksums, bottle if feasible; manual fallback documented.

## Docs
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] Formula updates automatically on tag
- [ ] `brew install jtanori/secretweaver/secretweaver` verified

**FRD**: FR-DIST-2"""),
(M4, "kind:chore,area:ci", "OpenSSF Scorecard action",
"""## Scope
Add Scorecard workflow (branch protection, token permissions, pinned actions, signed releases); publish results; target >= 7/10.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Scorecard runs weekly and on push
- [ ] Badged README once score >= 7

**FRD**: FR-DEV-3"""),
(M4, "kind:chore,area:ci", "Codecov coverage reporting",
"""## Scope
cargo-llvm-cov + Codecov upload on CI; PR comments with coverage delta; gate at baseline (informational first).

## Docs
- docs/engineering/testing.md

## Acceptance criteria
- [ ] Coverage uploaded for main branch
- [ ] PR comment shows patch coverage

**FRD**: FR-DEV-3"""),
(M4, "kind:chore,area:docs", "Release notes automation (changelog → GitHub Release body)",
"""## Scope
Automate release-note generation from CHANGELOG.md [version] section and Conventional Commits (git-cliff or release-plz built-ins); document the policy for maintainers.

## Docs
- docs/engineering/development.md (Release Procedure)
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] Release notes match changelog content
- [ ] Manual override documented

**FRD**: FR-DIST-6"""),
(M4, "kind:chore,area:docs", "README demo (asciinema/GIF) + install one-liner verification",
"""## Scope
Record a 30s demo GIF (init → check → validate failing → fix → push); refresh README install instructions; verify each one-liner on a clean VM/container.

## Docs
- README.md
- docs/user/tutorials/getting-started.md

## Acceptance criteria
- [ ] Demo assets committed or hosted
- [ ] All README commands verified end-to-end

**FRD**: FR-DIST-6"""),
(M4, "kind:chore,area:ci", "Dependabot auto-merge policy for patch updates",
"""## Scope
Enable auto-merge for `patch` cargo/actions updates once CI green; weekly group already in dependabot.yml; document policy; disable for minor/major.

## Docs
- .github/dependabot.yml

## Acceptance criteria
- [ ] Auto-merge workflow committed
- [ ] Policy documented; exclusions listed

**FRD**: FR-DEV-3"""),
# ---------- M5 ----------
(M5, "kind:feature,area:cli", "`secretweaver explain` — offline AI-assisted explanations",
"""## Scope
RAG-lite/explanation UX: given a validation failure, produce a human explanation + fix suggestion from an offline knowledge base (no network by default; optional LLM endpoint behind a flag).

## Docs
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] Explains every ValidationIssue variant
- [ ] No network calls by default
- [ ] UX reviewed against real error output

**FRD**: FR-CLI-15"""),
(M5, "kind:feature,area:providers", "Out-of-tree provider SDK (trait stabilization)",
"""## Scope
Stabilize SecretProvider as a public SDK surface: semver guarantees, docs, an example out-of-tree crate (e.g. a toy provider) proving external implementation, conformance suite usable by third parties.

## Docs
- docs/engineering/trd.md
- docs/user/reference/providers.md

## Acceptance criteria
- [ ] `secretweaver-providers-conformance` crate published or documented
- [ ] Example provider compiles against the public API
- [ ] API review recorded

**FRD**: FR-PRV-1, FR-PRV-5"""),
(M5, "kind:feature,area:cli", "Library bindings exploration (Python / Node)",
"""## Scope
Feasibility spike: expose the library via PyO3 (Python) and/or neon (Node) — prove validate-from-Python works; decide go/no-go with a short design doc.

## Docs
- docs/engineering/decisions.md (new ADR if go)

## Acceptance criteria
- [ ] Design doc: 1–2 pages
- [ ] Working validate() demo in one language
- [ ] Decision recorded as ADR

**FRD**: FR-DEV-7"""),
(M5, "kind:chore,area:distribution", "1.0.0 decision gate",
"""## Scope
Decision checklist: CLI contract frozen (flags, exit codes, formats), schema `version: "1"` declared stable, MSRV policy, support window, publish-or-not to crates.io (ADR-0008 flip), signed releases in place. Output: proceed/abort + conditions.

## Docs
- docs/engineering/development.md
- docs/engineering/decisions.md
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] Checklist executed with evidence
- [ ] ADR-0008 updated/superseded
- [ ] 1.0.0 roadmap agreed

**FRD**: FR-DIST-6"""),
(M5, "kind:chore,area:security", "Signed releases (cosign + SLSA provenance + SBOM)",
"""## Scope
Sign release artifacts with cosign (keyless via GitHub OIDC); generate SBOM (syft) and attach; document verification in distribution.md; optionally SLSA L3 provenance via builder.

## Docs
- docs/engineering/security.md
- docs/engineering/distribution.md

## Acceptance criteria
- [ ] Artifacts signed; verification instructions committed
- [ ] SBOM attached to release
- [ ] Docs updated

**FRD**: FR-DIST-2"""),
(M5, "kind:chore,area:schema", "cargo-fuzz target for the schema parser",
"""## Scope
Stand up cargo-fuzz against serde_yaml parsing/validation; seed corpus from fixtures; run in CI weekly (short) and address any crashes.

## Docs
- docs/engineering/testing.md

## Acceptance criteria
- [ ] fuzz target builds and runs
- [ ] CI job defined (advisory)
- [ ] Corpus committed

**FRD**: FR-SCH-1"""),
]

def existing_titles():
    r = subprocess.run(["gh", "issue", "list", "--repo", REPO, "--state", "all",
                        "--limit", "300", "--json", "title"],
                       capture_output=True, text=True)
    if r.returncode != 0:
        print("warn: could not list existing issues (continuing):", r.stderr.strip())
        return set()
    return {i["title"] for i in json.loads(r.stdout or "[]")}

existing = existing_titles()
created = skipped = 0
failed = []
for milestone, labels, title, body in ISSUES:
    if title in existing:
        print("SKIP", title)
        skipped += 1
        continue
    args = ["issue", "create", "--repo", REPO,
            "--title", title, "--body", body.strip(),
            "--milestone", milestone]
    for l in [x.strip() for x in labels.split(",") if x.strip()]:
        args += ["--label", l]
    if DRY_RUN:
        print("DRY ", milestone, "|", title)
        continue
    r = subprocess.run(["gh"] + args, capture_output=True, text=True)
    if r.returncode == 0:
        created += 1
        print("OK   ", r.stdout.strip())
    else:
        failed.append(title)
        print("FAIL ", title)
        print(r.stderr.strip())
if failed:
    sys.exit(f"{len(failed)} issue(s) failed: {failed}")
print(f"Done. created={created} skipped={skipped}")
