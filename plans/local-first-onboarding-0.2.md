# Local-first onboarding and everyday workflows — v0.2.0 proposal

## Status and product direction

**Implementation in progress; no release authorization.** The
maintainer wants the currently planned v0.2.0 release to include the four
onboarding/management workflows below and the first four essentials from the
product review. `secretweaver run -- <command>` with an injected environment
is explicitly deferred to the next iteration. The existing audit and release
NO-GO conditions remain binding; changing product code invalidates earlier
candidate-specific evidence and requires the release checks to be rerun.

The user should be able to start, understand their setup, and make normal
changes without learning or editing YAML. The YAML remains a supported,
reviewable machine-readable contract; it is not the primary user interface.
A person can still choose to edit it manually.

**Local first** means guided setup starts with the project, its stages, and
existing local dotenv files the user chooses to inspect—or a fresh setup
when there are none. Only after that does it offer optional remote connection
and discovery, with explicit consent. A user can complete useful local
setup without remotes, credentials or network access, and connect later.
No remote read occurs before the user chooses a target and consents; no
secret is uploaded and no remote write occurs automatically. The tool
proposes a safe next action and explains what it will do.

## Implementation progress

The implementation currently includes a preview/create-only `example`,
`doctor` with optional project/repository connectivity checks, a local-only
guided `init` for terminal users, `import-env` for local file/stdin merges,
and `diff --per-provider` for scoped names-only presence reporting. These
remote checks are explicitly opted in and do not establish write access or
value equality. `init` keeps its starter template in CI and other nonterminal
contexts; its wizard does not connect remotes. Remote discovery/setup,
existing-schema import, single-secret operations, destination routing, and
richer value-aware drift comparison remain to be built. The acceptance
criteria below are not yet met.

## Current state and constraints

- `init` now guides local terminal setup with editable required/optional stages
  and basic explicit format hints; CI/nonterminal use still emits a fixed starter
  YAML. Existing schema files are not overwritten. Remote setup, advanced format
  choices and editing/importing an existing schema are not yet implemented.
- Native remote providers are GitHub Actions and Vercel; local `env_file`
  and the configurable shell provider are also implemented. AWS and Vault
  are not implemented and remain out of scope. Shell commands are arbitrary
  user-provided programs, not automatically discoverable CLIs.
- GitHub Actions exposes secret **names, not values**. Some Vercel records
  likewise withhold values. Explain this as a provider security property:
  "Present; value cannot be retrieved. Supply it from a trusted source if
  you need it locally or elsewhere." Never promise that a different CLI can
  recover a value the provider does not expose. A denied or incomplete
  listing is **unknown**, never an empty project or a passing result.
- Today's `push` sends source keys to all providers in a stage; requirements
  in the schema do not generally select individual destinations. A failed
  push may already have changed some providers. Current `pull` merges
  readable values into the chosen local file and can remove stale masked
  placeholders; it cannot recover withheld values.
- `--ci` currently does not prompt, and the current noninteractive `init`
  creates a template. Preserve scripted workflows unless an explicit,
  documented compatibility decision says otherwise.

## User journey and scope

### 1. Guided init: local first, safe next steps

`secretweaver init` in a terminal starts a guided setup when no schema
exists. Proposed interaction:

1. Ask about the project and the stages the user wants. Offer to inspect
   selected local dotenv files; show candidate paths before reading and ask
   for consent. Do not recurse through the project or read arbitrary files
   silently. If there are no files, guide the user through a fresh setup;
   do not require values or create a dotenv file automatically.
2. Compare discovered names and presence across the selected files and
   guide the user through secret names, stage requirements and optional
   format hints in plain language. Treat suggestions as suggestions, not
   facts inferred from a key name or a value. Let the user add names
   manually or finish with none. Existing values stay local and are not
   copied into YAML, defaults, examples, command output, or remote providers.
3. Once the local setup is understood, offer to connect a supported remote
   (GitHub Actions, Vercel, or a configured shell adapter), or skip and do it
   later. Local-only setup must work without credentials or network access.
   Explain permissions and whether the service can return values. Authenticate
   using existing credential sources or a hidden prompt; never ask for tokens
   in command arguments, store them in YAML, or print them.
4. For each opted-in remote, let the user select or enter the project or
   repository, environment/target and stage mapping. Separate SecretWeaver
   stages from provider scopes; never guess that `preview` automatically means
   `staging`. Preview the selected account/project/targets before any read.
   On consent, discover supported secret **names and metadata**, compare
   them with the local setup, and distinguish absent, present, withheld and
   unknown/incomplete states. A provider API may return values in a listing
   even when discovery only needs names; discard those values and do not
   display, log, cache, or write them into the schema.
5. Guide the user through explicit destination choices, then show a
   names-only summary and the generated schema changes. Write the new schema
   only after confirmation; fail rather than overwrite an existing schema.
   Propose appropriate next steps: supply unavailable values, generate an
   example, run diagnostics/validation, or preview a sync. **Do not perform
   these actions or remote writes merely because setup completed.**

