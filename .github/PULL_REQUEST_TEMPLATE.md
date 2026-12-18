<!-- Use a Conventional Commit title: feat:, fix:, docs:, chore:, test:, ci:, etc. -->

Closes #

## What and why

<!-- Summarize the change and link dependencies, overlapping PRs and deviations. Use a closing keyword above only if all linked issue criteria are met. -->

## Issue acceptance criteria

<!-- Copy the linked issue's acceptance criteria / checkboxes here and map them to the changes and tests. -->

- [ ]

## In scope

<!-- List the files/areas this PR is expected to change and why. Compare changed files against this list before each push; split unrelated work out. -->

-

## Out of scope / deferred

<!-- List known exclusions or review findings moved to follow-up issues. Link each follow-up issue. -->

-

## Verification

<!-- List exact commands, results and CI links. Explain unrun checks and N/A items. -->

## Risk and promotion

<!-- Security, compatibility and performance impact; rollout/rollback; reviewer guidance. -->
<!-- Recommend build-required or docs-only candidate and explain why; this does not skip CI. -->

## Scope rule

If a fix or review finding falls outside the declared scope, either update the linked issue/scope before working on it or move it to a follow-up issue. Do not expand this PR into unrelated hardening, pre-existing machinery or opportunistic refactors.

## Author readiness

- [ ] I completed the author checklist in [review and promotion](https://github.com/jtanori/SecretSurfer/blob/main/docs/engineering/review-and-promotion.md), or described exceptions and sought a scope decision.
- [ ] I checked the latest base, integrated it if needed, and inspected the full diff.
- [ ] Tests, documentation and the Unreleased changelog are updated where applicable; N/A reasons are above.
- [ ] No secret values are included in the diff, evidence or PR description. If one was pushed, a follow-up commit does not remove it: revoke it and follow [SECURITY.md](https://github.com/jtanori/SecretSurfer/blob/main/SECURITY.md#if-a-secret-value-was-exposed).

<!-- Record head/base SHAs and request a separate review-agent pass where available. -->
