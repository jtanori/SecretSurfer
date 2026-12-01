# Technical Requirements & Design (TRD)

Implementation-facing companion to the [FRD](frd.md). Where the FRD says
*what*, this says *how it's built today* and the constraints Phase 2+ work
inherits. Everything here is kept true to the code — if the code changes,
this file must change in the same PR.

## 1. Architecture Overview

Single Rust crate, library + binary. No services, no daemons, no network
code in the default path (Phase 2 adds provider HTTP behind the same trait).

```
src/
├── lib.rs               # library root (re-exports modules)
├── main.rs              # CLI binary (clap derive) — thin handlers over the library
├── schema/
│   ├── types.rs         # SecretWeaverSchema & co. (serde, IndexMap for order)
│   ├── parser.rs        # load_schema / parse_schema + self-validation
│   └── dependency.rs    # DependencyGraph (Kahn's algorithm), evaluate_requirements
├── providers/
│   ├── traits.rs        # SecretProvider, SecretValue, WriteResult, ProviderError
│   ├── mod.rs           # create_provider factory + resolve_against_schema_dir
│   ├── env_file.rs      # .env implementation
│   ├── github_actions.rs # GitHub Actions secrets (Phase 2)
│   ├── shell.rs         # user-defined sh -c commands, {{key}}/{{value}} (Phase 2, #14)
│   └── conformance.rs   # shared behavioral suite (capability-gated — see §6A)
├── engine/
│   ├── checker.rs       # validate_present/validate_stage → ValidationReport (format-independent)
│   └── orchestrator.rs  # multi-provider fan-out: push_all, merged views (FR-PRV-7)
├── stage/
│   └── resolver.rs      # Phase 2: inheritance_chain, effective requirements/providers/secrets (FR-SCH-6/7)
└── security/
    └── scanner.rs       # Phase 3: heuristic scanner, 0–100 score
```

Design rules:

- **Library is the product; the CLI is one consumer.** Every feature is a
  library call the CLI wraps.
- **No secret values in the schema model.** There is no struct field for a
  value anywhere in `schema::types` — that *is* the safety property.
- **Output formatting lives in `main.rs` only.** The engine returns
  `ValidationReport`; humans/machines get their views there.
- **All errors are exit-code `1`.** No exit code 2+, no panics on user input
  (dependency-free `anyhow`/`thiserror` split: libraries → `thiserror`,
  binary → `anyhow`).

### Local example generation

`example` derives names from the selected stage and inheritance requirements,
including conditional names, without provider reads or schema values. New files
require `--write` and exclusive creation. Existing files default to refusal;
explicit keep is a no-op, while merge and overwrite inspect bounded dotenv input,
reject malformed/duplicate entries and non-empty parsed values, and produce a
names-only preview. Merge preserves existing bytes and appends missing empty
entries; overwrite discards comments and formatting. Comments are not scanned
for secrets. Protected schema and configured dotenv paths are checked before
writing, with Unix inode checks for hard links. Unix updates use the existing
atomic-replacement helper and a pre-write stale-content check, not a CAS;
concurrent path/content changes can still race preflight. Non-Unix updates of
existing files are refused because the fallback is not hard-link-safe. See the
CLI reference for platform and partial-write limitations.

### Selected remote name discovery and output diagnostics

`discover` reads a bounded legacy-schema snapshot and previews inherited
remote scopes without network access. Terminal-only `--choose` binds the
selection and consent to that snapshot, its specific API base and one scope;
the provider is constructed only after confirmation. GitHub lists raw names
from exactly the chosen repository or configured environment; Vercel's
project-wide API response may contain values and other targets, which are
discarded/filter-selected in memory. Branch-scoped Vercel records are excluded.
Malformed, partial or ambiguous listings fail closed; names are never silently
mapped to schema IDs or written. HTTP redirects are disabled for both provider
clients and remote collection JSON is bounded to 8 MiB per response; this also
changes the behavior of legacy operations that relied on redirects or oversized
listings. API-base credentials, queries and fragments are not accepted in
discovery; non-loopback cleartext is refused.

Doctor's explicit `--example-output` and `--import-output` checks report unsafe
path preflights without reading the output or writing a probe. The example check
protects configured secret files as well as the schema; the import check allows
configured dotenv files but protects the schema. Unix asks the OS for
effective-user directory write/search access, which is advisory rather than a
safe-write guarantee; non-Unix access is unknown, with hard-link and path-race
limitations. See the CLI reference for precise exit and platform behavior.

### Explicit local value comparison