When a schema already exists, `init` must not overwrite it; explain the
available guided add/import/manage paths. For a non-TTY or `--ci`, no prompt
is allowed. Preserve the current noninteractive scaffold behavior unless a
separately reviewed migration specifies otherwise, and provide explicit
flags for deterministic automation. No command may hang waiting for a TTY.

### 2. Import an existing setup

Provide a guided import into a new or existing schema, starting with
selected local files and then optionally adding supported provider metadata
with consent. Show a proposed names/stages/destinations mapping and let the
user accept, edit or exclude entries.
Never invent values for write-only/withheld records. Handle duplicate names,
differing scopes, partial permissions and provider conflicts explicitly.
A schema change is opt-in and previewed; no remote write is implied.

For an existing YAML document, preserve comments and unrelated settings. If
safe preservation cannot be guaranteed for a document's YAML features,
refuse the in-place edit rather than silently rewriting, dropping comments,
or changing meanings; offer a guided, explicitly confirmed safe migration
or alternative without making the user learn YAML. A migration must protect
the original, show what changes, and refuse ambiguous semantics. This needs
an explicit implementation choice and tests; plain serde deserialize/
serialize alone is not sufficient evidence.

### 3. Add, set, inspect and remove one secret

Provide an approachable guided workflow, tentatively `secretweaver add` and
single-secret management commands. Exact command names/flags are to be
finalized before implementation. The user can:

- define a name, stages and destination(s) without editing YAML;
- enter a value through a hidden prompt, provide it via stdin, generate one,
  or mark it unavailable and fill it later; never put secrets in argv,
  shell history, schema metadata, output or logs by default;
- see the exact proposed local and remote changes by **name**, stage,
  provider instance and provider scope, then explicitly confirm writes;
- inspect presence/readability without revealing a value; show an actual
  value only through an intentional, warned opt-in when it is readable;
- remove a definition separately from removing provider values. Remote
  deletion is an explicit destructive action naming every destination,
  requiring confirmation, and respecting each provider's capabilities.

The wizard must persist per-secret, per-stage destination choices. This
requires a reviewed schema/orchestration design: provider **instances**, not
just provider types, need stable unambiguous identity, including inherited
providers and multiple instances of the same type. Existing schemas with no
routing must retain their present behavior; a newly explicit route must
never silently fan out to other destinations. Explain older-client/schema
compatibility before introducing fields that older strict parsers reject.
Do not silently change existing `push` semantics or treat a write-only value
as unchanged merely because its name exists.

Provider writes are not a cross-provider transaction. Show partial success,
name failures, exit nonzero, and offer a safe retry/reconciliation path;
never claim rollback or atomicity. Noninteractive destructive operations
must require explicit targets and confirmation flags; absence of a terminal
must not imply consent.

### 4. Import CLI output or files; merge into a selected local file

Accept dotenv content from an explicitly selected file or standard input,
including output exported by a supported provider CLI **when it is actually
dotenv data**. Do not interpret arbitrary progress text, run arbitrary CLI
commands automatically, or assume a CLI can decrypt withheld secrets.

Preview key names and conflicts without values; let the user choose the
destination and a defined conflict policy (keep, overwrite selected, or
cancel). Preserve unrelated keys/comments and use the existing file-safety
rules; never overwrite an existing real value with withheld/masked text.
Do not modify the schema or push to remote destinations unless separately
requested and confirmed. Explain that local output contains secrets, and
check or warn about unsafe Git tracking/ignore state without silently
rewriting `.gitignore`. A backup, if requested, must itself be protected and
must not create an unexpected tracked copy of secrets.

For piped stdin, prompts must use a separate controlling terminal when
available, or require explicit noninteractive options; never consume secret
data as prompt answers. Source parse failure or a cancelled preview causes
no destination changes. Multi-key updates must not be advertised as an
all-or-nothing transaction unless the implementation actually guarantees it.

## Four additional essentials in this version

1. **Safe example generation.** Generate stage-appropriate `.env.example`
   files with names and safe empty/placeholder values only, never actual
   provider/local values or schema defaults/examples copied blindly. Preview
   and avoid overwriting an existing file without an explicit choice.
2. **Doctor.** Provide actionable local setup diagnostics and an explicitly
   opted-in remote read/connectivity check. Never create/update/delete test
   secrets. Report permission coverage as unknown where it cannot be proved
   read-only; do not print credentials. A shell adapter's commands are
   arbitrary and must not be executed automatically under a promise of
   read-only behavior.
3. **Per-provider drift/status.** Report each destination separately rather
   than treating the union of provider keys as complete. Distinguish
   missing/present/unknown and unreadable values; do not claim equal or
   unchanged for write-only values. Preserve existing `diff` exit behavior
   by default; introduce any CI-failing drift mode explicitly and document
   its exit codes. Relates to existing #16.
