# Roadmap & Backlog Traceability

**Status as of 2026-11-08.** Phase 1 code is written but has never been
built — see PR #1 and [development.md](development.md). The backlog lives on
GitHub as milestones M1–M5 with issues BF-001…BF-062. The bootstrap batch was
created in backlog order, so its GitHub numbers follow the order below
(#2…#53); an issue filed later keeps the GitHub number it was given, so its BF
number sits outside that run — BF-062 is #63, filed 2026-11-10.

> **Backlog state**: milestones M1–M5 and labels `area:*`/`kind:*` exist on
> GitHub; 52 issues were created 2026-11-08 (#2…#53) and one more, BF-062
> (#63), was added 2026-11-10 — 53 in total. The ordered, idempotent
> bootstrap remains at
> [`scripts/create-backlog.py`](../../scripts/create-backlog.py).
> Note: GitHub issue #7 (BF-006) keeps its original title — this session's
> token cannot edit issues; BF-006/#7's scope was superseded by ADR-0011
> (see FR-DEV-2). An operator with `issues: write` may rename it to:
> `main guardrails: hook + main-guard tripwire; branch protection on plan/visibility upgrade (hard gate pre-production)`

## Phase Overview

| Phase | Milestone | Target | Delivers |
|---|---|---|---|
| 1 | M1 — Build, CI & v0.1.0 | v0.1.0 | First verified build, green CI, lockfile, release; soft guardrails on `main` (server-side protection is plan-gated, hard gate before first production release) |
| 2 | M2 — Environments & Providers | v0.2.0 | GitHub Actions/AWS/Vault/Vercel/Shell providers, stage inheritance in CLI, distribution automation |
| 3 | M3 — Security & Compliance | v0.3.0 | Scanner-enforced `--strict`, rotation, policies, pre-commit, audit log |
| 4 | M4 — Distribution & Ecosystem | v1.0.0 candidate | Docs site, brew/scoop/winget, Scorecard, coverage |
| 5 | M5 — Exploratory | — | AI assistant, provider SDK, bindings, 1.0.0 gate, signed releases |

## Milestones & Backlog

Legend — FRD trace IDs refer to [frd.md](frd.md). Order = creation order = BF number.

### M1 — Phase 1: Build, CI & v0.1.0
*Exit criteria: clean `cargo build`/`cargo test` green on CI for a fresh clone; `Cargo.lock` committed; fmt/clippy/audit/MSRV/doc gates required; `main` protected by soft guardrails (local hook + `main-guard` CI tripwire) with server-side protection as a hard gate before the first production release (ADR-0011); Dependabot alerts enabled; v0.1.0 tagged and released.*

| # | Issue | Labels | FRD |
|---|---|---|---|
| BF-001 (#2) | [P0] Verify the first clean build and fix defects | kind:chore, area:ci | FR-DIST-1, FR-DEV-1 |
| BF-002 (#3) | Commit Cargo.lock after the verified build | kind:chore, area:ci | FR-DIST-1 |
| BF-003 (#4) | Merge PR #1, cut v0.1.0 (tag, changelog, GitHub Release) | kind:chore, area:distribution | FR-DIST-6 |
| BF-004 (#5) | Flip fmt/clippy CI gates from advisory to required | kind:chore, area:ci | FR-DEV-1 |
| BF-005 (#6) | Flip audit/MSRV/rustdoc CI gates from advisory to required | kind:chore, area:ci | FR-DEV-3 |
| BF-006 (#7) | main guardrails: pre-push hook + main-guard CI tripwire; Dependabot alerts; server-side branch protection documented as a hard gate before the first production release (ADR-0011) | kind:chore, area:ci | FR-DEV-2 |

### M2 — Phase 2: Environments & Providers (v0.2.0)
*Exit criteria: at least three non-env providers shipped and tested (GitHub Actions, AWS Secrets Manager, Vault); `inherits_from` enforced by the CLI; `provider_options` works; v0.2.0 released with npm + cargo-dist artifacts + Docker image.*

| # | Issue | Labels | FRD |
|---|---|---|---|
| BF-007 (#8) | GitHub Actions provider — **shipped** | kind:feature, area:providers | FR-PRV-4, FR-PRV-1 |
| BF-008 (#9) | provider_options: scope and key_name overrides — **shipped** (parse/validate/`info`/helpers + GHA consumer) | kind:feature, area:providers | FR-PRV-6 |
| BF-009 (#10) | Wire stage inheritance (inherits_from) into CLI — **shipped** | kind:feature, area:schema | FR-SCH-6 |
| BF-010 (#11) | AWS Secrets Manager provider | kind:feature, area:providers | FR-PRV-5, FR-PRV-1 |
| BF-011 (#12) | HashiCorp Vault provider (token, AppRole, Kubernetes) | kind:feature, area:providers | FR-PRV-5, FR-PRV-1 |
| BF-012 (#13) | Vercel provider | kind:feature, area:providers | FR-PRV-5, FR-PRV-1 |
| BF-013 (#14) | Shell provider (escape hatch) | kind:feature, area:providers | FR-PRV-5, FR-PRV-1 |
| BF-014 (#15) | Multi-provider orchestration per stage | kind:feature, area:providers | FR-PRV-7 |
| BF-015 (#16) | Diff expansion: created/updated/unchanged | kind:feature, area:cli | FR-CLI-14 |
| BF-016 (#17) | env_file provider hardening (export/comments/multiline) — **shipped** | kind:feature, area:providers | FR-PRV-8, FR-PRV-2 |
| BF-017 (#18) | `secretweaver doctor` — environment diagnostics | kind:feature, area:cli | FR-CLI-13 |
| BF-018 (#19) | npm wrapper package @secretweaver/cli | kind:feature, area:distribution | FR-DIST-3 |
| BF-019 (#20) | cargo-dist: plan, artifacts, installers | kind:chore, area:distribution | FR-DIST-2 |
| BF-020 (#21) | Docker image (distroless, GHCR) | kind:feature, area:distribution | FR-DIST-4 |
| BF-021 (#22) | Composite GitHub Action for PR validation | kind:feature, area:distribution | FR-DIST-5 |
| BF-022 (#23) | release-plz: automated release PRs | kind:chore, area:distribution | FR-DIST-7 |
| BF-023 (#24) | Decision: deny_unknown_fields for schema strictness — **shipped** (hard error via YAML walk, ADR-0012) | kind:chore, area:schema | FR-SCH-1 |
| BF-024 (#25) | Shell completions for bash/zsh/fish/pwsh | kind:chore, area:cli | FR-CLI-16 (was FR-CLI-11) |
| BF-025 (#26) | CI speed: cargo caching (rust-cache) | kind:chore, area:ci | FR-DEV-1 |
| BF-026 (#27) | Property-based tests (graph, evaluator, env round-trip) | kind:chore, area:schema | FR-VAL-6, FR-PRV-2 |
| BF-027 (#28) | rustfmt.toml + documented formatting policy | kind:chore, area:ci | FR-DEV-1 |
| BF-028 (#29) | cargo audit exceptions policy | kind:chore, area:ci | FR-DEV-3 |

### M3 — Phase 3: Security & Compliance (v0.3.0)
*Exit criteria: `validate --strict` enforces the scanner with policy-configurable thresholds; rotation + audit log opt-in shipped; `secretweaver scan` documented; CI secret-scan job in place; pre-commit hook published.*

| # | Issue | Labels | FRD |
|---|---|---|---|
| BF-029 (#30) | Wire heuristic scanner into `validate --strict` | kind:feature, area:security | FR-SEC-4, FR-SEC-3 |
| BF-030 (#31) | Rotation tracking (rotate_every_days + state file) | kind:feature, area:security | FR-SEC-5 |
| BF-031 (#32) | Policies enforcement (.secretweaver/policies.yaml) | kind:feature, area:security | FR-SEC-6 |
| BF-032 (#33) | Pre-commit hook integration | kind:feature, area:security | FR-SEC-7 |
| BF-033 (#34) | Audit log for push/pull/delete (opt-in) | kind:feature, area:security | FR-SEC-8 |
| BF-034 (#35) | Schema-aware secret-scan CI job | kind:feature, area:ci | FR-SEC-3, FR-SEC-4 |
| BF-035 (#36) | `secretweaver scan` standalone command | kind:feature, area:security | FR-SEC-9 |
| BF-036 (#37) | Production safety rules pack (test keys/localhost) | kind:feature, area:security | FR-SEC-10 |
| BF-037 (#38) | Security response tabletop exercise — **shipped** (agent-run drill, notes and runbook in [security-response.md](security-response.md); timed walk-through by the maintainer pending) | kind:chore, area:security | SECURITY.md (process) |
| BF-062 (#63) | Run the security-response drill in CI (guard the runbook's assumptions) | kind:chore, area:ci | FR-DEV-1 (CI) |

### M4 — Distribution & Ecosystem (v1.0.0 candidate)
*Exit criteria: public docs site live (mdBook + Pages); install paths on brew, scoop, winget, npm, Docker, GHA; OpenSSF Scorecard ≥ 7; coverage reporting; release-notes automation.*

| # | Issue | Labels | FRD |
|---|---|---|---|
| BF-038 (#39) | mdBook documentation site + GitHub Pages | kind:chore, area:docs | FR-DEV-5 |
| BF-039 (#40) | Scoop and winget manifests | kind:feature, area:distribution | FR-DIST-2 |
| BF-040 (#41) | CI examples: GitLab CI and Bitbucket Pipelines | kind:chore, area:docs | FR-DIST-8 |
| BF-041 (#42) | Homebrew tap automation on release | kind:chore, area:distribution | FR-DIST-2 |
| BF-042 (#43) | OpenSSF Scorecard action | kind:chore, area:ci | FR-DEV-3 |
| BF-043 (#44) | Codecov coverage reporting | kind:chore, area:ci | FR-DEV-3 |
| BF-044 (#45) | Release notes automation (changelog → release body) | kind:chore, area:docs | FR-DIST-6 |
| BF-045 (#46) | README demo (asciinema/GIF) + install one-liner verification | kind:chore, area:docs | FR-DIST-6 |
| BF-046 (#47) | Dependabot auto-merge policy for patch updates | kind:chore, area:ci | FR-DEV-3 |

### M5 — Exploratory
*Exit criteria: each spike ends in a written decision (go/no-go) recorded in `decisions.md`; no code lands without the ADR.*

| # | Issue | Labels | FRD |
|---|---|---|---|
| BF-047 (#48) | `secretweaver explain` — offline AI-assisted explanations | kind:feature, area:cli | FR-CLI-15 |
| BF-048 (#49) | Out-of-tree provider SDK (trait stabilization) | kind:feature, area:providers | FR-PRV-1, FR-PRV-5 |
| BF-049 (#50) | Library bindings exploration (Python / Node) | kind:feature, area:cli | FR-DEV-7 |
| BF-050 (#51) | 1.0.0 decision gate | kind:chore, area:distribution | FR-DIST-6 |
| BF-051 (#52) | Signed releases (cosign + SLSA provenance + SBOM) | kind:chore, area:security | FR-DIST-2 |
| BF-052 (#53) | cargo-fuzz target for the schema parser | kind:chore, area:schema | FR-SCH-1 |

## Verification Matrix

- **Every FRD requirement → ≥1 issue or "shipped in Phase 1"** — Phase 1
  shipped FR-SCH-1..5, FR-VAL-1..6, FR-CLI-1..12, FR-PRV-1..3, FR-DIST-1,
  FR-DEV-1/4; everything else traces as shown above. FR-SEC-1/2 are design
  properties (verified by inspection, never "done-done").
- **Every milestone exit criterion → issues** — shown inline above.
- **Counts**: M1 6 · M2 22 · M3 10 · M4 9 · M5 6 = **53 issues**.
- **Shipped (Phase 1)**: see [frd.md](frd.md) Phase-1 rows; acceptance
  evidence pending CI (M1).
- **Gap rule**: if you spot an orphan requirement or milestone gap, open an
  issue (kind:chore) and update this file in the same PR.

## Traceability Chain

`secretweaver.yaml (schema, FR-SCH)` → check/validate (FR-VAL) → CLI
(FR-CLI) → providers (FR-PRV) → security (FR-SEC) → releases (FR-DIST) →
process (FR-DEV) — every arrow is an FRD section; every open item is an
issue above; every release is tagged on green `main`.
