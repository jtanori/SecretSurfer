# Agent instructions

Follow [the code review and promotion procedure](docs/engineering/review-and-promotion.md)
for every change. That document is the canonical checklist; this file is a
short operational reminder, not an enforcement mechanism.

- Read the issue and affected code; check overlapping PRs before starting.
- Declare the PR scope contract before coding: linked issue and acceptance
  criteria, in-scope files/areas, out-of-scope/deferred follow-ups, and
  verification. Compare changed files against it before each push; split
  unrelated work. Follow the scope discipline below and in
  [PR triage](docs/engineering/PR-TRIAGE.md).
- Before a ready PR and again before merge, fetch and integrate the latest base
  into the existing task branch; handle conflicts without overwriting others.
- Complete the author checklist and report actual checks, failures and N/A
  reasons. A draft is not a ready PR.
- A sandbox without a Rust toolchain or crates.io access can still build and
  test: `python3 scripts/agent-sandbox.py setup`, `crates`, then `ci`
  ([how and with what limits](docs/engineering/development.md#building-without-cratesio-agent-sandboxes)).
  Report its result as what it is: one unofficial toolchain, no rustdoc, not CI.
- Offline Rust setup also supports a dedicated `sandbox-vendor` Git branch.
  Run `bash scripts/bootstrap_rust_npm.sh` to set up the toolchain when
  available, verify the branch archive against both its SHA-256 and the exact
  `Cargo.lock` hash, and install a managed Cargo source replacement. The npm
  toolchain package is optional; when unavailable, the script uses the
  repository's `agent-sandbox.py` toolchain setup. `--vendor-only` skips
  toolchain setup; `--no-vendor` skips the archive. For isolated commands use
  `python3 scripts/agent-sandbox.py run -- cargo check --workspace --offline`
  or `python3 scripts/agent-sandbox.py ci` after provisioning. On a
  crates.io-enabled host, `bash scripts/update_sandbox_vendor.sh` publishes a
  fresh archive to the `sandbox-vendor` branch. GitHub Actions also updates it
  on main Cargo manifest/lockfile changes (`.github/workflows/sandbox-vendor.yml`).
  If `Cargo.lock` changes, the archive is intentionally rejected until the
  producer runs and publishes a matching archive; don't bypass the lock-hash
  check or describe stale vendor contents as current.
- Prefer a separate review agent; if unavailable, perform a fresh pass and
  explicitly disclose self-review. Record findings and a decision on the PR;
  never fabricate a review, approval or CI result.
- Merge only with authorization, a current review, resolved blockers and green
  applicable checks. No reviewer comment or docs-only classification bypasses
  CI. Follow post-merge verification and the separate release procedure.
  While GitHub Actions cannot start jobs, the procedure's temporary exception
  says which local evidence replaces the checks; it changes nothing else.
- On a GitHub permission failure, stop the affected operation and ask the
  operator to run the exact scoped command; verify its result before proceeding.
  Never expose secrets in code, logs, issues or review comments.
- Follow the higher-priority instructions of the environment, including any
  fixed branch, approval or tool restrictions, in addition to this file.

## Engineering Workflow

The canonical [review and promotion procedure](docs/engineering/review-and-promotion.md)
remains authoritative. This companion workflow adds engineering detail; where
steps differ, obey the canonical repo procedure and higher-priority environment
rules. Standard local setup uses rustup (see
[development setup](docs/engineering/development.md#installing-the-rust-toolchain));
restricted agent sandboxes can use either the existing `scripts/agent-sandbox.py`
flow or the `sandbox-vendor` bootstrap above.

### Phase 1 — Planning (before code changes)

Locate the issue/PR plan and relevant plan files; audit any existing plan step
by step rather than assuming it is correct. Each retained step must map to an
explicit acceptance criterion, avoid speculative traits/generics/configuration,
and minimize blast radius. State concrete existing primitives to reuse by
`path::to::Type`, type/signature and ownership/error-contract changes first,
target constraints (native; no wasm target currently), and a verification
command for every step. Do not design around `.unwrap()`.

Use this plan template (40 lines maximum):

```text
Goal:
Non-Goals:
Reuse inventory (actual paths/types):
Type & signature changes (ownership and Result/Option contracts):
Steps (each with verification command):
Plan-audit notes (removed steps and why, if auditing):
```

### Phase 2 — Execution

Implement in minimal verifiable increments and run each step's verification as
you go. Format only touched Rust files with the repo edition; do not reformat
unrelated files. In non-test code, do not add `.unwrap()`, `.expect()`,
`todo!()`, `unimplemented!()`, or `dbg!()`; propagate errors explicitly.
Avoid Cargo.lock, CI, and unrelated documentation changes unless required.

### Phase 3 — Adversarial self-review (before promotion)

Review the complete diff in skeptical-maintainer mode: remove out-of-scope lines;
ask whether each helper, trait, match arm, and clone can be deleted; inspect
ownership, visibility, and edge cases; run `scripts/review/check-diff.sh` and
the full repo verification suite. Use the checklist in
[ADVERSARIAL-REVIEW.md](docs/engineering/ADVERSARIAL-REVIEW.md). Report exactly
one verification status: `Verified`, `Implemented (unverified)`, `Failed`, or
`Blocked`, with truthful commands/results. Before commit/push/PR, follow the
canonical procedure's base integration, authorization, evidence, and review
gates. Do not push or create a PR without authorization where required.

### Phase 4 — PR / CI triage

Follow [PR triage](docs/engineering/PR-TRIAGE.md): CI first (`gh pr checks`,
then failed logs), apply the three-bucket scope classification, finding
disposition and two-round cap in the scope discipline below, batch coherent
fixes, and re-verify the latest head. Confirm green current checks and review
state; CI green is not equivalent to review approval, resolved threads,
mergeability, or deploy readiness.

## PR and review scope discipline

Every PR must stay bound to the acceptance criteria of its linked issue (see
`.github/PULL_REQUEST_TEMPLATE.md`).

- Before coding, read the linked issue's checkboxes and record the declared
  in-scope files/areas, out-of-scope/deferred items and verification in the PR
  body.
- Triage every human and bot review finding into one of three buckets:
  1. **In-scope defect** — fix in this PR.
  2. **PR regression** — fix in this PR.
  3. **Out-of-scope or pre-existing** — open or link a follow-up issue and
     defer it. Do not expand the PR to fix it here.
- After **2 review/fix rounds**, pause and do a maintainer scope review instead
  of continuing round-by-round hardening. Only in-scope defects or PR
  regressions are fixed after that point.
- Avoid touching shared infrastructure (schema parser/validation/migration and
  compatibility fixtures, CLI contracts, provider protocol adapters, amendment
  replacement paths, CI/release/sandbox-vendor machinery, etc.) unless the
  linked issue explicitly requires it or the change is necessary for in-scope
  work or a PR regression (including required documentation/changelog updates).
  When such a change is necessary, keep it minimal, isolated, and tested.
- Before each push, compare the changed files against the declared scope. If
  unrelated areas appeared, split them into a separate issue/PR.
- Keep one issue per PR; no opportunistic refactors or speculative hardening.
- In PR review replies, record the disposition of every finding (fixed,
  deferred to a linked follow-up issue, or rejected with rationale) rather than
  silently chasing or ignoring it.
- Consolidate overlapping follow-ups into an existing or single follow-up issue
  rather than fragmenting deferred work into duplicate vague issues.
