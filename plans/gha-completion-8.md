# #8 GitHub Actions provider — completion plan

- **Status:** planned (2026-11-17). Binding inputs: issue #8 acceptance criteria and `plans/phase-2-completion.md` §4 row 5. This issue is mostly **verification**: the provider shipped in PR #60 and was hardened in PR #62; Phase 2 finishes it under the capability contract and the orchestrator, then verifies it against a real repository.
- **Baseline:** `main` at `303d0ce4`. Suite 253/253.
- **Scope:** one PR (`test(providers): github actions provider verified under the orchestrator (#8)` or `chore(providers): …` depending on how much code the verification turns out to need) + one maintainer-run live push + docs (providers.md, trd.md §6A).

## 1. Verified facts (anchors at baseline)

| Fact | Anchor |
|---|---|
| `capabilities()` **already implemented**: `can_read_values: false, can_list_keys: true, can_delete: true, supports_scoping: true`; `values_readable()` is gone since #71 | `src/providers/github_actions.rs:535-542` |
| Write-only masking under the orchestrator works and is tested: `get_all_merged_masks_write_only_keys`, `get_all_merged_readable_skips_write_only_entirely` | `src/engine/orchestrator.rs` tests |
| CLI interplay tests exist: `multi_provider_inheritance`, `multi_provider_diff`, `info_shows_inheritance`, `check_json_output`, `pull_merges_readable_providers_child_overrides_base`, `pull_never_reads_write_only_providers`, `skipped_provider_fails_validate_and_diff_by_name`, `skipped_provider_fails_push_and_is_absent_from_the_dry_run_plan` | `tests/cli/multi_provider_tests.rs` |
| Existing hardening tests (scopes, `provider_options`, `Link` pagination + origin guard, GHES base URL, credential-free dry-run, sealed-box decrypt) live in `src/providers/github_actions.rs` and `tests/cli/` | PRs #60/#62, #70 |
| `MASKED = "****"`; `get`/`get_all` return masked `SecretValue`s | `github_actions.rs:87, 554-597` |

## 2. Work items

1. **Tick AC 3 by verification (expected already done):** confirm `capabilities()` values above and that `values_readable()` appears nowhere (`grep -rn values_readable src/` must be empty). If a gap appears, fix it; otherwise the PR body records the evidence and the closing comment ticks the box.
2. **Audit AC 4 against `tests/cli/multi_provider_tests.rs`:** the AC wants a stage with `env_file` + `github_actions` where (a) `push` writes to **both**, (b) `pull` reads from `env_file` only, (c) `list` and `diff` show the GitHub keys **masked**. The existing tests cover (b) (`pull_never_reads_write_only_providers`) and (c) in merged views (`multi_provider_inheritance`/`multi_provider_diff` pin the masked output). Add a dedicated CLI test `push_writes_both_github_and_env_file` if no test pins (a) explicitly (it may be implicit in `multi_provider_inheritance` — verify, don't duplicate).
3. **AC 5 — regression sweep:** run the full suite and confirm the existing GHA tests pass **unchanged** (no edits to `github_actions.rs` test bodies in the PR unless a real defect forces one; disclose any such edit).
4. **AC 6 — live push (maintainer-run runbook, recorded on issue #8):**

```bash
# 1. Throwaway repo (owner's choice; a real repository secret + a real environment secret)
gh repo create secretweaver-gha-live-test --private --add-README
gh api -X PUT repos/jtanori/secretweaver-gha-live-test/environments/sw-live-test

# 2. Schema with one github_actions provider per scope (provider_options):
#    repository scope -> key GHA_LIVE_REPO_TEST; environment scope -> key GHA_LIVE_ENV_TEST,
#    environment: sw-live-test. Token from GITHUB_TOKEN (repo + secrets scopes).

# 3. Dry-run first (credential-free plan), then push:
secretweaver push --dry-run   # prints both providers, no Done!-style surprises
secretweaver push

# 4. Verify out-of-band and record on #8 (IDs, no secret values):
gh api repos/jtanori/secretweaver-gha-live-test/secrets/GHA_LIVE_REPO_TEST --jq .name
gh api repos/jtanori/secretweaver-gha-live-test/environments/sw-live-test/secrets/GHA_LIVE_ENV_TEST --jq .name

# 5. Cleanup (after recording):
gh api -X DELETE repos/jtanori/secretweaver-gha-live-test/secrets/GHA_LIVE_REPO_TEST
gh api -X DELETE repos/jtanori/secretweaver-gha-live-test/environments/sw-live-test/secrets/GHA_LIVE_ENV_TEST
```

The agent prepares the schema file and the exact commands; **the maintainer runs them with real credentials** and pastes the verification output into #8 (the only Phase 2 acceptance criterion the sandbox cannot perform).

5. **Docs:** `docs/user/reference/providers.md` — status row Notes gain "live-verified (see #8)"; `docs/engineering/trd.md` §6A — mark the Phase 2 completion items done (capability contract, orchestrator behavior, live push reference).

## 3. Acceptance criteria map

| AC | State | Covered by |
|---|---|---|
| Push creates/updates via API, mock tests; dry-run plan (PR #60) | done | item 3 |
| Write-only documented; 401/403/404/422 actionable (PR #60) | done | item 3 |
| `capabilities()` implemented; `values_readable()` gone (#71) | expected done | item 1 |
| env_file + gha stage: push both, pull env_file only, list/diff masked (#15) | expected done | item 2 |
| Existing behaviour and tests kept | — | item 3 |
| Live push of one repository secret and one environment secret, recorded | open | item 4 (maintainer) |

## 4. Verification and evidence

Sandbox: full suite green with **no** unintended test edits (diff-verified); fmt + clippy `-D warnings`. Live push evidence: maintainer's comment on #8 (command output, secret names only). Gate D `ci-local.sh --strict` as merge evidence.

## 5. Risks

- **The live push is the whole point of the issue's tail** — if the maintainer defers it, the issue must not close; the PR can merge with the verification half and #8 stays open on the live criterion alone.
- **Push-to-both assertion** may turn out to require a small orchestrator-level test harness addition; keep it a CLI test in `multi_provider_tests.rs`, not new engine code.
