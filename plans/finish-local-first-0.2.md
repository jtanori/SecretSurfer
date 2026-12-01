# Finish local-first SecretWeaver workflows — v0.2.0 execution plan

## Status, scope and decision boundary

**Implementation baseline approved.** The maintainer approved using the
proposed fail-closed routing, migration and Vercel safety contracts as the
implementation baseline. The product scope is the existing
`plans/local-first-onboarding-0.2.md`. Exact UI and editor choices, platform
risks and release evidence still need review; approval does not authorize a
release, a gate waiver or live-provider writes.

- Work in the existing task branch `arena/4b3d851f-secretsurfer`; batch the
  related changes into one reviewable PR once the author gate is satisfied.
  The branch has no PR as of this plan. Do not create or switch branches.
- This is planned for the in-progress v0.2.0, not authorization to tag,
  publish, waive release gates, or perform live-provider writes. The separate
  release plan and contingency still apply; final-candidate evidence must be
  rerun. Release remains **NO-GO**.
- Ordinary users must not need to edit YAML or remember provider protocols.
  The experience starts with selected local files, then offers optional
  remote discovery and a safe, explicit next action. Local-only/offline setup
  must remain useful. Secret-injected command execution is deferred to the
  **next iteration**, not silently added here.
- No AWS, Vault, additional provider, Vercel branch-scoped management, or
  implicit execution of shell adapters in this version. The existing shell
  adapter can be used only after an explicit warning and user opt-in; its
  arbitrary commands cannot honestly be promised read-only.

## Baseline on this branch

Feature baseline `4ab3b5711b5ebd2722017e5f78bad4c57b4e0f8c`, with subsequent
incremental changes noted below. Implemented on this branch, **not yet merged**:

- Terminal-only local `init` asks before reading selected dotenv files,
  discovers names, allows manual names and editable required/optional stages,
  and offers explicit basic format hints without inspecting values. It previews
  a values-free schema and creates it only after confirmation. CI/non-TTY `init`
  keeps the old scaffold. Enum/PEM hints and advanced schema options are not yet
  in the wizard; it does not connect remotes or edit an existing schema.
- `import-env` previews or explicitly merges dotenv file/stdin content into
  a chosen local file. It has keep/overwrite/selected-key conflict choices,
  skips empty/masked values, preserves unrelated content, and does not update
  schema or remote providers. It warns about Git; it does not inspect or change
  `.gitignore`. Schema-path and Unix hard-link aliases are refused; non-Unix
  modifications of existing files are preview-only until a hard-link-safe
  writer is available. Documented concurrent-writer and non-Unix path-race
  limits need the security review below.
- `example` previews or creates a values-free example. Existing-file keep,
  merge and overwrite have explicit previews; Unix updates refuse non-empty or
  ambiguous entries and preserve comments on merge. Non-Unix existing-file
  updates are preview-only because the current fallback is not hard-link-safe;
  a safe cross-platform implementation and native-platform evidence remain.
- `doctor` checks local configuration and optionally, explicitly checks
  GitHub/Vercel project connectivity; this does not prove secret read or write
  permissions. Shell commands are not run. PATH hints for the running binary,
  Git and rustc are inspected without executing them; actual shell resolution
  and Rust/MSRV remain unverified. `--example-output` and `--import-output`
  check selected output paths without reading those outputs or writing, using an
  advisory Unix effective-access check. Non-Unix access and hard-link safety
  remain unknown for #18.
- `diff --per-provider` reports names/presence by local/GitHub/Vercel scope;
  remote reads are opt-in, with unknown on denial, incomplete pages and
  ambiguity. A separate `diff --compare-from FILE --compare-to FILE` compares
  explicitly selected local snapshots against one effective dotenv instance,
  reporting names only as created/updated/unchanged/unknown, plus missing and
  extra names. Remote value comparison and the full #16 scope remain unfinished.
  Report-only `stage:index` identifiers are positional and must not be reused
  as durable write routing identities.
