Goal: Implement guided single-secret lifecycle (`secret add/set/inspect/remove`) and
route-aware writes/deletes on the single-provider-per-secret/stage contract from #143.
Names-only previews, explicit targeting, provider capability checks, partial-failure
reporting, safe retry; no rollback/atomicity claims.

Non-Goals:
- No Vercel branch-scoped writes (#127 separate)
- Do not implement #75 policy enforcement — define the interaction contract only
  (#75 has zero implementation today: no "policy" symbol exists in src/schema or
  src/engine; enforcement stays a separate issue)
- No schema-format or public-API changes (destinations/id already frozen in #143)
- Legacy schemas (no `destinations`) keep current `push` fan-out untouched

Reuse inventory (actual paths/types — audited against d5a84fb):
- src/stage/resolver.rs — `selected_provider_for_secret(schema, stage, secret)
  -> Result<Option<ProviderConfig>>` (None = legacy fan-out; errors on missing/
  ambiguous/ineffective IDs); `effective_providers(schema, stage) -> Result<Vec<ProviderConfig>>`
- src/providers/traits.rs — `SecretProvider`: `capabilities() -> ProviderCapabilities
  {can_read_values, can_list_keys, can_delete, supports_scoping}`, `set -> WriteResult
  {Created|Updated|Unchanged}`, `delete -> DeleteResult {Deleted|NotFound}`, `set_many`,
  `health_check`
- src/schema/types.rs:242 — `SecretDefinition.destinations: Option<IndexMap<String,String>>`;
  `ProviderConfig::id()`
- src/providers/mod.rs — `unwritable_value_reason(&str) -> Option<&'static str>` (empty/
  masked guards); provider constructors from `ProviderConfig` (see cmd_push wiring)
- src/main.rs — monolith (2139 lines): `Commands` enum, `read_terminal_confirmation`
  (/dev/tty + CONIN$, from #140); NO existing add/set/inspect/remove/doctor commands
- src/schema/amendment.rs — confirmed-preview editor for any schema edit (add/remove
  definitions); tests/cli/vercel_provider_tests.rs — wiremock + `SW_VERCEL_API_URL`
  mock pattern; tests/e2e/full_cycle.rs

Type & signature changes:
- New `Commands`: `SecretAdd { key, stage, --from-stdin/--generate, --target <provider-id>,
  --yes }`, `SecretSet { key, stage, --from-stdin/--generate, --yes }` (set reuses add
  internals), `SecretInspect { key }` (definition + per-stage effective destination,
  schema-only, no I/O), `SecretRemove { key, --yes }` (definition removal via amendment
  editor; provider deletion is `secret delete <key> --stage` — separate, destructive,
  capability-gated)
- Values accepted only via hidden TTY prompt, stdin, or `--generate`; never argv
- Non-TTY: requires `--yes` + explicit stage/target; missing terminal never consents
  (reuse read_terminal_confirmation semantics)
- Preview: names-only plan (provider instance id, type, scope/target, action) before any
  write; routed operations write exactly one provider — never fan out
- Exit: nonzero on any per-destination failure; report Created/Updated/Unchanged per
  target (WriteResult); failures listed by target with retry guidance
- Vercel: existing ambiguous-target refusal (vercel.rs:398) applies; target-set changes
  require separate explicit confirmation after names-only impact preview

Steps (verification = CI jobs; local only fmt/check-diff per machine constraint):
1. CLI UX design note in this file: flag names, prompts, previews, exit codes — review
   before coding. Local: this file.
2. `secret inspect` (no I/O, lowest risk): render definition + resolver-selected
   destination per stage; mask/omit values. CI: build-and-test, clippy.
3. `secret add/set`: value acquisition (hidden prompt/stdin/generate) →
   unwritable_value_reason guard → for a NEW key, first create the schema
   definition via the amendment editor (confirmed preview) because
   `selected_provider_for_secret` errors on unknown secrets
   (resolver.rs:103-105); then resolve the route; legacy schema = refuse with
   pointer to fan-out `push` → capability check (set needs write support;
   delete needs `can_delete`) → names-only preview → confirm (TTY or --yes) →
   provider.set → report WriteResult. Recovery contract: if the schema
   amendment committed but the provider write failed, report both facts
   (definition exists, value not delivered), exit nonzero, and make re-run
   idempotent (set on the existing definition; no duplicate amendment).
   CI: build-and-test, clippy, fmt.
4. `secret delete` (provider-side, separate from definition removal): routed single
   provider, capability-gated, names-only impact preview incl. Vercel target set;
   refuse ambiguous impact. CI: build-and-test.
5. `secret remove` (schema definition only): amendment-editor preview + confirm; warn
   when a remote value still exists (routed read-only probe via `exists`).
6. Tests (tests/cli/route_mutations_tests.rs + tests/e2e): capabilities gating,
   withheld/masked values never printed, non-TTY refusal, cancellation = no writes,
   partial-failure exit codes, Vercel ambiguous refusal — mock via wiremock pattern.
   CI: build-and-test (full suite), cargo-fuzz advisory.
7. Docs: docs/user/reference/cli-reference.md + CHANGELOG [Unreleased].
   CI: doc job.
8. CI verification: build-and-test + clippy + fmt + msrv ×2 + doc on the PR head;
   CodeRabbit review; two-round cap then maintainer scope review.

Plan-audit notes:
- Removed "implement #75 policies" step: zero policy implementation exists in tree;
  #138 only records the interaction contract (routed single-destination writes honor
  future per-provider policy hooks; legacy fan-out preserved) as a documented decision.
- Fixed stale paths from the draft plan: src/cli/commands/* does not exist (monolith
  src/main.rs); docs/user/reference/cli.md → cli-reference.md; `cargo test --test e2e`
  → tests/e2e/full_cycle.rs runs under the default test suite.
- All cargo build/test/clippy verification runs in CI only (resource-depleted machine).
