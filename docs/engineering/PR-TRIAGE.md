# Pull request triage

Use the canonical [review and promotion procedure](review-and-promotion.md)
for authorization, branch updates, and merge decisions. This sequence is a
reporting aid, not permission to bypass those gates.

## CI-first sequence

1. Run `gh pr checks <number>` first. If any check fails, inspect its run with
   `gh run view <run-id> --log-failed`; address CI failures before review polish.
2. Inspect PR metadata with `gh pr view <number> --json title,state,mergeable,reviewDecision`.
3. Retrieve all review submissions and their bodies with paginated REST
   results, then enumerate every unresolved review thread with paginated
   GraphQL results. Review findings can exist in review bodies without inline
   threads; include outdated status and the first commenter/comment for threads.
   Treat any failed or incomplete pagination as unknown, not as zero findings.
4. Classify every human and bot finding into the three scope buckets below
   before action. Batch related accepted fixes, add regression tests for
   defects, then re-verify the latest head.
5. Before reporting merge readiness, confirm current head/base, latest checks,
   review state, unresolved blockers, mergeability, and required authorization.

Run `scripts/review/pr-triage.sh <number>` for the read-only report. It exits
zero even when GitHub reporting fails; inspect its output rather than treating
zero as a gate result.

## Finding classification

Classify every human and bot finding into one of three buckets before acting:

- **IN-SCOPE DEFECT** — correctness bug, panic risk, missing test, security flaw,
  missed acceptance criterion, or small idiomatic polish on touched lines with
  no behavior change. Fix in this PR; add a regression test and batch related
  fixes.
- **PR REGRESSION** — behavior that worked before this PR and broke in it. Fix
  in this PR and add a regression test, even if the correction touches files
  outside the original declared scope; record that boundary correction.
- **OUT-OF-SCOPE OR PRE-EXISTING** — new feature, speculative abstraction,
  unrelated refactor, pre-existing bug or unrelated hardening. Do not expand
  the PR; open or link a follow-up issue and defer it. If the finding is a
  **false positive** (it conflicts with borrow rules, architecture, constraints
  or evidence), reject it with concise file/line or compiler evidence.

## Disposition, rounds and shared infrastructure

Record the disposition of every finding in PR review replies: fixed, deferred
to a linked follow-up issue, or rejected with rationale. Do not silently chase
or ignore findings.

After **2 review/fix rounds**, pause and request a maintainer scope review
instead of continuing round-by-round hardening. After that point, fix only
in-scope defects or PR regressions; other findings need scope approval or a
follow-up issue.

Consolidate overlapping follow-ups into an existing or single follow-up issue
rather than fragmenting deferred work into duplicate vague issues.

Avoid touching shared infrastructure (schema parser/validation/migration and
compatibility fixtures, CLI contracts, provider protocol adapters, amendment
replacement paths, CI/release/sandbox-vendor machinery, etc.) unless the linked
issue explicitly requires it or the change is necessary for in-scope work or a
PR regression (including required documentation/changelog updates). Keep such
changes minimal, isolated and tested.

**CI green ≠ review approved ≠ no unresolved threads ≠ mergeable ≠ deploy-ready.**
Each is a distinct state; none implies the next. Deployment additionally follows
the separately authorized release procedure.
