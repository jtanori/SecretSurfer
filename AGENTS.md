# Agent instructions

Follow [the code review and promotion procedure](docs/engineering/review-and-promotion.md)
for every change. That document is the canonical checklist; this file is a
short operational reminder, not an enforcement mechanism.

- Read the issue and affected code; check overlapping PRs before starting.
- Before a ready PR and again before merge, fetch and integrate the latest base
  into the existing task branch; handle conflicts without overwriting others.
- Complete the author checklist and report actual checks, failures and N/A
  reasons. A draft is not a ready PR.
- A sandbox without a Rust toolchain or crates.io access can still build and
  test: `python3 scripts/agent-sandbox.py setup`, `crates`, then `ci`
  ([how and with what limits](docs/engineering/development.md#building-without-cratesio-agent-sandboxes)).
  Report its result as what it is: one unofficial toolchain, no rustdoc, not CI.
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
  fixed branch, approval or tool restrictions, in addition to this procedure.

## Engineering Workflow

The canonical [review and promotion procedure](docs/engineering/review-and-promotion.md)
remains authoritative. This companion workflow adds engineering detail; where
steps differ, obey the canonical repo procedure and higher-priority environment
rules. Standard local setup uses rustup (see
[development setup](docs/engineering/development.md#installing-the-rust-toolchain));
restricted agent sandboxes use the existing `scripts/agent-sandbox.py` flow
rather than a second toolchain bootstrap.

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
then failed logs), classify every finding as IN-SCOPE DEFECT, IN-SCOPE POLISH,
OUT-OF-SCOPE EXPANSION, or FALSE POSITIVE before acting, batch coherent fixes,
and re-verify the latest head. Confirm green current checks and review state;
CI green is not equivalent to review approval, resolved threads, mergeability,
or deploy readiness.
