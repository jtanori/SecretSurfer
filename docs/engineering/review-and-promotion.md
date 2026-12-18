# Code review and promotion

This is the canonical workflow for humans and agents. `AGENTS.md` summarizes
agent duties, and the PR template collects evidence; neither enforces a gate.
Read [CONTRIBUTING](../../CONTRIBUTING.md), the relevant issue and ADRs, and
[SECURITY.md](../../SECURITY.md) as well. When environment instructions impose
stricter branch, authorization or tool rules, follow those too.

## States and responsibilities

Draft/in progress → author ready → PR filed → agent review → merge-ready →
merged → verified (or incident). A draft PR may be filed for early feedback,
but cannot be promoted as ready before the author gate. The author supplies
truthful evidence; the reviewer assesses the change; an authorized actor makes
the merge decision. Missing evidence, unknown/failing applicable checks or
unresolved blocking findings stop promotion. Mark each inapplicable checklist
item N/A with a reason rather than silently checking it. Record actual head and
base SHAs, test commands/results and CI links; never claim a check, comment or
review happened when it did not.

Prefer a separate review-agent pass, with fresh context and access to the issue
and diff. If unavailable, the coding agent makes a fresh review pass and labels
it **self-review**, not independent review. A second human or GitHub approving
review is not required by the current solo-maintainer process. A review comment
is not a GitHub approval or a security boundary. Escalate uncertainty or
sensitive decisions to the operator; do not substitute an assumption for a
missing decision.

## Parallel work and updating the base

Before work, inspect open PRs and changed paths, announce overlaps to their
authors/operator, and agree on order for shared files. Before filing a ready PR
and immediately before merge:

1. Check the current branch and worktree (`git status -sb`); preserve uncommitted
   work. Fetch the base (`git fetch origin main`) and record `git rev-parse HEAD`
   and `git rev-parse origin/main`. In a shallow checkout, fetch sufficient
   history before deciding whether the base is an ancestor.
2. If `git merge-base --is-ancestor origin/main HEAD` fails, merge `origin/main`
   into the **existing task branch** (`git merge origin/main`). Do not switch
   branches or force-push. Coordinate shared-file conflicts; inspect both sides,
   resolve deliberately and complete the merge. If unable to resolve safely,
   stop and ask. Never change another author's branch without agreement.
3. Inspect `git diff origin/main...HEAD` and the merge resolution; rerun relevant
   checks. Update evidence. Any new head or merge-base change invalidates the
   previous decision until the reviewer reassesses the current diff and relevant
   CI passes. If main advances again, repeat before merge. A verified server-side
   up-to-date rule or merge queue may eventually close the race; the current
   soft process cannot eliminate the final check-to-merge race.

## Gate A: author, before a ready PR

- [ ] Read the linked issue, criteria, relevant design/ADRs and affected callers.
      Declare the scope contract in the PR body: linked issue and acceptance
      criteria, in-scope files/areas, out-of-scope/deferred follow-ups, and
      verification. State plan, deviations and overlaps. Keep one issue per PR;
      split unrelated or unreasonably large work, or explain why it must remain
      together. Compare changed files with the declaration before each push.
- [ ] Review the entire diff and untracked files for mistakes, secrets, unrelated
      work and generated artifacts. Integrate the base as above.
- [ ] Check correctness, edge cases, failure handling, consistent architecture
      and names, readability, sensible reuse and DRY without forced abstractions.
      Consider concurrency, performance, resource usage and compatibility.
- [ ] Trace untrusted inputs and secret values: parsing, file paths/permissions,
      command execution, authentication/authorization, network boundaries,
      dependencies, CI permissions and logs/errors. Never put secret values in
      schema, output, fixtures, evidence or comments. Follow SECURITY.md for
      sensitive findings rather than posting secrets publicly.
