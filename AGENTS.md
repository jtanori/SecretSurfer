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
