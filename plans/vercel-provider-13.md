# #13 Vercel provider — implementation plan

- **Status:** planned (2026-11-17). Binding inputs: issue #13 acceptance criteria (authoritative) and `plans/phase-2-completion.md` §4 row 4. Where the Phase 2 proposal sketch conflicts, decision D2 below governs — the deviation is recorded here and will be repeated in the PR.
- **Baseline:** `main` at `303d0ce4` (PR #95 merged; suite 253/253: lib 163 · cli 64 · e2e 1 · fixtures 10 · property 15).
- **Scope:** `src/providers/vercel.rs` + schema field `token_env_var` + factory wiring + mock-HTTP tests + conformance + two docs files. One PR, Conventional Commit title `feat(providers): vercel provider for project env variables (#13)`.

## 1. Verified facts (anchors at baseline)

| Fact | Anchor |
|---|---|
| Schema variant `Vercel { project_id: String, team_id: Option<String> /*serde default*/, target: Vec<String> /*serde default*/ }` exists; not constructible through `create_provider` | `src/schema/types.rs`, `src/providers/mod.rs` |
| Parser whitelist `vercel = ["type","project_id","team_id","target"]` | `src/schema/parser.rs:83` |
| `SecretValue { key: String, value: String, metadata: HashMap<String,String> }`; the masked placeholder `MASKED = "****"` is a **private constant of `github_actions.rs`** | `src/providers/traits.rs`, `github_actions.rs:87` |
| Checker treats a key as masked (presence counts, value not format-checked) when the provider declares `can_read_values == false` **or** the merged view entry carries `write_only` metadata — per-key masking plumbing already exists | `src/engine/checker.rs:34-54` |
| `get_all_merged` masks write-only providers' keys; `get_all_merged_readable` (pull) never reads a write-only provider | `src/engine/orchestrator.rs:81-99, 115` |
| Conformance round-trips (`get_roundtrip`, `special_characters`) run **iff** `can_read_values`; only `env_file` and `shell` call `run_suite` today; network providers prove behavior with mock servers | `src/providers/conformance.rs:36-53, 25-27` |
| Vercel REST facts (verified against the live connector surface): env types `plain`/`encrypted`/`secret`/`sensitive`; targets `production`/`preview`/`development`; create takes `(key, value, type, target[])`; **update and delete address the env record by `env_id`** (list first); **the get-by-id endpoint returns the value decrypted**; the list endpoint returns values possibly encrypted (null for non-`plain`); team scoping via `teamId`; the list call has **no paging params** and may flag truncation | Vercel connector tool schemas (2026-11-17) |

## 2. Decisions

**D1 — read semantics (pins the AC "readable only when the API returned it decrypted").**
`get`/`get_all` obtain values by asking the API for them: list once (ids, types, names), then per record fetch the value via the get-by-id endpoint with decryption requested. A value is **readable iff the API returned one** (`plain` from the list; `plain`/`encrypted` from get-by-id). When the response carries no value (`sensitive`/`secret`/`system`, or anything the API withholds), the record yields a masked `SecretValue`: `value = MASKED`, metadata `masked=true`, `write_only=true`. The existing checker/orchestrator plumbing then does the rest: masked keys are **not format-checked** (checker skips `write_only`) and **not written by `pull`** (the readable-merged filter drops them).
*Rejected alternative A:* never request decryption (read only what the list returns) — breaks the conformance round-trip (writes are `encrypted`, D2) and makes `pull` useless. *Rejected alternative B:* treat all values as readable via decryption regardless of type — the API refuses for `sensitive`/`secret`; masking them is the only sound behavior.

**D2 — writes are `type: encrypted`, and updates are edit-only (the recorded deviation).**
`set(key, value)`:
1. Resolve the managed record for `key` (D3).
2. Found → `PATCH` the env-collection-by-id endpoint (the API's edit call) with `{ value, type: "encrypted", target: <configured> }` → `WriteResult::Updated`.
3. Not found → `POST` to `/v10/projects/{project_id}/env` with `{ key, value, type: "encrypted", target: <configured> }` (+ `teamId` query when set) → `WriteResult::Created`.
**A delete request during `set` is forbidden** — the proposal sketch's delete-then-create is exactly the behavior the AC bans. A regression test asserts no DELETE request is issued. `WriteResult::Unchanged` is never returned (no value comparison is possible for records the API will not read back); `Created`/`Updated` come from the existence pre-check — same convention as the shell provider, documented.

**D3 — one managed record per key (disambiguation rule).**
Vercel allows several records sharing a key (different targets/branches). The provider manages exactly one: pick the record whose `target` set **equals** the configured targets; if none matches exactly but exactly one record has the key, update it and set its `target` to the configured set; if none has the key, create; if ≥2 share the key with no exact match, `ProviderError::Validation` naming the competing `env_id`s and their targets (never guess). The same rule resolves `delete`, `get`, `set`.

**D4 — shared `MASKED`.** Move the placeholder constant to `src/providers/mod.rs` (`pub(crate) const MASKED: &str = "****";`) and reuse it in `github_actions.rs` and `vercel.rs`. No behavior change.

**D5 — token.** `VercelProvider::new(project_id, team_id, target, token_env_var)` (issue's signature). The token is read from the environment variable named by `token_env_var` (schema default `"VERCEL_TOKEN"`), **never** from the schema (ADR-0012 whitelist gains `token_env_var` only). Missing/empty variable → `ProviderError::Auth` naming the variable and `Secrets (read and write)`-style guidance (match the GHA/shell error tone). Errors must never echo the token or any secret value.

**D6 — targets.** Empty `target: Vec<String>` in the schema resolves at construction to `["production","preview","development"]` (issue scope). Non-empty lists validate against those three names at construction (`ProviderError::Validation` on anything else).

**D7 — out of scope for v0.2.0 (documented in providers.md):** branch-scoped preview variables (`gitBranch`), team-shared env vars, and any pagination beyond one list call (D10).

**D8 — errors.** Every API error message includes the Vercel request ID from the `x-vercel-id` response header ("vercel request id: …", best effort if the header is absent). Status mapping: `401` → authentication failed, check the variable named by `token_env_var`; `403` → token lacks access — check `team_id`/token permissions; `404` → project not found, name the project id and team in the message; other statuses → code + sanitized body excerpt. `list` output carries names only.

**D10 — truncation fails loud.** If the list response flags truncation (Vercel's `has_next_page`-style marker), `list_keys`/`get_all` return `ProviderError::Other("Vercel returned a truncated environment list …")`. Silent partial lists would read as missing keys — the exact class of bug review 5931564158 flagged for shell pulls.

## 3. Changes by file

1. `src/schema/types.rs` — add `#[serde(default = "default_vercel_token_env_var")] token_env_var: String` (default `"VERCEL_TOKEN"`) to `Vercel`; extend the module's manual-construction tests.
2. `src/schema/parser.rs:83` — whitelist becomes `["type","project_id","team_id","target","token_env_var"]`.
3. `src/providers/mod.rs` — `pub(crate) const MASKED`; `create_provider` arm for `ProviderConfig::Vercel` (resolve default targets per D6, pass `token_env_var`).
4. `src/providers/vercel.rs` (new) — `VercelProvider` with a small `reqwest` client (reuse the GHA provider's error-response pattern): `health_check` (`GET /v9/projects/{project_id}`, `teamId` when set), `get`, `get_all`, `set`, `delete`, `exists` (list-based), `list_keys`, `capabilities()` = `{ can_read_values: true, can_list_keys: true, can_delete: true, supports_scoping: true }` ("all four capabilities are declared", issue scope), `name()` = `vercel`. Wiremock test module below.
5. `tests/cli/vercel_provider_tests.rs` (new, registered in `tests/cli/main.rs`) — `check` accepts `token_env_var` and still rejects an unknown field (ADR-0012 regression).
6. Docs per the issue: `docs/user/reference/providers.md` (status row → ✅ implemented + `vercel details` section: config, targets, encrypted writes, masked read semantics, D3 rule, out-of-scope D7), `docs/user/reference/schema-reference.md` (`token_env_var`, defaults, target list).

## 4. Test matrix (mock-HTTP, wiremock; a stateful `Arc<Mutex<HashMap>>` responder serves the env store)

| # | Test | Pins |
|---|---|---|
| 1 | `push_creates_encrypted_for_configured_targets` | POST body `type:"encrypted"`, target list, `teamId` absent; `Created` |
| 2 | `push_updates_by_edit_never_deletes` | PATCH-by-`env_id`; the mock **fails the test if any DELETE arrives**; `Updated` |
| 3 | `delete_removes_and_reports_not_found` | DELETE-by-id → `Deleted`; absent → `NotFound` |
| 4 | `list_returns_names_only` | `list_keys` output carries no values |
| 5 | `team_scoping_sends_team_id` | `teamId` query present iff `team_id` configured |
| 6 | `auth_failure_is_actionable` | 401 → error names the token variable; no secret echoed |
| 7 | `errors_include_the_vercel_request_id` | `x-vercel-id` appears in the error string |
| 8 | `undecryptable_values_are_masked` | `sensitive`/`secret` records → `MASKED` + `write_only=true` metadata |
| 9 | `decrypted_values_are_readable` | `plain` from list, `encrypted` via get-by-id decrypt; value round-trips |
| 10 | `ambiguous_key_is_an_error` | D3 disambiguation message names the `env_id`s |
| 11 | `truncated_list_fails_loud` | D10 |
| 12 | `conformance_suite_passes_for_declared_capabilities` | `run_suite` against the stateful mock — round-trips, special characters (`space separated # hash = equals 'quote' "double"`), exists, list, delete all green |
| 13 | `missing_token_names_the_variable` | D5 |
| 14 | CLI `check_vercel_fields_and_unknown_rejection` | `check` stdout accepts `token_env_var`, rejects `bogus_field` |

## 5. Acceptance criteria map

| AC | Covered by |
|---|---|
| push creates/updates for configured targets; pull/list/diff/validate via orchestrator | D2, tests 1–2, existing orchestrator suite |
| update never leaves the variable deleted | D2, test 2 (DELETE-arrives guard) |
| readable only when returned decrypted; else masked, not format-checked, not written by pull | D1, tests 8–9; checker/orchestrator plumbing reused |
| `list` names only; errors carry request ID; 401/403/404 actionable | D8, tests 4, 6–7 |
| mock-HTTP: create, update, delete, list, team scoping, auth failure; conformance passes | tests 1–6, 12 |
| `check` accepts `token_env_var`, rejects unknown (ADR-0012) | test 14 |

## 6. Verification and evidence

Sandbox (`scripts/agent-sandbox.py`, toolchain 1.97.0 + crates snapshot `f6212e35`, `--locked`): `cargo test --locked --lib --tests` green (253 baseline + the new tests), `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`. Gate D: maintainer `scripts/ci-local.sh --strict` as merge evidence while billing is blocked.

## 7. Risks

- **API surface drift** — endpoint paths (`/v10/projects/{id}/env` collection; get/delete by env id at the `/v9` paths) are pinned from the connector's tool surface; if the mock tests reveal different shapes during implementation, fix the code to the real API and update this plan in the same PR.
- **Per-key masking regressions** — the write-only metadata path is currently exercised only by GHA (provider-level). Tests 8–9 plus the existing `multi_provider_tests.rs` suite guard the mixed merged views.
- **Conformance on a network provider** — the first `run_suite` against an HTTP mock; the stateful responder must implement create/update/get/list/delete/health faithfully or the suite will pin mock bugs instead of API behavior. Keep the responder dumb and the assertions in the suite.