- [ ] Add meaningful positive, negative and regression tests. Where relevant,
      check provider conformance, schema/public API and CLI output/exit-code
      contracts and MSRV. Provider PRs carry at least one CLI-level test that
      exercises the provider end-to-end through the binary (review 5933483080
      F8: the pull/push regressions of PR #97 would have been caught there).
      For code changes run at least `cargo fmt --all --
      --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`
      (plus targeted tests); record exact commands and outcomes. Report missing
      tools/network and failures; do not claim readiness on unknown required
      checks. CI still runs for documentation changes.
- [ ] Update user and engineering docs and `[Unreleased]` changelog as applicable,
      or give reasons for N/A. Identify migration, rollout and rollback risks.
      Meet the acceptance criteria or seek an explicit scope decision.

## Gate B: file the PR

Use the existing PR template and a Conventional Commit-style title. Fill in the
linked issue and closing keyword, issue acceptance criteria, declared in-scope
files/areas, out-of-scope/deferred items (with follow-up issue links),
verification and evidence, deviations, dependencies, N/A reasons,
risk/security/compatibility, rollback and reviewer guidance. Use a closing
keyword only when the whole linked issue is addressed. Record the head and base
SHAs and request a separate agent review where available. No PR filing or merge
authorization is implied by this document. `.github/workflows/pr-scope.yml`
mechanically checks this linked-issue closing keyword and the required
scope-contract headings; a failing check still blocks promotion even though
server-side branch protection is deferred.

## Gate C: reviewer

Read the issue, plan, PR description, full diff, affected callers and docs.
Perform a fresh pass rather than relying on author attestations:

- [ ] **Intent and coherence:** map each criterion to implementation and tests;
      verify scope, design, naming, documentation and changelog, and identify
      unexplained plan deviations or behavior inconsistencies.
- [ ] **Correctness:** examine edge and malformed inputs, ordering, concurrency,
      partial failure, retries, idempotence, recovery, error and exit behavior.
- [ ] **Tests:** inspect assertions and coverage of changed behavior, negative
      paths and regression risks; verify actual current CI and reported commands.
- [ ] **Quality and contracts:** assess readability, DRY without needless
      abstraction, Rust ownership, unsafe and panics, dependency/license impact,
      MSRV, public API, provider contract, CLI and schema compatibility.
- [ ] **Performance:** consider realistic hot paths, allocations, network calls,
      resource limits and scaling; ask for measurement when risk is material.
- [ ] **Security:** trace inputs and values across trust boundaries; inspect
      redaction, file permissions, shell injection, auth and least privilege,
      crypto, dependency provenance and CI/workflow permissions. Escalate
      sensitive findings appropriately; never disclose real secret values.

Post actionable findings as line-level PR review comments where possible, or a
summary for cross-cutting issues. Give severity, impact and a concrete remedy or
test; distinguish blockers from suggestions. Classify every human and bot
finding into one of three scope buckets before action:

1. **In-scope defect** — missing or broken acceptance criterion, correctness
   bug, panic risk, missing test or security flaw in the linked scope. Fix in
   this PR and add a regression test.
2. **PR regression** — behavior that worked before this PR and broke in it.
   Fix in this PR and add a regression test; update the declared scope if the
   fix touches files beyond the original list.
3. **Out-of-scope or pre-existing** — new feature, speculative abstraction,
   unrelated refactor, pre-existing bug or unrelated hardening. Do not expand
   the PR; open or link a follow-up issue and defer it, or reject a false
   positive with concise file/line or compiler evidence.

After **2 review/fix rounds**, pause and request a maintainer scope review
instead of continuing round-by-round hardening. After that point, fix only
in-scope defects or PR regressions; other findings need scope approval or a
follow-up issue. Record the disposition of every finding in review replies:
fixed, deferred to a linked follow-up issue, or rejected with rationale. Do not
silently chase or ignore findings. Consolidate overlapping follow-ups into one
existing or new issue rather than fragmenting deferred work.

Avoid touching shared infrastructure (schema parser/validation/migration and
compatibility fixtures, CLI contracts, provider protocol adapters, amendment
replacement paths, CI/release/sandbox-vendor machinery, etc.) unless the linked
issue explicitly requires it or the change is necessary for in-scope work or a
PR regression (including required documentation/changelog updates). Keep such
changes minimal, isolated and tested. The author fixes or explicitly negotiates
findings; the reviewer verifies fixes before resolving conversations. A failed
comment is not a posted comment. Re-review substantive changes and refresh the
decision after head/base changes.

Post a decision: `changes requested`, `blocked/needs information`, or
`mergeable subject to gates`, including reviewer identity/mode (separate agent
or self-review), reviewed head/base SHAs, check evidence and a classification:

- **build-required:** source, tests, Cargo manifests/lock, build scripts,
  workflows/actions/config, packaging, runtime/generated assets, or uncertainty.
- **docs-only candidate:** exclusively non-executable documentation; exclude
  executable examples, generated code and build inputs. Mixed/uncertain is build-required.

Classification is advisory. It neither starts nor skips a build or required
check. The current PR CI runs for both categories; `release` runs on pushes to
main regardless of category. Keep the existing baseline until an independently
validated optimization is approved. If one is proposed, test all event/path
cases and use an always-running, fail-closed aggregate: GitHub may treat skipped
jobs as successful, while filtered-out required workflows can remain pending.
See [GitHub's required-check guidance](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks).
A future merge queue requires `merge_group` triggers for required checks.

## Gate D: merge and verify

Immediately before merge, the authorized actor confirms the current base/head,
review decision and classification, resolved blockers, mergeability and all
applicable CI checks. Failed, missing, pending or stale evidence blocks merge.
Respect explicit authorization and the chosen merge method. If base/head changes,
repeat the update, relevant tests and review. Do not use a comment as a bypass.

After merge, verify PR state and merge SHA; monitor CI on the resulting `main`
commit, including `build-and-test`, fmt, clippy, audit, MSRV, doc, the
release-profile build/test and `main-guard`. Report links and pending/failing
results; only mark verified once applicable jobs pass. Confirm issue linkage,
closure, documentation/changelog and follow-ups. A merge is not a release or
production deployment: follow the separately authorized
[release procedure](development.md#release-procedure).

If `main` CI fails, a regression is found or promotion was incorrect, notify the
operator, pause dependent promotions, assess impact and propose a revert or
forward fix with validation and authorization. Verify recovery and record
follow-ups without revealing secrets. An emergency bypass is an operator-only,
exceptional decision with reason, scope, audit trail and follow-up; see the
existing hook/tripwire overrides in CONTRIBUTING. Never bypass silently.

### Temporary exception: GitHub Actions cannot start jobs

Decided by the maintainer on 2026-11-11, when a billing problem on the account
stopped every Actions job from starting. It applies only while that lasts.

- **Merge evidence.** The summary table of `scripts/ci-local.sh --strict`, with
  exit code 0, is accepted in place of the CI checks. Bring the checkout up to
  date first, with the commands that `scripts/ci-local.sh --help` prints for the
  branch; they differ for `main` and for a feature branch. The table must be
  for the head of the pull request, as a clean commit, and is posted on the
  pull request with the head and base SHAs.
- **What does not change.** Each merge still needs the maintainer's
  authorization, a current review and resolved blockers. The record on the
  pull request says that it was merged under this exception.
- **Afterwards.** CI must run on `main` and pass before v0.2.0 is tagged. Until
  it has, a merge made under this exception is not verified in the sense of
  Gate D.

In the agent sandbox `--strict` cannot pass (one unofficial toolchain, no
rustdoc, no cargo-audit), so the table comes from a developer machine. See
[the CI checks, locally](development.md#the-ci-checks-locally).

## Enforcement and permission failures

On the current private GitHub Free plan, server-side branch protection and
rulesets are deferred under [#7](https://github.com/jtanori/SecretSurfer/issues/7)
and [ADR-0011](decisions.md#adr-0011--branch-protection-deferred-on-private-free-tier-soft-guardrails--hard-pre-production-gate).
The local hook is opt-in/bypassable; `main-guard` detects after a push and
cannot prevent it. CI jobs can fail but do not themselves prevent a merge.
Before the first production release, enable and verify server-side protection
as ADR-0011 requires. `scripts/branch-protection.json` is a proposed future
configuration, not evidence of an active rule; reconcile its approval setting
with the policy and available reviewer accounts before enabling it.

If a GitHub PR, review, comment, settings or other operation fails with HTTP 403
or another permission error, stop that operation. Tell the operator the actual
error, intended action, repo and issue/PR number; provide an exact scoped `gh`
command and, for multiline text, a file or heredoc. Do not send credentials or
secret values. Ask for the result and verify it before advancing; never assert
success or work around permissions. Distinguish plan limitations from auth
failures. Review comments may need an operator to post them on the agent's behalf.

## Workflow exercise and evidence

Before treating a newly implemented process as verified, exercise it on a safe
non-production test PR or with an operator-approved tabletop. Record date,
participants, head/base SHAs, links or sanitized transcript, expected and actual
outcomes and unresolved gaps. A simulation is not proof of GitHub enforcement.
Cover: a blocking finding and fix/re-review; moving base and a conflict; stale
review/checks; code, documentation-only, mixed, configuration/workflow and
unknown-path classification; permission failure and operator handoff; and failed
post-merge CI and recovery. Check that existing PR CI is actually triggered for
all categories, including mixed changes, and that comments do not disable it.
Do not intentionally break `main` or expose a secret for the exercise. If an
actual GitHub scenario cannot be tested, mark it unverified and track follow-up.