`diff --compare-from FILE --compare-to FILE` reads bounded, verified local file
snapshots and matches the destination to one effective dotenv provider; no
provider is constructed and no remote or shell adapter is contacted. Strict
name parsing rejects malformed or duplicate entries and undeclared source names.
It compares usable parsed values in memory and returns names-only categories;
empty/masked values are unknown. Stage-relevant missing names include conditional
requirements without evaluating them; missing source names make the report
incomplete. This is an opt-in legacy-schema mode, not route-aware or a write
plan. Files are read separately, and non-Unix hard-link and path-check limits
remain; see the CLI reference for the exact output and exit contract.

### Routed source snapshot planning

The draft-only routing planner can bind one strict, bounded dotenv snapshot to
its exact stage/secret/provider plan, retaining usable values privately in
memory and exposing only state and names to the preview. Empty, masked and
no-destination values are unavailable for a future consumer, even for local-only destinations;
this does not change legacy push. The preview reports those classifications and
checks declared per-value format, pattern, byte-length and enum constraints for
usable values with destinations. PEM remains permissive. It does not evaluate
stage-wide requirements, test provider impact, prove uniqueness, obtain write
consent or enable writes. The normal parser still rejects routed schemas.
Candidate routing documents are limited to 8 MiB, 25,000 routes and 100,000
destinations; source snapshots to 1 MiB and 4,096 keys. Planner and overlap
analysis also have independent bounds. See the CLI reference for the limits.

### Routing migration preview

The bounded offline migration planner proposes provider IDs and legacy fan-out
for all declared names. The optional terminal-only destination picker narrows
routes against the same in-memory proposal, including empty routes; numbered
menu entries are not persistent identities. Invalid, duplicate and ineffective
selections do not silently change a route. Cancellation or EOF discards the
proposal; neither the preview nor the picker writes YAML, constructs a provider,
or executes shell commands. IDs and selections are not saved. A separate
in-memory insertion witness verifies exact original byte ordering together with
candidate semantics; it does not prove comment attachment, YAML-construct safety,
staleness or authorization and is not connected to any writer. Schema editing,
route-aware operations and applying this migration remain unimplemented.

## 2. Key Type Contracts

- `SecretWeaverSchema { version, project, stages: IndexMap<_, StageConfig>, secrets: IndexMap<_, SecretDefinition>, groups }` — IndexMap preserves schema order in output.
- `ProviderConfig` — internally tagged enum (`#[serde(tag = "type")]`) with
  explicit per-variant renames (`env_file`, `github_actions`,
  `aws_secrets_manager`, `hashicorp_vault`, `vercel`, `shell`).
  `display_name()` renders an instance for `info` (e.g. `env_file (.env.local)`);
  the YAML `type` tags are unchanged (ADR-0003).
- Stage inheritance (FR-SCH-6/7) — `stage::resolver`: `inheritance_chain`
  (base first, the stage itself last; cycles and unknown stages error),
  `effective_requirements` (`Required` wins over `Optional`),
  `effective_providers` (the whole chain's providers, base first and child
  last; an error naming the stage when the chain declares none) and
  `effective_secrets` (declaration order, `(name, is_required)`). A stage
  with `inherits_from` may omit `providers`; the parser rejects a chain
  without any provider. Multi-provider commands use the effective chain
  (base first, child last); for `push` without `--from`, the input defaults
  to the first `env_file` in the nearest stage that declares one, searching
  from the requested stage toward its ancestors, and to `./.env` only when
  the chain has no `env_file` provider.
- `ValidationIssue` (enum) — `Missing | ConditionalMissing | SkippedDueToDependency | InvalidFormat | PatternMismatch | TooShort | TooLong | InvalidEnum`.
  `is_error()` is true for everything except `SkippedDueToDependency`.
- `SecretProvider` (async trait): `health_check`, `get`, `get_all`, `set`,
  `delete`, `exists`, `list_keys`, `set_many` (default: sequential set).
  `list_keys` never returns values. `capabilities()` is required and
  returns `ProviderCapabilities { can_read_values, can_list_keys,
  can_delete, supports_scoping }` (FR-PRV-9, ADR-0018). When
  `can_read_values` is `false` (GitHub Actions) presence is still
  enforced, format/pattern/length checks are skipped, and `pull` is
  refused before any network call.

## 3. Validation Pipeline

```
parse_schema (YAML → reject unknown keys → types)
  → validate_schema (version, stages exist, enum/regex/length/groups, inheritance acyclic,
                     every chain has a provider — FR-SCH-7)
  → DependencyGraph::build (unknown refs + cycles)
  → provider.get_all()                      # present values
  → evaluate_requirements                    # deps-aware missing/skips/conditionals,
                                            # inheritance-expanded (base-first)
  → check_format + pattern + length + enum  # for present values only
  → ValidationReport { issues, counts, passed }
```

