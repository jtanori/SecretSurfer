# #73 Release v0.2.0 "Environment Featured" — release plan

- **Status:** planned (2026-11-17). Binding inputs: issue #73 acceptance criteria, the **manual release procedure** in `docs/engineering/development.md` §Release Procedure (issue scope: "following the manual procedure"), ADR-0011/0011a (pre-production gate; `[direct-push-ok]` release pushes), and `plans/phase-2-completion.md` §6 (release gate + replay backlog).
- **Actions-unavailable contingency:** see [release-contingency-73.md](release-contingency-73.md). It prepares alternative evidence without replacing Actions; any release-gate substitution requires a specific reviewed amendment.
- **Baseline:** `main` at `303d0ce4`. `Cargo.toml` is **0.1.0**; `CHANGELOG.md` carries an `[Unreleased]` section; `Cargo.lock` is committed (release tags build `--locked`).
- **Scope:** one PR (`chore(release): prepare v0.2.0 (#73)`) with the version bump, docs-status updates and release notes; then the documented direct-push release sequence. Execute **after** #13, #8 and #74 are closed.

## 0. Gate (issue AC 1) — everything else closed

Phase 2 milestone issues: **#70** (PR #93), **#15** (PR #94), **#14** (PR #95), **#13**, **#8**, **#74** must all be closed, plus housekeeping closes for #15/#70 if not yet done. Copy-paste close commands live in the PR/merge records of each PR. The milestone gate is what makes this plan start.

## 1. Decision point — ADR-0011 pre-production hard gate

ADR-0011: "before the first production release, server-side branch protection on `main` MUST be enabled — make the repo public (free tier) or upgrade the account plan — using `scripts/branch-protection.json`." **The maintainer decides at the #73 PR which reading applies:**

- **Reading A (recommended): v0.2.0 is a pre-1.0 milestone release, not "the first production release."** v0.1.0 already shipped without protection; the hard gate binds the production/1.0 declaration. Record the stance in the release notes ("pre-1.0; branch-protection gate per ADR-0011 binds the first production release") and keep the soft guardrails (`main guard` tripwire, CONTRIBUTING.md).
- **Reading B: enable branch protection before tagging.** Maintainer makes the repo public (or upgrades), applies `scripts/branch-protection.json`, then tags.

Whichever is chosen is recorded in the #73 PR body and the release notes. The agent cannot change repo settings; Reading B is maintainer-only.

## 2. The PR — `chore(release): prepare v0.2.0 (#73)`

