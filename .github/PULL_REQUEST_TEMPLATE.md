<!-- Use a Conventional Commit title: feat:, fix:, docs:, chore:, test:, ci:, etc. -->
## What and why

<!-- Link the issue; use a closing keyword only if all its criteria are met. -->

## Scope and acceptance criteria

<!-- Map issue criteria to changes; include dependencies, overlapping PRs and deviations. -->

## Validation and evidence

<!-- List exact commands, results and CI links. Explain unrun checks and N/A items. -->

## Risk and promotion

<!-- Security, compatibility and performance impact; rollout/rollback; reviewer guidance. -->
<!-- Recommend build-required or docs-only candidate and explain why; this does not skip CI. -->

## Author readiness

- [ ] I completed the author checklist in [review and promotion](https://github.com/jtanori/SecretSurfer/blob/main/docs/engineering/review-and-promotion.md), or described exceptions and sought a scope decision.
- [ ] I checked the latest base, integrated it if needed, and inspected the full diff.
- [ ] Tests, documentation and the Unreleased changelog are updated where applicable; N/A reasons are above.
- [ ] No secret values are included in the diff, evidence or PR description. If one was pushed, a follow-up commit does not remove it: revoke it and follow [SECURITY.md](https://github.com/jtanori/SecretSurfer/blob/main/SECURITY.md#if-a-secret-value-was-exposed).

<!-- Record head/base SHAs and request a separate review-agent pass where available. -->
