Goal: Complete the local-first user journey on the existing `init` baseline: selected
local dotenv discovery + import, existing-schema import via the amendment editor, and
optional consent-gated GitHub/Vercel names-only metadata discovery. Offline-first;
no remote writes; values never enter schema, logs, or previews.

Non-Goals:
- No remote writes during setup; no automatic dotenv creation
- Do not replace the existing non-TTY/CI scaffold behavior
- No value fetch from remotes (GitHub returns names by design; Vercel withheld values
  are never decoded or printed)

Reuse inventory (actual paths/types — audited against d5a84fb):
- src/main.rs — `cmd_init` (exists; extends in place; monolith, no src/cli/ dir),
  `cmd_import_env` internals (#140: strict parse, conflict modes, apply_updates),
  `cmd_example` (#140), `read_terminal_confirmation` (/dev/tty + CONIN$)
- src/schema/amendment.rs — confirmed-preview editor for schema import updates
- src/schema/parser.rs — `parser::load_schema` (strict validation)
- src/providers/github_actions.rs — `list_keys` (audit step 1: confirm whether it
  returns remote secret NAMES via API or schema keys — currently delegates to
  `list_schema_keys`, which may be schema-side; discovery must use real remote names)
- src/providers/vercel.rs — record metadata incl. `target` (vercel.rs:455); names-only
  discovery reuses the provider read path with values withheld
- tests/cli/vercel_provider_tests.rs — wiremock + `SW_VERCEL_API_URL` mock pattern;
  github mock via wiremock MockServer (see list_keys tests in github_actions.rs:1242)

Type & signature changes:
- `init` extensions (flags, no new subcommand): `--discover <glob…>` (local dotenv
  candidates, exact-path approval before any read), `--import-schema <path>` (preview
  proposed updates via amendment editor, confirm, never overwrite in place),
  `--discover-github <repo/env>`, `--discover-vercel <project>` (explicit target +
  read consent gate before any HTTP call; non-TTY requires consent flags)
- Discovery results: names + scopes only; denied/partial/ambiguous/withheld →
  `unknown`/`present-withheld`, never absent; in-memory API payloads discarded
- Consent model mirrors #140: TTY prompt on the terminal stream, or explicit flag;
  missing terminal never consents; cancellation at any step = no writes

Steps (verification = CI jobs; local only fmt/check-diff):
1. Audit `list_keys` semantics for github_actions + vercel (read code, no I/O); decide
   discovery data source per provider; record the decision here. Local: this file.
2. Local dotenv discovery: glob candidates (`.env`, `.env.*`, `*.local`), show exact
   paths, then use a NAMES-ONLY import path for setup: reuse the #140 dotenv parser
   (`parse_entries_strict`) for name discovery — NOT the dotenv-writing `import-env`
   operation, which requires an existing schema and writes source values into `.env`
   (creating `.env` would violate this plan's non-goals). Schema seeding from
   discovered names goes through the amendment editor's confirmed preview.
   CI: build-and-test, clippy.
3. Existing-schema import: parse, diff via amendment preview (names-only), confirm,
   replace via amendment editor; refuse ambiguous/unsupported constructs. CI: CI suite.
4. Optional remote discovery: explicit provider + scope selection, consent gate,
   names-only preview with unknown/withheld states; offline default (no network
   without consent). CI: CI suite.
5. Tests (tests/cli/init_discovery_tests.rs, wiremock mocks): offline end-to-end,
   consent refusal, cancellation, no-TTY behavior, redaction (no values in
   stdout/stderr/schema), partial/ambiguous remote results. CI: build-and-test.
6. Docs: docs/user/reference/cli-reference.md (`init` section) + CHANGELOG.
   CI: doc job.
7. CI verification: full gate on PR head (build-and-test, clippy, fmt, msrv ×2, doc);
   CodeRabbit review; two-round cap.

Plan-audit notes:
- Fixed stale paths: src/cli/commands/* does not exist (monolith src/main.rs);
  docs/user/guide/getting-started.md and docs/user/reference/cli.md do not exist —
  real targets are docs/user/reference/cli-reference.md (+ how-to/ if needed).
- Removed "cargo test --lib providers" as a separate step: provider tests run under
  the standard CI suite; no separate invocation on this machine (CI-only constraint).
- Depends on #140 (merged, d5a84fb) and #143 (merged) — both satisfied.