4. **Single-secret operations.** The guided add/set/inspect/remove journey
   in §3 is the fourth essential, not a second competing implementation.
   Respect unsupported provider operations and require separate confirmation
   for remote deletes.

No execution-with-secrets command in this iteration. Do not add new AWS,
Vault, or Vercel branch-scoped support under cover of onboarding.

## Cross-cutting safety and compatibility

- No hidden remote write, delete, production sync, or live-provider test.
  Remote discovery/health reads require an identifiable target and consent.
- Values and tokens never appear in generated YAML, source-controlled
  examples, logs, error messages, snapshots, shell arguments, or normal
  previews. Names and paths can also be sensitive; minimize and sanitize
  their display. No telemetry or background credential discovery.
- Preserve the existing withholding and placeholder rules; never copy a
  fake value over a real one. Fail closed on duplicate/ambiguous provider
  records, path/symlink issues, incomplete discovery, and provider errors.
- Review secret-file permissions, `.gitignore` behavior, backups, stdin,
  multi-line/quoted dotenv values, embedded control characters, and Windows
  and macOS terminal support. No secret is sent to the assistant or PR.
- Retain the established noninteractive CI behavior, current schema support,
  existing `push --dry-run`, and release security guards. Any intentional
  breaking change requires a specific review and migration plan.

## Batched execution and acceptance

See [`finish-local-first-0.2.md`](finish-local-first-0.2.md) for the current
branch baseline, detailed proposed decisions, remaining work, issue links and
verification requirements. Continue on the current task branch and batch work
to minimize review rounds; there is no PR for this branch yet. These are
internal milestones, not instructions to open new branches or PRs. The routing,
migration and Vercel safety contracts are approved as the implementation
baseline; resolve the remaining UI, editor and release decisions as noted there.
Then:

1. **Freeze the design and test contracts:** UI flows, routing/schema
   compatibility, destination identities, prompting and non-TTY behavior,
   merge/conflict/deletion rules, and failure/exit-code semantics. Prepare
   named regression tests and representative safe fixtures first.
2. **Build the shared safe core:** discovery adapters, names-only plan,
   schema-preserving editing, explicit routing and safe dotenv merge. Test
   legacy-schema compatibility before wiring all user interfaces.
3. **Implement guided flows and essentials together:** local-first init,
   existing-setup import, single-secret lifecycle, file/stdin import,
   example generation, doctor, and per-provider drift. Update CLI help,
   tutorials, reference docs and changelog in the same reviewable batch.
4. **Verify before proposing release:** full unit/integration and terminal/
   non-TTY tests; mock provider tests; security/redaction and partial-failure
   tests; schema/comment-preservation, dotenv round-trip and path tests;
   Windows/macOS/Linux coverage; all existing audit/release gates; real
   cargo-dist and platform builds. Fuzz replay and any approved live-provider
   re-runs remain separate RC gates. No live write without explicit
   maintainer permission for that run and target. GitHub CI remains the
   default; the non-Actions contingency has its own reviewed-amendment
   requirements in `release-contingency-73.md`.

Acceptance means a new user can complete the scenarios with no YAML edits;
all four essentials work; a user can retain an existing schema and comments;
no values or credentials leak; destination scope is explicit; denied or
withheld access is represented truthfully; no remote changes occur without
confirmation; legacy automation still works; and the full applicable
release evidence is recorded for the final candidate. Local-first regression
coverage must include:

- an empty project completes local setup without credentials, network calls,
  automatic dotenv creation, or any YAML editing by the user;
- selected existing dotenv files are read only after the user sees and
  approves their paths; names/stages are suggested without exposing or
  copying values into the schema;
- remote connection is offered **after** local setup and can be skipped;
  no remote discovery occurs without an explicitly selected target and
  consent, and no remote writes happen merely from finishing setup;
- when a remote is connected, withheld, denied and incomplete results are
  explained without being mistaken for empty or readable values; and
- CI/non-TTY behavior stays compatible and never waits for user input.

Until all applicable gates are met, release remains **NO-GO**.

## Decisions to settle before implementation

- Exact CLI names and noninteractive flags for setup, import, and single-key
  operations; especially TTY versus piped-stdin confirmation.
- Routing schema and stable provider-instance identifiers, plus how older
  binaries handle the extended schema. The desired behavior above is fixed;
  syntax and migration still need design/review.
- The precise confirmation and noninteractive flag syntax for the in-scope
  remote delete operation. Deletion is explicitly selected and supported
  only where the provider supports it; it is never part of ordinary add or
  schema removal.
- Which machines/alternative CI will cover Linux, Windows, Intel macOS and
  Apple Silicon runtime verification. An Intel Mac can help build the Apple
  Silicon target but cannot establish native runtime behavior by itself.

"This version" is interpreted as the in-progress v0.2.0: the full agreed
scope is planned before that release, without undoing the existing version
bump or treating prior-candidate checks as final evidence.
