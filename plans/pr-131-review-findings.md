# Plan: address PR #131 review findings

## Goal
Resolve applicable CodeRabbit findings from review `CHANGES_REQUESTED` on `399f45e`; revalidate against current head `efe41dd` and preserve repo policy.

## Non-Goals
No unrelated redesign, CI trigger deduplication, speculative scanner framework, or changes to review decisions. Do not treat the old review as a fresh review of later commits.

## Reuse inventory
- `scripts/review/check-diff.sh`: existing path filters, finding formats, exit codes, and branch diff base.
- `scripts/review/pr-triage.sh`: existing gh metadata/check reporting and `python3` JSON processing.
- `docs/engineering/review-and-promotion.md`: canonical release/verification gates and review roles.
- `.github/workflows/ci.yml`: global stable selection; root `rust-toolchain.toml` pins `1.97.0`.

## Type & signature changes
No Rust types or APIs. Shell-script interfaces remain unchanged. CI release-profile commands will explicitly use pinned `1.97.0`; MSRV overrides remain per-step.

## Steps
1. Restore pinned release-profile evidence: explicitly select `1.97.0` for the CI release job's cargo build/test commands (not stable). Verify workflow YAML and check active toolchain selection in that job.
2. Make scanner cover worktree state: document/implement scanning of committed branch diff plus staged and unstaged additions; ensure its final command-status reflects all scan inputs. Verify with temporary staged, unstaged, and committed violations and a failing diff producer.
3. Harden scanner patch parsing: detect conflict markers before Rust test/path exclusions; obtain filenames without relying on Git-quoted patch headers; determine `#[cfg(test)]` scope from the complete file at the scanned revision. Verify test/example conflict markers, Unicode path, existing test module additions, and production code after a test module.
4. Complete PR triage evidence: paginate GraphQL review threads and REST review bodies; report unresolved counts across all pages and include review-body findings. Verify query/JSON parsing with multi-page fixtures and run against PR #131.
5. Update `PR-TRIAGE.md` to require review-body retrieval and explain completeness/errors. Run shell syntax checks, scanner regression tests, YAML parse, relevant scripts, and review the complete diff; rerun CI on the final head.
6. CI follow-up found a flaky shell-provider test: a child exiting nonzero can close stdin before the concurrent writer, making `BrokenPipe` mask the exit code. Preserve nonzero exit as the primary error, while retaining stdin-write errors for successful exits. Verify with the existing `failing_pull_means_absent_and_failing_push_reports_exit_code` and early-stdin-close regression tests in CI.
7. Current review follow-up on `9b1f8fb`: when a nonzero child exit coincides with failed secret delivery, suppress child stderr and preserve the exit code; add a partial-secret regression. Harden the scanner with literal pathspecs, candidate-first checks and one source-scope pass per file, hunk-aware `+++` handling, and explicit unreadable-file failure. Verify each with focused fixtures.

## Plan-audit notes
All seven inline comments and the release-profile architecture finding are represented. The four scanner comments are consolidated into one implementation step plus targeted tests; review-body and thread pagination are separate report requirements. Follow-up findings from the fresh review on `9b1f8fb` were verified as in-scope: one security leak on the shell failure path and four scanner correctness/performance issues. No speculative abstraction or out-of-scope expansion is planned.
