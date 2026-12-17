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
4. Classify every human and bot finding before action. Batch related accepted
   fixes, add regression tests for defects, then re-verify the latest head.
5. Before reporting merge readiness, confirm current head/base, latest checks,
   review state, unresolved blockers, mergeability, and required authorization.

Run `scripts/review/pr-triage.sh <number>` for the read-only report. It exits
zero even when GitHub reporting fails; inspect its output rather than treating
zero as a gate result.

## Finding classification

- **IN-SCOPE DEFECT** — correctness bug, panic risk, missing test, security flaw,
  or missed acceptance criterion. Fix and add a regression test.
- **IN-SCOPE POLISH** — idiomatic cleanup on touched lines, under five minutes,
  with no behavior change. Apply when it remains within scope.
- **OUT-OF-SCOPE EXPANSION** — new feature, speculative abstraction, or unrelated
  refactor. Do not implement; reply with reference to the PR's Non-Goals.
- **FALSE POSITIVE** — finding conflicts with actual borrow rules, architecture,
  or constraints. Do not implement; reply with concise file/line or compiler evidence.

**CI green ≠ review approved ≠ no unresolved threads ≠ mergeable ≠ deploy-ready.**
Each is a distinct state; none implies the next. Deployment additionally follows
the separately authorized release procedure.
