# Phase 2 completion: remaining issues plan (including #70)

- **Status:** plan accepted by the maintainer on 2026-11-16 ("yes, save the plan as we have been doing before"). The three decisions (D1–D3 below) record the plan's recommendations as accepted at planning time; each is finalized by its own PR (ADR/exception record where the issue requires one) and may be revised there before implementation.
- **Date:** 2026-11-16.
- **Baseline:** `main` at `b7781d0a` (PR #91 merged 2026-11-16; #71, #72 and the review stack for #72 landed via PRs #87/#88/#90).
- **Scope:** the seven issues that stand between `main` and the v0.2.0 release — the six remaining Phase 2 milestone issues (#15, #14, #13, #8, #74, #73) plus #70, which the maintainer directed into this plan. Phase 2.1 (#11, #12, #16, #18, #75) and everything later is out of scope.
- **Specification sources:** the Phase 2 proposal [`plans/phase-2-environment-featured.md`](phase-2-environment-featured.md) (§5 issue text, §6 suggested implementation order) and each issue's acceptance criteria, which are binding. FRD rows referenced per issue.

## 1. Summary

v0.2.0 "Environment Featured" ships the Shell, Vercel and GitHub Actions providers on the capability contract (#71) with stage inheritance (#72) and **multi-provider orchestration** (#15). Today `main` has the capability contract, inheritance, a hardened `env_file`, and a hardened `github_actions` provider (scopes, `provider_options`, sealed-box encryption, `Link` pagination with the same-origin token guard, GHES base URL, credential-free dry-run). Remaining: the orchestrator (#15), the Shell (#14) and Vercel (#13) providers, the GHA provider's Phase 2 completion criteria including a live push (#8), the `sodiumoxide` audit-exception decision (#74), the residual path-scoping gap of the token-origin guard (#70), and the release itself (#73).

Each issue is its own pull request with a Conventional Commit title, head/base SHAs and a disclosed self-review, per `docs/engineering/review-and-promotion.md`. While Actions is billing-blocked, merge evidence is the maintainer's `ci-local.sh --strict` run under the recorded Gate D exception; sandbox runs (`scripts/agent-sandbox.py`) are development evidence and do not replace it. The billing-blocked run backlog is replayed before the release tag (§6).

## 2. Status quo (verified on `main` `b7781d0a`)

- `src/providers/` contains `traits.rs` (contract + `ProviderCapabilities`), `conformance.rs` (capability-gated suite, returns failures), `env_file.rs`, `github_actions.rs`, `mod.rs` (factory). There is **no** `shell.rs` or `vercel.rs`: the schema enum has `Shell { push_command, pull_command, check_command }` and `Vercel { project_id, team_id, target }` variants, but neither is constructible through `create_provider`.
- **#70's main fix is on `main`** (`ApiOrigin`, `assert_on_api_origin` in `send_url()` before `.bearer_auth()`, tests incl. a second-mock-server proof that the token never leaves). The issue body's "not yet on main" note is stale. What #70 still tracks is its **Known limitation**: the guard is origin-scoped, not path-scoped, pinned by the test `origin_guard_does_not_scope_by_path`.
- Interim single-provider semantics documented in trd.md: commands use the stage's own first provider, falling back to the nearest ancestor's (`effective_provider_config` in `src/main.rs`) — to be replaced by #15.
- `info` display: omitting stages show the chain's effective providers each marked `(inherited)`; declaring stages show own-only. The declaring-stage question was deferred by the maintainer (recorded on PR #88 comment 6927326834) and stays out of this plan.
- 212 tests green in the sandbox at the last stack head (lib 136 · cli 50 · e2e 1 · fixtures 10 · property 15); doctests need the maintainer toolchain (rustdoc is absent from the sandbox repack).

## 3. Decisions

**D1 — #70 residual: implement path scoping** (accepted at planning). Extend `assert_on_api_origin` with path-prefix validation at **segment boundaries** (`/api/v3` must not admit `/api/v3x`); a base without a path stays permissive (mock servers, plain `https://api.github.com`). Flip the pinning test `origin_guard_does_not_scope_by_path` to assert the new behavior and update the CHANGELOG `### Security` and `docs/user/reference/providers.md` notes that disclose the limitation. Rationale: cheap, and a security product should not carry a disclosed avoidable caveat.

**D2 — #15 `validate` semantics: the merged view** (accepted at planning). `validate` reads `get_all_merged` (later providers override earlier; write-only providers contribute masked keys), not the first readable provider. Rationale: the proposal's inheritance test needs a child-only secret to validate against a chain that splits values across providers, and it matches `list`/`diff` merged semantics. Documented in trd.md, cli-reference.md and schema-reference.md by the #15 PR.

**D3 — #74: keep `sodiumoxide` for v0.2.0** (accepted at planning). Record the RUSTSEC-2021-0137 `acknowledge` exception (owner, rationale, expiry, #74 as tracking) in `security/audit-exceptions.toml`, keep `scripts/check_audit_exceptions.py` green, and record an ADR: keep for v0.2.0, port sealed-box encryption to a maintained crate (candidate: `crypto_box`) in Phase 2.1. Rationale: the advisory is informational (unmaintained bindings around the bundled libsodium C library), and porting crypto bindings before the release gate is the larger risk. If the maintainer revises this at the #74 PR, the acceptance criteria's replacement branch applies (sealed-box decrypt mock test green, MSRV 1.89 held).

## 4. Sequence (one PR per issue)

Order follows the proposal's §6 (updated for #71/#72 done) with #70 first:

| # | Issue | PR scope | Key acceptance criteria | Tests |
|---|---|---|---|---|
| 1 | **#70** residual | Path scoping for the Link-guard (D1); closing comment corrects the stale "not yet on main" note | Guard admits same-origin same-prefix, refuses same-origin wrong-path; base without path permissive | Path matrix + existing origin/pagination suite green |
| 2 | **#15** orchestrator | `engine::orchestrator::Orchestrator` (`push_all`, `pull_first`, `get_all_merged`, `list_all_keys`, `health_check_all`, `first_readable`, `first`, `provider_count`, `provider_names`); `build_orchestrator` skips unusable providers with a named warning; CLI migration (push→all, pull/list→merged, diff→all, validate→merged per D2); retires `effective_provider_config` | Unit tests for fan-out, first hit, override order, masked write-only keys; single-provider stages unchanged and existing CLI tests pass **unchanged**; unusable provider skipped with named warning, no usable provider errors; push failure reported by name, exit 1; dry-run plan per provider without credentials; pull never reads write-only; `completions` and inheritance-aware `validate`/`list`/`diff` keep working; the proposal's CLI tests registered (multi-provider inheritance, multi-provider diff, `info` shows inheritance, `check` JSON output) | New unit + 4 CLI tests; full suite |
| 3 | **#14** Shell | `src/providers/shell.rs` + schema fields `name`, `list_command`, `exists_command` beside the existing three; `sh -c` with `{{key}}`/`{{value}}`, stdout captured; **escape both key and value** (proposal escapes only the value — deviation per AC) | Substitution cannot inject shell syntax through key or value; exit codes defined (failing `pull_command` = not present; failing `push`/`check` = error with exit code); hang stopped by timeout and reported; secret values never in error output; `check` accepts the new fields and rejects unknown ones (ADR-0012); the proposal's CLI tests registered (push and validate, list keys, missing required secret); conformance suite passes for declared capabilities | Injection test, timeout test, no-secrets-in-errors test, 3 CLI tests, conformance |
| 4 | **#13** Vercel | `src/providers/vercel.rs`: `/v10/projects/{id}/env` (`teamId` when set), health `/v9/projects/{id}`, targets default production/preview/development, writes type `encrypted`; `token_env_var` schema field (default `VERCEL_TOKEN`), never from schema | push creates/updates for configured targets; update never deletes-then-creates (upsert/edit); readable only when the API returned it decrypted — else masked, not format-checked, not written by `pull`; `list` names only; errors include the Vercel request ID, 401/403/404 actionable; mock-HTTP tests cover create, update, delete, list, team scoping, auth failure; conformance passes; `check` accepts `token_env_var`, rejects unknown fields (ADR-0012) | Mock-HTTP suite + conformance |
| 5 | **#8** GHA completion | Mostly verification after #15: capabilities adopted (#71 done), orchestrator behavior (env_file + gha stage: push both, pull env_file only, GitHub keys masked in list/diff) | Existing behavior kept (scopes, `provider_options`, pagination + guard, GHES URL, credential-free dry-run); **pushed once to a real repository secret and a real environment secret — maintainer-run, result recorded on the issue** | Existing suite + orchestrator CLI tests; live push (manual) |
| 6 | **#74** exception + decision | `security/audit-exceptions.toml` `acknowledge` record + ADR (D3) | Record with owner, rationale, expiry, tracking; `scripts/check_audit_exceptions.py` passes; recorded decision (keep per D3, or the replacement branch) | `check_audit_exceptions.py`; if replaced: sealed-box decrypt mock test + MSRV 1.89 |
| 7 | **#73** release | Version bump, changelog cut, docs status, tag, GitHub Release (§6) | Every other Phase 2 milestone issue closed (incl. #70); `Cargo.toml` 0.2.0; CI green for the release commit (fmt, clippy, audit, MSRV, doc, release profile); build requirements accurate (libsodium from bundled source + C toolchain; OpenSSL notes removed); provider status matrix/README/roadmap show Shell, Vercel, GitHub Actions shipped; `v0.2.0` tagged on green `main`, published as a GitHub Release | Full CI + smoke of the release procedure |

Docs per PR as the issues specify: #15 (schema-reference, cli-reference, trd), #14 (providers, schema-reference, examples Scenario C), #13 (providers, schema-reference), #8 (providers, trd §6A), #74 (audit-exceptions, decisions), #73 (CHANGELOG, development, README, roadmap, providers). #70 updates CHANGELOG `### Security` and providers.

`#14` and `#13` are independent; the table order is the proposal's, swap freely if review capacity prefers. Each PR keeps the working tree buildable: #14 and #13 land their `create_provider` wiring with their provider.

**Per-issue implementation plans** (2026-11-17, detailed to implementation-ready level): [`vercel-provider-13.md`](vercel-provider-13.md), [`gha-completion-8.md`](gha-completion-8.md), [`audit-exception-74.md`](audit-exception-74.md), [`release-73.md`](release-73.md). Where those plans pin decisions that refine the table above (e.g. #13's read semantics and edit-only upsert, #73's ADR-0011 reading), the per-issue plan governs.

## 5. Housekeeping (maintainer-run; the agent token cannot edit issues)

- `gh issue edit 70 --milestone "Phase 2 — Environment Featured (v0.2.0)"` — #70 joins the milestone so #73's "every other issue closed" gate includes it.
- #70's body note "fixed in #62 … not yet on main" is stale (verified on `main`); correct or supersede it in the closing comment of the #70 PR.
- The deferred `info` mid-line question stays recorded on PR #88 (comment 6927326834) and is out of this plan.

## 6. Release gate and risks

**#73 gate:** billing must return so CI runs green for the release commit; the billing-blocked run backlog (14 runs across `8afc334`, `f147137`, `bd4458c`, `c6ac980`, `9f6f5ff9`, `b7781d0a`) is replayed (`gh run rerun`) and the required checks pass on `main` before the tag. v0.2.0 does not tag on a red or unverified `main`.

**Risks.**
- **#15 blast radius** — every command touches the orchestrator. Guardrail: single-provider stages behave exactly as before and the existing CLI tests pass unmodified; the full suite runs per PR.
- **Shell escaping** — the proposal escapes only the value; both key and value are escaped here (AC), with a dedicated injection test; the deviation is documented in the PR and providers.md.
- **Vercel upsert semantics** — the "never deleted during update" AC constrains the API calls used (edit/upsert only); the mock tests cover update and delete explicitly.
- **#8 live push** — needs the maintainer's real credentials and a real repository/environment secret; it is the only acceptance criterion the sandbox cannot perform.
- **Doctests** — not runnable in the sandbox repack; the maintainer `--strict` runs cover them as merge evidence under Gate D.

## 7. After v0.2.0 (out of scope here)

Phase 2.1 (#11 AWS, #12 Vault, #16 diff expansion, #18 doctor, #75 orchestration policies, plus the `sodiumoxide` port per D3), then Phase 3 (v0.3.0: #30–#37, #63, #78, #79) per [`phase-3-fully-featured.md`](phase-3-fully-featured.md), Phase 3.2 providers (#80–#85), Distribution & Ecosystem, Exploratory. #66 (workflow enforcement) and any unmilestoned work stay on their own track.
