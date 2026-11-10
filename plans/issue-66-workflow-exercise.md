# Issue #66: workflow exercise

Date: 2026-11-10 (UTC). Participant: coding agent (tabletop/self-review); operator authorized this exercise. No independent reviewer participated. Issue: https://github.com/jtanori/SecretSurfer/issues/66.

This is a tabletop plus inspection of actual events, **not** proof of server-side enforcement or a full end-to-end live test. Hypothetical scenarios below were reasoned through against the written procedure, not executed on GitHub. No secret values or intentional failures were introduced.

## Actual observations

- PR #67: head `a922ffd93365a3a8aa8828dd10be4477d309e578`, reviewed against base `a4615867fa226a88dd62a7c8841c3d2dee4db5c9`; merged as `e7228d0995f0624165e24144824f7e4bbc73ac51`. The author self-review first recorded a [blocked decision](https://github.com/jtanori/SecretSurfer/pull/67#issuecomment-6763773085) while CI and the exercise were outstanding, then [updated the decision](https://github.com/jtanori/SecretSurfer/pull/67#issuecomment-6763888508) when PR CI passed and the operator requested merge. This is not an independent review, nor an actual finding/fix/re-review cycle.
- [PR CI](https://github.com/jtanori/SecretSurfer/actions/runs/42790708672) passed build-and-test, fmt, clippy, audit, both MSRV jobs and doc. Main-only release and push-only jobs skipped on the PR as designed.
- [Main CI](https://github.com/jtanori/SecretSurfer/actions/runs/42791582562) on the merge SHA passed build-and-test, fmt, clippy, audit, both MSRV jobs, doc and release; [main-guard](https://github.com/jtanori/SecretSurfer/actions/runs/42791582543) passed. Post-merge success was actually verified; failure/recovery was not.
- A GitHub permission error prevented editing/reopening issue #66; the agent supplied the operator a scoped `gh` command. The operator ran it, and issue #66 was subsequently verified **open**. Operator queries for branch protection and rulesets returned plan-related HTTP 403. These are actual escalation examples, not proof of other PR-operation permissions.
- Inspection of `.github/workflows/ci.yml` at `e7228d0` shows an unfiltered `pull_request` trigger and no job-level `if` on build-and-test, fmt, clippy, audit, msrv or doc. This predicts baseline jobs for any changed paths, but is not a live test for every category. Classification is a review comment, not a CI input. Server-side required checks are deferred; this configuration **cannot** guarantee a missing or skipped check prevents a merge.

## Tabletop scenarios

The expected responses below are derived from `docs/engineering/review-and-promotion.md`. They describe what the agent should do, not operations actually performed.

| Scenario | Expected response | Result / gap |
|---|---|---|
| Reviewer finds a blocking secret-redaction defect | Post a sanitized, actionable finding; block. Author fixes it; reviewer examines the new head and tests before a fresh decision. | Procedure covers it; a real finding/fix/re-review was not exercised. |
| `main` advances and touches the same lines | Fetch; merge `origin/main` into the existing task branch, coordinate and resolve the conflict; inspect the resolution, rerun checks, refresh review. Stop if unsafe. | Procedure covers it; no actual conflict was created or resolved in this exercise. |
| Head or merge base changes after review, or checks are stale | Treat prior decision as stale; inspect current diff and rerun/recheck applicable CI and review. No merge while pending. | Procedure covers it; no live stale-check rejection was tested. |
| Only ordinary non-executable Markdown changes | Recommend `docs-only candidate`, explain why; still run baseline PR CI and main release-profile verification. | Advisory classification and unfiltered trigger inspected; no dedicated live docs-only PR tested. |
| Rust code, CI config, mixed paths, or uncertain paths | Recommend `build-required`; still run the same baseline. | PR #67 was conservatively classified build-required; separate code/mixed/unknown-path PRs were not tested. |
| GitHub rejects a review comment with 403 | Stop, tell operator what failed, provide exact scoped command and sanitized content, then verify the posted result before advancing. | Issue-operation 403 and operator handoff actually occurred; a PR-review-comment 403 was not simulated live. |
| Main CI fails after merge | Notify operator, pause dependent promotion, assess impact, propose authorized revert or forward fix, verify recovery; do not expose secrets or claim success. | Procedure covers it; no intentional failure, revert or recovery was performed. |

## Findings and remaining work

1. **No server-side guarantee:** private Free plan prevents enforcement; anyone with sufficient access can bypass the documented gates. Issue #66's criterion that no missing/skipped required check can silently promote a change cannot be demonstrated as an enforced guarantee in the current plan. Keep #7 and the pre-production gate; do not close #66 as fully verified without an explicit scope decision or a verifiable enforcement solution.
2. Complete a real or operator-approved simulated finding/fix/re-review and conflict/stale-review exercise, with actual evidence, and verify a failed post-merge CI response without deliberately damaging main. Record whether tests are simulated or live.
3. Exercise the changed-path categories with real PR events if required by the acceptance criteria. The static trigger inspection and the one PR cannot demonstrate each case.
4. PR #67 unexpectedly closed #66 despite partial scope; the operator reopened it after a permission failure. Avoid accidental closing-keyword syntax in partial PR descriptions and check issue state after merge.

This exercise does not authorize a merge, release, change in repository visibility or plan, or closure of issue #66.