| File | Change |
|---|---|
| `Cargo.toml` | `version = "0.2.0"` (+ `Cargo.lock` package version, `cargo update -p secretweaver`-free: a `cargo build --locked`-clean bump) |
| `docs/engineering/development.md` | **Build requirements accuracy (issue AC 3):** replace the "OpenSSL dev headers — Phase 2 only" table row and the `OPENSSL_DIR` Windows notes with the real requirement — libsodium is compiled from the source bundled with `libsodium-sys` and needs a **C toolchain** (C compiler + `make`); remove the OpenSSL notes entirely. Adjust the sandbox caveat line that mentions libsodium (line ~312) to match. |
| `docs/user/reference/providers.md` | Status matrix: `vercel` row → ✅ (done by #13 if not earlier); ensure Shell, Vercel, GitHub Actions all read **shipped** with their Phase 2 notes |
| `README.md` | Phase 2 bullet (lines ~177-178): mark the three providers shipped; update the repo-layout comment mentioning ".env + GitHub Actions providers" to include Shell + Vercel |
| `docs/engineering/roadmap.md` | M2 rows: BF-007 (#8), BF-012 (#13), BF-013 (#14) marked **shipped**; M2 exit-criteria checklist annotated |
| `RELEASE_NOTES.md` | New file: release notes distilled from the `CHANGELOG` `[Unreleased]` content (used by `gh release create --notes-file`) |
| `CHANGELOG.md` | **Not cut here** — the `[Unreleased]` section stays populated; the cut happens in the release commit (§3 step 2), per the documented procedure |

PR body: the Gate-D evidence for the release preparation — maintainer `scripts/ci-local.sh --strict --release` (covers fmt, clippy, build, test, smoke, doc, MSRV 1.89, audit **and** the release-profile job) or the recorded billing exception + sandbox runs as development evidence.

## 3. Release sequence (the documented procedure, adapted; maintainer-executed)

### GO-4 risk acceptance (recorded 2026-11-19, maintainer M1)

> **Risk acceptance (accepted 2026-11-19; review 2027-03-01).** Server-side
> branch protection and required status checks are not enforced on `main`.
> Accepted by @jtanori for the v0.2.x line; the branch-protection payload
> (`scripts/branch-protection.json`) will be applied before the first
> production (1.0) release per ADR-0011. Review date: 2027-03-01 — at least
> three months after acceptance, or the 1.0 release decision, whichever
> comes first. Compensating controls: local pre-push hook, `main-guard` CI
> tripwire, SHA-pinned actions, required review on all PRs by policy.

Dates per the plan's two rules: acceptance is dated the day the maintainer
confirmed (2026-11-19); the review date (2027-03-01) is at least three
months after acceptance and postdates it. If 2027-03-01 passes without the
branch-protection payload applied or the acceptance re-decided, this
acceptance lapses.

```bash
# 0. PR merged; main green. Release profile verified (procedure step 1):
cargo build --release --locked && cargo test --release --locked

# 0a. Release-workflow provenance (M5 — BEFORE the release commit and tag;
#     the tag push runs this workflow, so confirm it first. If the gate
#     reports a byte-diff, regenerate and re-commit before tagging):
REQUIRE_DIST=1 bash scripts/tests/release-workflow-gate-test.sh
cargo dist plan   # paste the output on #73 as SW-08 evidence

# 1. Replay the billing-blocked backlog (plans/phase-2-completion.md §6 replay cmd)
#    for every queued run; required checks green on main BEFORE tagging.

# 2. Release commit (procedure step 2) — DIRECT PUSH to main with the ADR-0011a marker:
#    CHANGELOG.md: move [Unreleased] notes into "## [0.2.0] - YYYY-MM-DD", leave
#    [Unreleased] with empty section stubs.
git commit -am "chore(release): 0.2.0 [direct-push-ok]"
git push origin main        # the marker lets the main-guard tripwire accept this push

# 3. Tag (procedure step 3) — only on CI-green main:
git tag -a v0.2.0 -m "SecretWeaver v0.2.0" && git push origin v0.2.0

# 4. GitHub Release (procedure step 4):
gh release create v0.2.0 --notes-file RELEASE_NOTES.md

# 5. Procedure step 6 — verify fresh: clone to a clean dir, cargo build --locked,
#    smoke-test against examples/; record the result on #73.
```

Who runs what: the **maintainer** executes steps 2–4 (direct push + tag + release — housekeeping class; the agent's token should not direct-push to `main` or move release tags without explicit per-action instruction). The agent prepares the branch/PR (§2), the exact changelog cut text, and the replay/verify commands, and records results.

## 4. Acceptance criteria map

| AC | Covered by |
|---|---|
| Every other Phase 2 milestone issue closed | §0 |
| `Cargo.toml` 0.2.0; build/test + fmt, clippy, audit, MSRV, doc, release profile green for the release commit | §2 (bump), §3 steps 0–3 (green before tag), Gate D evidence |
| Build requirements accurate: libsodium bundled + C toolchain; OpenSSL notes removed | §2 (`development.md` row) |
| Status matrix, README, roadmap show Shell, Vercel, GitHub Actions shipped | §2 |
| `v0.2.0` tagged on green `main`, published as a GitHub Release | §3 steps 3–4 |

## 5. Verification checklist (recorded on #73)

- [ ] `python3 scripts/agent-sandbox.py ci` or full sandbox suite green at the PR head (development evidence)
- [ ] `scripts/ci-local.sh --strict --release` green (merge evidence, Gate D)
- [ ] Blocked-run backlog replayed; required checks green on `main` at the release commit
- [ ] `cargo build --release --locked` + `cargo test --release --locked` (procedure step 1)
- [ ] Fresh-clone smoke test against `examples/` (procedure step 6)
- [ ] GitGuardian scan of the release commit clean
- [ ] Decision §1 recorded in the PR body + release notes

## 6. Risks

- **Tagging on unverified `main`** — the plan refuses it: step 3 requires green checks on the release commit; the backlog replay is not optional.
- **`[direct-push-ok]` misuse** — the marker appears only in the one release commit title, exactly as ADR-0011a documents; no other direct pushes.
- **Release-notes drift** — `RELEASE_NOTES.md` is generated from the changelog content **before** the cut and re-checked against it at step 4.
- **V0.2.0 as "production"** — resolved by the maintainer at §1; the plan does not assume.
