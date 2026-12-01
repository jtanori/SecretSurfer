# Workflow execution and acceptance matrix — v0.2.0

Status: **in progress, not release-ready**. This is a work queue, not a claim
that issue acceptance criteria have passed. The authoritative contracts are in
[finish-local-first-0.2.md](finish-local-first-0.2.md) and
[local-first-onboarding-0.2.md](local-first-onboarding-0.2.md). All examples,
fixtures and provider mocks must use synthetic data; no real remote mutation is
authorized. “Now” means work can start independently of the noted dependency,
not that the result is already implemented or verified.

## Shared dependencies

- **E — editor/writer:** independently reviewed lossless editor and safe
  cross-platform filesystem writer, plus a guided refusal/fallback. See
  [candidate review](yaml-editor-assessment-0.2.md) and
  [self-built sizing](self-built-yaml-editor-0.2.md). The in-memory probe and
  verifier are not E.
- **R — persistent routing:** versioned schema, stable provider-instance IDs,
  persisted per-secret/stage destinations, migration, older-client fail-closed
  compatibility and shared resolution. Requires E for guided in-place migration;
  parser/design/negative tests can proceed earlier.
- **P — provider safety core:** exact scope/impact planning, capability-aware
  operations, Vercel revalidation and confirmations, redaction and partial
  failure/retry. Can be designed and mock-tested now; CLI routed writes need R.
- **V — verification:** native OS/architecture matrix, independent review,
  full final-commit CI, security, fuzz and release gates. The
  [platform guide](../docs/engineering/platform-testing.md) provides baseline
  steps and distinguishes virtualization from required native evidence.

## Queue by workflow

| Workflow / existing baseline | Pending acceptance | Can start now | Blocked / blocker |
| --- | --- | --- | --- |
| Guided setup: local init previews/creates values-free schemas; non-TTY legacy scaffold | Remote configuration, explicit account/project/scope and destinations; advanced formats, safe next actions, TTY/non-TTY and compatibility coverage | Finalize prompts and deterministic flags; synthetic terminal/cancellation tests; document local-only path | Persisting routed remote choices needs R; editing existing schema needs E; final platform acceptance needs V. |
| Existing setup import: local `import-env`; separate consented remote discovery | Unified local/schema/remote names/stage/destination mapping, editable/excludable choices, review and confirmed schema changes, unknown/withheld cases | Mapping and mock discovery UX, bounded planning, refusal cases, fixtures and docs without writes | Persisting a mapping in existing schema requires E + R. Remote values often cannot be retrieved and cannot be inferred; a trusted source must supply them. |
| Routing and migration: draft validation, offline dry-run and preview, insertion verifier, old-parser fixture | Persist stable IDs/routes, migration apply and fallback; wire common route resolution into all relevant paths; inherited/multiple provider safety and old clients | Lock schema contracts, implement/test pure resolution and negative/compatibility cases; review editor | Migration apply needs E; routed reads/writes need completed R, with P before writes. Legacy `push` still fans out; no automatic fallback is safe. |
| Single-secret lifecycle: provider primitives and offline planning only | Define/add, set/update via hidden input or stdin, inspect presence/readability, separate definition removal from provider deletion, named targets/confirmations and safe retry | Design command/JSON contracts, prompt and redaction tests; fake-provider partial-failure/unknown tests; in-memory names-only plans | Persisting definitions/routes needs E + R; remote writes/deletes need R + P. Live tests require explicit permission for each target. |
| Dotenv/CLI-output import: local preview/merge, mask guards, schema alias checks | Finish quoting/multiline/duplicates/CRLF/invalid-input/failure tests; explain Git tracking; safe non-Unix modifications and concurrency limits | Add synthetic fixtures and test local CLI paths, stdin/cancellation; improve Git warning/docs; baseline Windows diagnostics | Existing-file changes on non-Unix are preview-only; a reviewed hard-link/race-safe implementation plus native evidence is needed. No schema mapping until E + R. |
| Example generation: values-free preview/create; existing-file choices | Broader conditional/inheritance and race/failure coverage; safe non-Unix existing-file changes | Expand local fixture tests, docs and Windows preview tests | Non-Unix existing-file update requires a reviewed safe writer and V. |
| Doctor [#18](https://github.com/jtanori/SecretSurfer/issues/18): local checks, path hints and opt-in connectivity | Safe actual Rust/MSRV and shell-resolution verification where applicable; remediation, JSON/exit contracts and platform unknowns | Define safe probes; tests for PATH, inaccessible paths, JSON/exit and connectivity failure; run synthetic platform baseline | Final platform-specific claims and permission/link semantics require V. Connectivity alone never proves secret read/write permission. |
| Drift [#16](https://github.com/jtanori/SecretSurfer/issues/16): scoped presence plus two-local-snapshot comparison | Route/scope-aware missing/extra and conditional keys; correct withheld, denied and incomplete unknowns; explicit CI mode; value-free human/JSON contracts | Develop comparison model, mocked partial-page/403 cases, local assertions and CLI design | Route-aware production integration depends on R; remote values may be withheld, so equality cannot always be established. |
| Policies/conflicts [#75](https://github.com/jtanori/SecretSurfer/issues/75): bounded offline conflict assessment | Configurable per-provider write policy and value-free conflict errors enforced in real provider/routed workflows, inheritance and partial failure | Define policy matrix, provider fakes and negative/redaction tests; independently review behavior | Actual enforcement depends on R + P; a standalone conflict report is not enforcement. |
| GitHub and Vercel safety: consented scoped discovery; Vercel impact API tested with mocks | Wire exact-target plans, separate retarget/delete confirmation, revalidation, pagination/ambiguity, partial outcomes and safe retry into CLI | More provider capability tests and mock fault injection; define explicit confirmation UX | Routed writes need R + P. Vercel revalidation cannot remove all read/write races. Real provider writes or deletes require separate explicit authorization for each run and target. |
| Documentation and acceptance | Final tutorials, CLI/schema/provider references, migration/fallback, issue matrix and final evidence | Maintain current-behavior docs, acceptance cases and [platform guide](../docs/engineering/platform-testing.md); start baseline Windows and Linux tests | Final commands/behavior and acceptance cannot be signed off until implementations, E/R/P and V complete. No release is authorized. |

## Acceptance evidence to collect for every row

Record requirement/issue, commit SHA, command or scripted scenario, environment,
expected and actual exit/output, pass/fail/blocked and sanitized evidence link.
Add positive, negative, no-write-on-preview/cancel and compatibility cases as
applicable; use mocks for provider scope, denied/incomplete reads and partial
writes. Never log secrets, tokens, ciphertext, value-derived hashes or real
configuration. A proposed test is not a passing test. Re-run applicable tests
and security checks on the final candidate after code changes.