- A separate draft-only routing validator checks stable IDs and per-stage
  routes without provider construction or I/O. A names-only write planner
  binds selected IDs to configs from the same validated snapshot, rejects the
  entire input if any name is duplicate, undeclared or unrouted, and returns
  destinations in base-first order. An offline, bounded advisory flags obvious
  same-path/key, GitHub effective-name/scope and Vercel project/key overlaps,
  including possible Vercel retargets. An empty warning list never proves
  targets distinct: path aliases, shell behavior, account aliases and live
  Vercel records remain unknown. A bounded prepared plan binds values from one
  parsed dotenv snapshot to its exact selected provider instances, and refuses
  to expose empty, masked or no-destination values. This is not authorization: future callers
  must still perform format, scope, impact and consent checks. The normal schema
  parser still rejects routing and IDs; only `push --dry-run --from FILE` accepts
  a routed draft, reports empty/masked names and shows an offline plan. It also
  checks declared per-value format, pattern, byte-length and enum constraints for
  usable values with destinations (PEM remains permissive), reporting failures
  without values. It does not evaluate stage-wide requirements or provider
  impact, and every routed write and other routed CLI command remains disabled.
  This is not persistent routing or write authorization.
- `migrate-routing` previews proposed provider IDs and fan-out for all declared
  keys, locally and without changing files. `--choose-destinations` lets a
  terminal user narrow routes in the preview, but choices are discarded; the
  CLI cannot yet persist or apply them. In-memory semantic and explicit
  insertion-witness checks bind a candidate to the source snapshot and verify
  that original bytes remain in order. They do not prove comment attachment,
  supported constructs, safe editing or authorize writes. An experimental editor tests
  narrowed routes and conservatively refuses certain risky comment placements;
  it is not a production editor or a write path. The assessment in
  `plans/yaml-editor-assessment-0.2.md` compares published candidates, and
  `plans/yaml-parser-options-0.2.md` conditionally selects `yaml-edit` as the
  primary editing direction. The self-built option remains a research fallback;
  no production editor is approved. Unknown/ambiguous YAML and file safety
  remain to be handled by the eventual migration writer. A frozen previous-parser
  fixture checks rejection of the routing marker.
- A separate opt-in Vercel provider API previews write/delete target impact,
  requires confirmation (plus separate retarget confirmation), rejects
  out-of-scope deletes, and revalidates metadata before mutation. It is not yet
  connected to CLI writes; legacy `push` still uses the existing provider path.
  Revalidation cannot eliminate the race between the last read and mutation.
- `discover` previews existing configured remote scopes offline and optionally
  uses terminal selection and explicit consent for a single names-only GitHub or
  Vercel read. It does not configure new remotes or save discovered mappings;
  Vercel returns a project-wide listing that can contain values, discarded in
  memory. Branch-scoped records are excluded. Safe schema amendment, persistent
  per-secret destination routing, guided remote setup, and add/set/inspect/remove
  lifecycle remain unimplemented.
  An offline, bounded one-key conflict assessment can compare already-obtained
  observations without exposing values; unavailable, masked and empty values
  remain unknown. It is not connected to provider reads, routing or the CLI and
  does not implement #75's policy or conflict-reporting acceptance criteria.
  Existing `push` fans out to every effective provider; inherited providers
  are base-first. Vercel's existing single-record fallback may retarget a
  record, and deletion may affect more targets than the selected stage.

