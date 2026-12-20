Goal: Support Vercel branch-scoped environment variables (`gitBranch` targets) in the
Vercel provider: schema configuration, routed writes/deletes, and target-set safety —
on top of the single-record-per-key management contract and the #138 routing model.

Non-Goals:
- No change to the production/preview/development target semantics (empty target set
  = all three, vercel.rs:96)
- No silent retargeting of existing records; single-record management rules stay
- No multi-record fan-out per key (provider manages exactly one record per key)

Reuse inventory (actual paths/types — audited against d5a84fb):
- src/providers/vercel.rs:66-68 — `gitBranch` preview-record support already parsed
  and explicitly marked out-of-scope for writes; :322/:331 parse `target`/`gitBranch`
  from records; :96 empty targets = all three; :398 refuses multiple/ambiguous records
  ("manages one record per key"); :455 exposes `target` in metadata
- src/providers/vercel.rs:618 — mock/payload target handling for tests
- src/schema/types.rs — `ProviderConfig` + `provider_options` (keyed by provider type)
  for `git_branch` configuration; #143 `destinations` routing for stage→provider
- tests/cli/vercel_provider_tests.rs — wiremock + `SW_VERCEL_API_URL` harness (27 uses)

Type & signature changes:
- Provider config: new `provider_options.vercel.git_branch: Option<String>` (or a
  scoped mapping) validated at provider construction; a provider instance is either
  environment-targeted OR branch-scoped, never both
- Target validation: accept `gitBranch:<name>` scope tokens in configuration; keep
  refusing unknown deployment targets (vercel.rs:119)
- Record matching: a branch-scoped instance matches only records with the exact
  `gitBranch`; environment instances must ignore branch records and vice versa
  (today the preview record is visible but unwritable)
- Writes/deletes: same `set`/`delete` trait methods; DeleteResult/WriteResult
  unchanged. **Branch-aware write payloads**: the existing `set` POST body sends
  `key`, `value`, `type`, `target` (vercel.rs:629-641) but omits `gitBranch`, so a
  branch-scoped instance must extend the create/update payload to include `gitBranch`,
  and mock tests must assert the branch field is present on branch-scoped writes and
  absent on environment-scoped writes.
- Routing: stages route to branch-scoped instances via the existing #143
  `destinations` contract; no schema-format change beyond provider_options

Steps (verification = CI jobs; local only fmt/check-diff):
1. Design note: config shape, validation rules, matching rules, and impact previews
   (record in this file; review before coding). Local: this file.
2. Provider: accept + validate `git_branch` config; extend record matching so
   branch-scoped instances only manage their own branch's record; refuse a write that
   would create a second record for the same key across scope kinds. CI: CI suite.
3. Tests (vercel_provider_tests.rs, wiremock): branch record create/update/delete,
   mismatch refusal (branch vs environment records), ambiguous target refusal,
   metadata exposure of gitBranch, #138 routed single-write behavior. CI: build-and-test.
4. Docs: docs/user/reference/providers.md (Vercel section) + schema-reference.md
   (provider_options) + CHANGELOG. CI: doc job.
5. CI verification: full gate on the PR head (build-and-test, clippy, fmt, msrv ×2,
   doc); CodeRabbit review; two-round cap then maintainer scope review.

Plan-audit notes:
- Sequenced AFTER #138: branch-scoped instances are just provider instances in the
  #143 routing contract; implementing #138 first avoids designing a parallel
  targeting mechanism.
- Explicitly excluded here: automatic per-branch sync of preview deployments;
  only explicitly configured branch scopes are managed.
- Depends on the Vercel API contract already mocked in tests (targets + gitBranch
  fields) — no new API surface required beyond existing record endpoints.