Conditions (`required_when`) evaluate against *present values only*; an
absent flag secret reads as false (fail safe). The evaluator supports
`NAME == value`, `NAME != value`, `NAME exists`, `NAME not_exists`; anything
else is false.

## 4. Error Model & Exit Codes

- `thiserror`-typed errors per module (`ProviderError`, `DependencyError`),
  `anyhow` with context at the CLI boundary (`load_schema(...).context(...)`).
- Exit codes: `0` pass, `1` any failure (schema error, unknown stage, I/O,
  validation errors). `--strict`: warnings also yield 1.
- `github-actions` format emits `::error`/`::warning` annotations; `json`
  emits structured reports (see FR-CLI-10 and cli-reference.md).

## 5. Environment & Paths

- Provider `env_file.path` (relative) resolves against the **schema file's
  directory** (`providers::schema_dir_of`). Absolute paths untouched.
- `push --from`, `pull --output`, and `-c --config` are CWD-relative.
- `pull` default output `<schema_dir>/.env.<stage>` — for env_file stages
  this rewrites the provider's own file (idempotent self-rewrite, quoting
  normalized).

## 6. .env Provider Semantics

- Lines `KEY=value`; `#` comments and blanks skipped; optional matching
  surrounding quotes.
- `export KEY=value` prefix honored on read and preserved on write.
- Unquoted values cannot contain a `#` preceded by whitespace — it starts an
  inline comment (`KEY= # note` reads as empty). A `#` not preceded by
  whitespace (or at position 0) is part of the value.
- Double-quoted values unescape `\`, `\"`, `\n`, `\t`, `\r` on read; writes
  escape identically and always emit single-line entries. Raw multiline
  double-quoted blocks on disk are read (Phase 2 hardening).
- Values containing whitespace, `#`, `=`, quotes, or control characters are
  written double-quoted with escapes; reads unescape (escape-aware
  closing-quote scan).
- Writers always emit `# Managed by SecretWeaver` header + entries; parents
  created as needed.
- Read-modify-write per `set` — not atomic via rename; acceptable for MVP,
  revisit with a lockfile (`.secretweaver.lock`) in Phase 3 for concurrent
  writers.

## 6A. GitHub Actions Provider Semantics