Local checks on the current branch used the unofficial isolated Rust 1.97
repack: fmt, clippy, non-doctest unit/integration tests and mocked providers
passed. The existing `write_atomic_is_component_swap_resistant` race test has
failed intermittently in this environment and passed on retry; do not hide or
waive it. GitHub Actions has resumed running: on `035b2d4` cargo-audit failed on `url`
2.5.8 (RUSTSEC-2026-0592). After updating to `url` 2.5.9 and
`form_urlencoded` 1.2.3, [hosted CI run 46615475168](https://github.com/jtanori/SecretSurfer/actions/runs/46615475168)
passed on `3b7dc33`: build/test, fmt, fmt-fix, Clippy, audit, lockfile, docs,
supply-chain and both MSRV jobs; release was skipped. The sandbox could only
exercise those two packages from upstream source paths with modified manifests.
Hosted results apply to that head, not later changes. No native platform matrix,
local rustdoc/doctest, live provider checks or final release evidence is claimed.
For actionable workflow dependencies see [the execution matrix](workflow-execution-matrix-0.2.md);
for platform procedures see [the platform guide](../docs/engineering/platform-testing.md).

## Technical contracts

The routing, migration and Vercel safety contracts below are the approved
baseline. Record implementation choices and revise the plan if they change;
other unresolved UI, editor, platform and release decisions remain open.

### A. Routing and safe compatibility (dependency for guided remote writes)

1. Add an explicit **versioned routing block** to the schema, plus explicit,
   globally unique, stable IDs for provider instances. IDs are user-facing
   labels assigned once by the tool and survive provider reorder and stage
   inheritance; `stage:index` from today's report is **not** a routing ID.
   Reference the exact provider instance, not its provider type. Reject
   duplicate/missing IDs, dangling IDs, ambiguous duplicates, and targets not
   effective for the chosen stage before any write. IDs are not secrets.
2. Proposed representation: `routing.version: "1"` and
   `routing.stages.<stage>.<secret>: [provider-id, ...]`. The draft validator
   uses an `id` field on each provider, distinct from shell's existing `name`.
   IDs contain 1–64 ASCII letters, digits, underscores or hyphens. Each stage
   has an explicit map, including an empty one if no secrets apply. Maps may
   also explicitly route declared secrets that are not stage-relevant; unknown
   secret names are rejected. These choices are not yet exposed by the CLI.
   Explicit empty list means intentionally no destinations;
   absent mapping in an explicitly routed schema is an error, **not** legacy
   fan-out. Every stage-relevant secret, including conditional-only entries,
   has an explicit mapping. Validate route consistency before provider
   construction or network access.
3. A schema with no routing block keeps the current legacy behavior exactly,
   including inherited base-first fan-out. A routed schema never falls back
   to that behavior. For routed schemas, reject undeclared/unrouted keys even
   if `--allow-undeclared` is supplied, until there is a separately reviewed
   safe explicit-routing mechanism. Clearly document this deliberate
   mode-specific restriction; do not alter legacy `--allow-undeclared`.
4. Older SecretWeaver versions have strict schema parsing: the new routing
   marker must cause them to reject the schema **before provider operations**,
   not silently ignore routes and fan out. Test the actual previous binary
   or an equivalent pinned old-parser fixture against a routed schema, plus
   the new binary against legacy schemas. Document upgrade/rollback and an
   explicit, safe escape route; never suggest downgrading by simply removing
   the routing marker.
5. Migrate a legacy schema only through an explicit names-only plan showing
   every inherited provider and proposed route, including any existing
   fan-out. Let the user narrow destinations. No implicit remote read/write;
   preserve the original and comments, and reject unrepresentable semantics.
   Migrations must be opt-in, not a side effect of `init`, `check`, or `push`.
6. Apply routing consistently to `push`, new single-key writes/deletes,
   presence/drift expectations, and any pull/validation semantics that are
   claimed to be route-aware. For every legacy CLI, keep its existing behavior
   and exit contract unless a separately documented, reviewed change is made.
   Plan any `pull` or `validate` routing change explicitly rather than silently
   filtering a legacy merged view. Retain dry-run with zero provider writes.

### B. Schema-preserving editing

- Implement a lossless edit path that retains comments, ordering, unrelated
  fields, YAML quoting and semantics. Existing serde deserialize/serialize is
  not adequate. Assess a maintained parser's fidelity, dependencies, MSRV,
  license, supply-chain and RustSec implications before choosing it; pin and
  test `Cargo.lock` if changed. Do not assume #121 is automatically solved.
- For unsupported YAML constructs (anchors/aliases, merge keys, tags,
  multi-document input or any construct the editor cannot prove preserved),
  refuse the in-place change with a clear explanation. Offer an explicitly
  previewed guided migration/new-schema path that keeps the original safe,
  without requiring the user to write YAML. Reject duplicate keys and ambiguous
  schemas; never destructively normalize them.
- Validate the fully proposed result before writing. No output, fixture, error,
  backup, log, schema default/example, or Git artifact contains real values or
  credentials. Use safe creation/atomic replacement, existing symlink and
  permission protections, and a defined stale-file/concurrent-change check.
  A protected backup is explicit and must not create a secret-bearing tracked
  copy. Report committed-but-durability-uncertain errors accurately.

### C. Discovery and local-first guided setup

1. Complete `init`: project/stages → inspect only user-selected local dotenv
   files, after showing exact paths and obtaining consent → confirm selected
   names/requirements/formats → offer GitHub and/or Vercel, or skip. An empty
   project works offline. Do not auto-create a dotenv file or contact a remote.
2. For a chosen remote, select/enter account, project/repository, environment
   and exact stage mapping; distinguish stage names from provider scopes. Show
   the complete target and read permission requested before consent. Use
   existing environment credential mechanisms or a hidden terminal prompt;
   never store tokens in schema, argv, logs or previews. Do not enumerate
   accounts/projects in the background or guess production targets.
3. Discover supported names/metadata only. GitHub Actions returns names, not
   values by design; Vercel returns only values it actually exposes. Explain
   withholding as normal security behavior, do not attempt to recover stored
   ciphertext or masked values, and offer trusted local/manual input as the
   alternative. For 403/404, ambiguous scope, malformed or partial pages,
   show **unknown**, not absent. In-memory API values returned by a listing
   are discarded, not printed, cached, or written to the schema.
4. Support a local-first **existing-project import**: selected dotenv names,
   existing schema, and optional consented remote metadata. Present a mapping
   of names/stages/destinations; user accepts, edits or excludes entries.
   Existing schema is changed only after the safe editor and confirmation.
   Discovery never implicitly pushes or pulls values.
5. After schema creation/update, propose—not automatically execute—a safe
   next step: supply unavailable values, generate/preview an example, run
   doctor or validate, or preview a sync. An existing schema is never
   overwritten by `init`.

### D. Single-secret lifecycle and write safety

- Provide guided add/define, set/update, inspect presence/readability, and
  removal. Command names and flags may be finalized together with the UI,
  but the same flows must be usable without YAML and the explicit routes from
  A must be persisted. Schema-definition removal is separate from destructive
  provider deletion. Unsupported operations are clearly identified.
- Values may come from a hidden terminal prompt, stdin, or an explicit
  generator; stdin must never double as a confirmation stream. Never accept
  values in argv, expose them in shell history, echo them, or store them as
  schema metadata. Optional reveal only via deliberate, warned opt-in when
  the provider actually returns a value. Refuse empty/masked values where they
  could destroy an existing secret; preserve existing guards.
- Show a **names-only plan** listing each exact provider instance, account,
  project/repository, scope/target, effective provider key and action before
  writes. Include inherited providers only if explicitly routed. A TTY must
  confirm; noninteractive execution requires explicit target selection and
  confirmation flags. A missing terminal never implies consent. Preview and
  cancellation perform no writes.
- Avoid Vercel's single-record retarget fallback silently changing other
  environments: inspect actual target impact, refuse ambiguous/incomplete
  records, and require an explicit, separate confirmation for any target-set
  change. A Vercel delete removes an entire record; show **all** affected
  targets and refuse if its impact cannot be established or would exceed the
  user's confirmed scope. Revalidate before the mutation; document races
  rather than promising a cross-provider transaction.
- Report per-destination successes and failures, exit nonzero for a partial
  failure, offer safe retry/reconciliation, and never claim rollback or
  unchanged for a write-only value. Live-provider writes/deletes are not
  authorized by this plan; request explicit permission and a named test target
  before each live run.

### E. Finish the four essentials and existing issues

- **Examples:** retain values-free generation including inherited and
  conditional names. Add a safe, explicitly previewed choice for an existing
  `.env.example` (keep, merge or overwrite), avoiding real values/defaults,
  provider dotenv files, path/symlink hazards and unexpected tracked backups.
- **Doctor (#18):** retain local-only default; add actionable checks for PATH,
  Git, Rust/MSRV where applicable, and output-path safety/writability without
  creating secret-bearing files or running shell adapters. Opt-in remote
  project connectivity must be clearly limited: it does not prove secret
  permission, retrieval, equality or write capability. JSON + exit semantics,
  unknown vs fail, remediation, Windows/macOS and offline cases are tested.
- **Drift (#16):** build on scoped presence, not the provider union. Add the
  issue's created/updated/unchanged human and JSON arrays **only when a
  specifically selected, readable local source and destination allow a real
  value comparison**. Withheld/write-only or unverified values are `unknown`,
  never `unchanged` or recoverable; no values or value-derived fingerprints
  in reports. Classify missing/extras by actual scope and declared routing;
  do not silently drop conditional keys, partial pages, or Vercel branch
  limitations. Default legacy `diff` behavior/exit code stays unchanged;
  any CI-failing drift mode is explicit and documented.
- **Policies (#75):** preserve the issue's existing per-provider policy and
  readable-provider conflict criteria. Integrate with explicit routing; do not
  substitute a report for enforcement. Conflict errors contain no values or
  verification hashes. Keep legacy default for legacy schemas. Avoid scope
  creep into other policy/security roadmap issues.
- **Dotenv import:** keep current behavior; add any guided destination/conflict
  choice needed for usability, confirm supported CLI output is actually dotenv,
  and test stdin, CRLF, quoting/multiline, duplicates, no-final-newline,
  invalid UTF-8/control bytes, placeholders, tracked files, symlinks, unsafe
  paths, and failed/cancelled writes. Warning about Git is not an automatic
  ignore/tracking check; improve it or clearly preserve the current warning.
  Do not promise atomicity across separate operations or remote destinations.

## Delivery sequence, tests and review

Batch implementation on the current branch. The order is dependency-driven;
these are milestones, not requests for new branches or multiple review rounds.

1. **Freeze contracts** above in one review: routing syntax/version and old
   binary fail-closed behavior; YAML editor choice and fallback; exact guided
   and noninteractive flags, prompt/TTY/stdin behavior; Vercel target impact;
   partial failure and JSON/exit contracts. Resolve known design conflicts
   against issue text; don't silently narrow #16/#18/#75.
2. **Shared safety core:** stable provider IDs and route resolution, explicit
   version/migration guard, lossless editing with refusal fallback, plans for
   reads and writes, redaction, scope-aware provider operations. Add focused
   negative tests before enabling any write entry point.
3. **User flows:** local-first setup + optional remote discovery, existing
   project import, single-secret lifecycle, route-aware sync, and safe example
   handling. Finish issue-specific doctor/drift/policy work and documentation
   in the same batch. Use fakes and local fixtures only until live permission.
4. **Review and verify:** fresh full-diff self-review (independent review if
   available), issue acceptance matrix, release and security review, and one
   consolidated fix batch. Update CLI help, tutorial, reference, schema
   migration, providers, changelog and release notes together. File a draft PR
   only if early visibility is useful; ready status requires the author gates.

Required evidence on the final candidate:

- Regression tests for legacy schemas, old CLI noninteractive/CI behavior,
  old-parser rejection of routed schemas, duplicate/reordered/inherited
  provider IDs, multiple same-type instances, invalid/unrouted keys and
  accidental fan-out. Verify no network on previews, cancellation, offline
  setup, or before remote consent.
- Terminal and non-TTY workflows; piped stdin; hidden value prompts;
  cancellation/EOF; Windows, Intel macOS, Apple Silicon and Linux. No tokens,
  actual values, ciphertext or placeholders leaked in output, schema,
  temporary files, snapshots, CI or test logs. Use synthetic values only.
- Mock GitHub repository and environment scopes/name overrides, pagination,
  403/404, malformed responses, write-only status and partial writes. Mock
  Vercel project/team and every target, withheld/undecrypted values,
  ambiguous records, retarget and delete impact, pagination and partial
  failures. Shell adapter commands are never executed without explicit opt-in.
- Lossless schema comment/quoting/anchor refusal and stale-file cases;
  dotenv multiline/CRLF/duplicates/unsafe paths; symlink race, file mode,
  failure-injection and no-op tests. Test the documented non-Unix residual;
  fix or explicitly review any remaining platform-specific risk rather than
  presenting it as a Unix-equivalent guarantee.
- Full applicable CI and release gates on the final commit, including locked
  builds, doctests/rustdoc, fuzz replay, real cargo-dist regeneration,
  artifact integrity and platform builds. The isolated unofficial sandbox is
  useful evidence, **not** a replacement for native matrix, CI or the release
  gate. GitHub Actions remains normal; alternatives require the separate
  reviewed contingency amendment. Resolve/document the flaky swap-race test
  before treating the relevant gate as green.

## Explicit review decisions / external blockers

- Review the final per-provider policy interaction and lossless-editor choice.
  The routing, migration and Vercel safety contracts are approved as the
  baseline; do not implement a weaker silent fallback to avoid older-client
  or schema compatibility problems.
- Confirm exact user-facing names, TTY versus CI opt-ins and how a user sees
  target IDs without memorizing them; default is guided and values remain
  hidden. Ensure any standalone selected-target flag binds a concrete target,
  not just a mutable positional index.
- Decide actual builders for Linux, Windows 10, Intel macOS and native Apple
  Silicon, and Docker availability. An Intel Mac cross-build alone is not
  native Apple Silicon runtime evidence. No waiver of existing release gates
  is implied; no live-provider write is authorized.
