# SecretWeaver v0.2.0 — development status and outstanding work

Status: **in progress; not release-ready.** This is a progress report for
`arena/4b3d851f-secretsurfer`, not an approval to merge, tag, publish, or run
live-provider writes. The approved technical contracts and detailed acceptance
criteria remain in [finish-local-first-0.2.md](finish-local-first-0.2.md).

## This batch

- `doctor --import-output PATH` diagnoses a selected import destination without
  reading that output or creating probe files. It detects unsafe paths and known
  schema aliases, warns about existing files, and reports an advisory Unix
  directory-access check. Configured dotenv files can be import destinations.
  Non-Unix access and hard-link identity remain unknown; existing-file changes
  on non-Unix are still preview-only. Path checks can race.
- The CI formatter, auto-formatter and Clippy jobs now install their components
  for the root-pinned Rust toolchain. A regression test checks this alignment;
  hosted CI verified it on `3b7dc33`. The audit gate is not weakened.

## Current capabilities and remaining work

| Workflow | Available on this branch | Outstanding |
| --- | --- | --- |
| Local-first setup | Consent-gated local dotenv name discovery, manual names, required/optional stages, basic format hints, values-free preview and confirmed creation. Noninteractive init keeps the legacy scaffold. | Guided remote configuration/discovery and destination selection; advanced format choices; final terminal and platform tests. |
| Existing-project import | `import-env` previews or merges selected dotenv input locally; `discover` can separately read one configured GitHub/Vercel scope after explicit consent. | Combine local and remote metadata into a guided mapping; safely create or amend a schema; persist confirmed choices. Do not assume remote values can be recovered. |
| Single-secret lifecycle | Provider primitives and some offline planning exist. | Guided define/add, set/update, presence/readability inspection and separate definition/provider deletion, with hidden/stdin value handling, exact destinations, confirmation and partial-failure recovery. |
| Local dotenv import | File/stdin preview, conflict selection, mask guards and no implicit provider calls. Unix schema hard-link preflight; new doctor path advisory. | Complete corner-case and platform coverage; stronger or clearly documented Git tracking guidance; safe non-Unix existing-file updates and concurrency review. |
| Example generation | Values-free stage/inheritance preview, creation and explicit existing-file choices. | Safe non-Unix existing-file updates, race/failure testing and native-platform evidence. |
| Doctor (#18) | Local configuration, dependencies, PATH hints, selected example/import output diagnostics and opt-in project connectivity. JSON supported; no shell adapters executed. | Actual Rust/MSRV and shell-resolution verification where safe, improved remediation and full platform/exit-contract coverage. Connectivity does not prove secret permissions. |
| Drift (#16) | Scoped names/presence reports and names-only comparison of two explicitly selected local dotenv snapshots. | Route-aware and provider-scope-aware comparison; correct unknown handling for withheld values and incomplete reads; conditional-key coverage and documented explicit CI mode. The issue is not complete. |
| Policies and conflicts (#75) | Offline one-key value-free conflict assessment of already obtained observations. | Enforce configurable per-provider write policies and report readable-provider conflicts through actual routed/provider workflows. The offline primitive alone does not satisfy the issue. |
| Routing and migration | Draft validation, stable-ID/route planning, offline routed dry-run and migration preview; selected migration routes can be narrowed in memory. | Persist IDs and routes with a safe editor; implement reviewed migration and route-aware read/write paths; preserve legacy semantics and old-client fail-closed behavior. Migration choices are currently discarded and routed writes are disabled. |
| Provider safety | Consent-gated scoped names discovery; an opt-in Vercel impact-preview/revalidation API tested with mocks. | Integrate exact target/retarget/delete-impact checks into future routed operations, confirm each operation, and handle partial success/retry. Legacy push still fans out; the safer Vercel API is not wired into CLI writes. |

For a per-workflow queue of work that can start now, blockers and acceptance
requirements, see [workflow-execution-matrix-0.2.md](workflow-execution-matrix-0.2.md).
The author-led [editor review](yaml-editor-assessment-0.2.md) compares published
artifacts. The expanded [parser decision](yaml-parser-options-0.2.md) selects
`yaml-edit` conditionally as the primary editing direction; the
[self-built option](self-built-yaml-editor-0.2.md) remains a research fallback.
Neither is approved for production. The [platform guide](../docs/engineering/platform-testing.md)
provides baseline tests and final-evidence boundaries.

## Critical path and decisions

1. **Editor and writer:** select and audit a published, locked lossless YAML
   dependency; independently review comment attachment, parser agreement and
   unsupported-construct refusal. Implement a filesystem writer and guided
   fallback with stale-file, identity, permissions, failure and durability
   safeguards. The current probe is research-only and writes nothing.
2. **Persistent routing:** bind stable provider IDs and per-secret/per-stage
   destinations to the reviewed schema and enforce them consistently. Do not
   silently fall back to legacy fan-out or bypass older-client compatibility.
3. **Guided workflows:** build remote setup and existing-project mapping, then
   lifecycle operations and route-aware drift/policy enforcement on top of the
   reviewed safety core. Preserve explicit consent and noninteractive behavior.
4. **Review and verification:** complete the issue acceptance matrix and
   user-facing docs, conduct independent security/review passes, resolve all
   findings, and run the applicable final-commit CI, platform and release gates.

No cross-provider transaction or rollback is assumed. Do not make live writes
or deletes without explicit authorization for the particular run and target.

## Evidence and blockers

- Isolated Linux checks use an unofficial Rust 1.97 repack. Most crates came
  from lockfile-verified archives; the two updated URL packages were tested
  from modified-manifest source paths as described below. These are useful
  regression evidence, not official CI, native Windows
  or macOS, doctest, supply-chain audit, or release evidence. The existing
  `write_atomic_is_component_swap_resistant` race test has failed intermittently
  in this environment and passed on retry; investigate rather than waive it.
- GitHub Actions is running again. On head `035b2d4`, fmt, fmt-fix, Clippy,
  build-and-test, both MSRV jobs, docs, lockfile and supply-chain checks passed.
  The audit failed on `url` 2.5.8, RUSTSEC-2026-0592 (nested `blob:` URL
  origin stack overflow). The manifest and lockfile now select `url` 2.5.9 and
  its required `form_urlencoded` 1.2.3. Both new package checksums were taken
  from the crates.io index. The sandbox cannot download those published crates;
  source-path tests use upstream tag `v2.5.9` with modified manifests instead.
  The nested-blob regression passed with that source and failed as expected
  against the checksum-verified old 2.5.8 archive (negative control). Hosted
  [CI run 46615475168](https://github.com/jtanori/SecretSurfer/actions/runs/46615475168)
  passed on `3b7dc33`, including build/test, fmt, fmt-fix, Clippy, audit,
  lockfile, docs, supply-chain and both MSRV jobs; release was skipped. This
  evidence is for that commit, not later changes or final release.
  `sodiumoxide` and `unsafe-libyaml` remain acknowledged unmaintained warnings,
  with existing tracked removal work. No advisory was ignored.
- The YAML experiments have synthetic test evidence only. The earlier
  source-path build used modified manifests; a later hosted research run tested
  verified published artifacts and a separate locked graph. No production
  editor has been approved, and insertion witnesses do not prove comment
  attachment or filesystem safety. Its declared Apache-2.0 license is
  identifiable despite a missing packaged license file; normal distribution
  and transitive compliance checks and independent review remain.
- An early Windows baseline can start now; re-test after the new writer exists,
  including NTFS links/junctions, sharing, permissions, replacement and
  concurrent changes on synthetic files. Linux, Intel macOS and native Apple
  Silicon evidence also remain required. Windows alone cannot replace
  independent review or the other platforms. See the platform guide above.
- Final release remains **NO-GO** pending current CI/security audit, final
  review, platform and fuzz evidence, artifact integrity/reproducibility, and
  the separately authorized release procedure. No live-provider write is
  authorized by this report.