- **Phase 2 completion (#8).** The provider adopts the capability
  contract (ADR-0018) and works under the orchestrator: in a mixed
  `env_file` + `github_actions` stage, `push` writes to both providers,
  `pull` reads the `env_file` values only (write-only keys are withheld,
  never placeholder-written), and merged views mask the GitHub keys —
  pinned end-to-end through the binary by
  `push_writes_both_github_and_env_file` (`tests/cli/multi_provider_tests.rs`).
  A live push to a real repository secret and a real environment secret
  is recorded on issue #8.
- Token from the environment variable named by `token_env_var`
  (default `GITHUB_TOKEN`) — never from the schema. Missing/empty →
  actionable `ProviderError::Auth` (CI example included).
- `repository: "owner/repo"` validated at construction; `SW_GITHUB_API_URL`
  overrides the API base (GitHub Enterprise Server, e.g.
  `https://ghe.example.com/api/v3`).
- Values are **write-only** (sealed-box encryption, `crypto_box_seal`,
  keypair fetched from the `public-key` endpoint per scope). `get`/`get_all`
  return `****` placeholders with `write_only`/`masked` metadata;
  `capabilities()` reports `can_read_values: false` (plus `can_list_keys`,
  `can_delete` and `supports_scoping`); the conformance suite runs its
  capability-gated subset and skips value round trips (see
  `conformance.rs` docs) — wire-level tests use a mock HTTP server.
- Scope resolution (ADR-0013): per-secret
  `provider_options.github_actions.scope` ∈ {`repository`, `environment`}.
  Default: `environment` when the stage provider sets `environment:`,
  else `repository`. `scope: environment` without a stage-level
  `environment:` fails fast with an actionable error (before any HTTP
  call). `key_name` overrides the provider-facing name; `list_keys`
  reverse-maps back to schema keys, and `diff` compares schema keys.
  Duplicate effective names across secrets are a construction-time error.
  Secret names must match `[A-Za-z_][A-Za-z0-9_]*` and must not start with
  `GITHUB_` (validated at construction and on the wire).
- `WriteResult`: 201 → `Created`, 204 → `Updated` (PUT).
- `exists` → GET returns 200/404. `delete` → 204/404. `list_keys` merges
  the scopes actually in use (repository + environment when mixed).
- Error mapping (all actionable): 401 → `Auth` (token validity, CI
  `env:` hint); 403 → `Auth` (permission remediation — the automatic
  GITHUB_TOKEN cannot manage Actions secrets; fine-grained PAT *Secrets
  (read and write)* or classic PAT `repo` scope; rate-limit message
  detected and called out); 404 → `NotFound` (repository/environment
  spelling, hidden resources, token visibility); 422 → `Validation`
  (secret-name rules). List endpoints follow `Link` pagination
  (`per_page=100`).
- `validate` on a github_actions stage makes HTTP calls (`list` endpoint)
  and needs a working token; presence/dependency logic applies, value
  checks are skipped. `push --dry-run` performs **no** provider calls and
  needs no credentials; its plan prints effective scope and key name.
  `pull` is refused up front with guidance.

## 7. Compatibility Policy

- **Schema format version (`version: "1"`) is versioned independently of the
  crate's SemVer.** Format `"1"` is stable for the foreseeable future; any
  breaking format change ships as `version: "2"` with a migrator and at
  least one minor crate release of overlap. Unknown keys are **rejected**
  since ADR-0012 (Phase 2): a YAML tree walk validates every level with a
  precise error path before serde sees the document. This is a hard parse
  error, by decision — typos must not silently no-op into an insecure CI
  gate.
- **CLI contract**: flag names, exit codes, and output-format keys are
  public API from v1.0.0; pre-1.0 they may change with a changelog note.
- **MSRV**: Rust 1.89 (`rust-version` in Cargo.toml), CI advisory job.

## 8. Dependencies Policy

Allowed: clap (derive), tokio, async-trait, serde/serde_yaml/serde_json,
indexmap (ordered maps + serde), regex, url, base64, thiserror, anyhow,
colored, rand 0.10, uuid (v4). Dev-only: tempfile, assert_cmd, predicates.
Anything else requires an issue + justification (binary size, audit surface).
No `openssl-sys` in Phase 1 (Phase 2 cloud providers may pull it — then §
setup gains OpenSSL prerequisites).

## 9. Security Model

- No values in the schema; values held in plaintext `.env` locally (classic
  dotenv semantics, like every other tool in this space) — document, don't
  pretend otherwise.
- Masking by default (`list`/`validate`/`info`), `--show-values` is the only
  bypass.
- `.env` files are gitignored at the template level; CI includes a
  schema-aware scan job (Phase 3) to *detect* committed values.
- Phase 3: heuristic scanner, policies, rotation, audit — see
  [security.md](security.md).

## 10. Testing Architecture

See [testing.md](testing.md). Unit tests live next to the code
(`#[cfg(test)]`), CLI integration in `tests/cli/` (one binary per stage via
`main.rs` shims), end-to-end in `tests/e2e/`, fixtures under `tests/fixtures/`.
The provider conformance suite (`src/providers/conformance.rs`) is shared,
capability-gated and returns its failures: every provider runs the checks
its `capabilities()` declare (FR-PRV-9, ADR-0018 — see §6A) and must pass
them all.

## 11. Known Limitations (honest list)

- env_file: not atomic via rename (read-modify-write); locking is Phase 3.
- GitHub Actions: supported since Phase 2 (write-only; presence semantics
  only). AWS/Vault/Vercel parse but are rejected at runtime. Shell is
  supported (#14): `sh -c` command templates with `{{key}}`/`{{value}}`
  substituted as quoted shell words, a defined exit-code contract (pull/
  exists: exit 1 = not present, anything else = error; push/check: any
  failure = error with exit code), verbatim stdout values, a required
  `list_command`, and a 30-second command timeout.
- GitHub Actions `validate` needs network + token; presence-only, values
  are never read (they cannot be).
- Stage inheritance is wired into `validate`, `list` and `diff` (base-first
  effective requirements; `required_when` stages expanded through the chain).
  Providers inherit too (FR-SCH-7) and every stage command now runs through
  the multi-provider orchestrator (#15, FR-PRV-7): `push` writes to all
  providers (a failing provider is reported by name and the command exits 1),
  `list`/`diff`/`validate` read the merged view (later providers override
  earlier ones; write-only providers contribute masked placeholders), and
  `pull` merges the readable providers only — it never reads from a
  write-only provider. `validate` reads the merged view (plan decision D2,
  `plans/phase-2-completion.md`).
- Scanner: heuristic only — flags patterns, proves nothing; advisory until
  Phase 3 wires enforcement.
- No file watching, no daemon, no network in the default path.
