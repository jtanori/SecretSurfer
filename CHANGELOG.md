# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- An engineering workflow/blocker matrix, YAML editor assessment and
  self-built alternative sizing, and a platform testing guide covering native
  systems and virtualization limits. These are plans and procedures, not
  release or platform test evidence.
- A draft-only routing validator and names-only write planner check provider
  IDs and explicit per-stage routes without constructing providers or writing.
  A bounded advisory flags obvious overlapping destinations but cannot prove
  others distinct. `push --dry-run --from FILE` binds one source snapshot to
  selected targets, identifies empty/masked inputs and checks applicable declared
  per-value constraints without provider reads; routed writes remain disabled.
  `migrate-routing` previews legacy fan-out and
  can narrow selections in memory, but cannot apply them. An insertion-witness
  verifier checks original bytes and candidate semantics in memory; it is not a
  schema writer or proof of comment/construct safety.
- An opt-in Vercel provider API previews record impact and revalidates before a
  confirmed mutation. Retargeting needs separate confirmation and deletes
  refuse out-of-scope targets. This API is not connected to CLI writes; legacy
  provider operations retain their current behavior.
- Interactive `init` provides local-only guided setup, optional selected dotenv
  name discovery, editable required/optional stages, explicit format hints, and
  a values-free schema preview; nonterminal and `--ci` invocations continue to
  create the existing starter template. Remote setup and existing-schema editing
  in the wizard are not implemented yet.
- `import-env` previews or explicitly merges a file or stdin containing dotenv
  data into a selected local file, with explicit conflict handling and mask
  protection; it never contacts providers or changes the schema.
- `import-env` refuses Unix hard-link aliases of the schema; on non-Unix,
  modifying an existing destination is preview-only until hard links can be
  protected safely. New files and unchanged imports remain supported.
- `diff --compare-from FILE --compare-to FILE` explicitly compares two local
  dotenv snapshots for one configured stage provider and reports names only;
  empty/masked values and missing source requirements are incomplete.
- `migrate-routing --choose-destinations` interactively narrows proposed
  routes for a local names-only preview; no choices or schema changes are saved.
- `example --stage` previews a values-free dotenv example; `--write` creates
  a new file without overwriting an existing one by default. Explicit keep,
  merge and overwrite choices preview existing-file changes; Unix merge and
  overwrite refuse non-empty existing values, while non-Unix updates remain
  preview-only until hard-link-safe replacement is available.
- `discover` previews configured remote scopes offline; terminal-only
  `--choose` explicitly confirms one GitHub or Vercel names-only read. No
  schema mappings are saved and Vercel may return values that are discarded.
- `doctor --stage` checks local setup and optionally checks configured GitHub
  and Vercel project connectivity with `--check-remotes`. Secret permissions
  remain unknown; shell commands are never run. It also inspects PATH for
  SecretWeaver, Git and Rust candidates without executing them; Rust version
  remains unknown. `--example-output` and `--import-output` offer no-write
  path checks and advisory Unix directory-access checks. JSON is available.
- `diff --per-provider` reports stage-relevant names per provider and scope;
  remote reads require `--include-remote`, unknown states fail the report,
  and values are never compared.

### Fixed

- Updated `url` to 2.5.9 and `form_urlencoded` to 1.2.3 in response to
  RUSTSEC-2026-0592, which affects nested `blob:` URL origin handling. The
  audit gate remains enabled and passed on commit `3b7dc33`; later and final
  commits still require their applicable checks.
- CI formatting and Clippy jobs install their components for the repository's
  pinned Rust toolchain, including the arena-branch formatting helper. The
  separate dependency-audit gate remains in force.
- GitHub and Vercel clients no longer follow HTTP redirects, preventing
  credential-bearing requests from being forwarded to an unreviewed endpoint.
  Configure the final API base explicitly. Remote listing responses are now
  bounded and oversized collections fail closed.
- **Release workflow provenance and CI configuration** (#73): set the
  source-date epoch before building, include every uploaded asset and each
  target's build-input record in `SHA256SUMS`, and define the release-derived
  `dist` Cargo profile. Opt the CLI into cargo-dist without enabling crates.io
  publishing, use npm-compatible gzip archives on every platform, and correct
  misplaced toolchain inputs in the CI workflow. The isolated regeneration
  gate checks the patched workflow even though cargo-dist's raw CI freshness
  check is disabled. These changes do not by themselves satisfy the remaining
  release gates.

- **A stored form returned by a provider is never treated as a value** (#8
  live findings): Vercel serves each record's *stored form* — `****` mask
  text under value-masking, an empty string for `sensitive` values it will
  never return, and the undecrypted base64 envelope for `encrypted` values
  a token cannot decrypt. SecretWeaver now classifies all of these as
  write-only instead of readable: `pull` can no longer write `****`, an
  empty string, or a stored envelope over a real local value, and
  `validate` no longer format-checks them. Only a `plain` value (whose
  stored form *is* its value) or a genuinely decrypted read is a value.

- **`validate` no longer echoes a rejected secret value** (#102, SW-01).
  `invalid format` and `invalid enum` issues reported the value they
  rejected — in human output, in `--format json` and in
  `--format github-actions`, which put a `sensitive` secret's contents in a
  CI log. Issues now carry a length descriptor only (`value redacted:
  len=N`); a short hash is deliberately not reported, because a hash of a
  low-entropy secret is a verification oracle for anyone holding the log.
  One `format_issue` change covers all three output formats.
- **`list` masks a `sensitive: true` schema `default:`** (#103, SW-02).
  `list` printed `default:` values unmasked regardless of `sensitive`, so a
  default used as a placeholder-holder leaked the way a value would. A
  sensitive default now renders `****` like any value, and `({default})`
  with `--show-values`; non-sensitive defaults are unchanged.
- **`env_file` writes are atomic and never follow a symlink** (#107, SW-06).
  A write followed symlinks and could be torn by a crash. The file is now
  written through a directory-fd walk from a trusted root — every ancestor
  opened `O_NOFOLLOW`, the leaf created `O_EXCL` inside the verified parent
  with mode 0600 and committed by `rename`, so a symlinked ancestor fails,
  a reader never sees a partial file, and an existing file keeps its own
  mode. The parent directory is `fsync`ed after the rename, so a reported
  success is durable.
- **`env_file` rewrites preserve comments, order and formatting** (#108,
  SW-07). A rewrite reformatted the whole file, dropping user comments and
  reordering entries. It is now an in-place merge: comments, blank lines and
  order are kept, an existing key's own line is rewritten in place
  (preserving `export`), deleted keys' lines are removed, new keys append,
  and the managed header stays first exactly once. Duplicate keys are now a
  parse error naming both line numbers instead of being silently collapsed.
- **`github_actions` rejects an invalid runtime key before any request**
  (#106, SW-05). A key taken from the schema reached the URL path
  unvalidated (path traversal, query injection). `set`/`get`/`delete`/
  `exists` now validate the key and percent-encode the path segment at the
  request boundary, erroring before any HTTP call.
- **`push` refuses undeclared source keys by default** (#106, SW-05). A
  source carrying keys absent from the schema now fails before any write,
  naming the keys; `--allow-undeclared` deliberately opts out of schema
  enforcement.
- **Provider errors carry no remote free text** (#109, SW-10). Error bodies
  were embedded verbatim in output. Failures now render
  `{provider} {op} failed: HTTP {status} (request id {id})` plus local
  guidance — no raw body, no structured `message` — and the request id is
  itself redacted and bounded, because it is response-controlled data.
- **GitHub Actions and terminal output are escaped** (#104, SW-03). Output
  reached workflow commands and the terminal unencoded, so a schema value
  containing a newline could inject a workflow command and control
  sequences could reach the terminal. Every user-controlled string is
  sanitized (C0 controls, DEL and C1 replaced by `?`) *before* layered
  workflow-command message encoding (`%` then CR/LF).

### Added

- **Independent v0.2.0 security and release-readiness audit**:
  `docs/engineering/security-audit-2026-11-v0.2.0.md` records a NO-GO decision
  at `9f0edbe`, eleven findings (SW-01…SW-11) with fixes and acceptance
  criteria, the coverage matrix and the release gate. Findings are tracked as
  #102…#110, #73 and #7.

- **Chainable merge guard and pinned supply chain** (#7, #73, SW-08/SW-09).
  `release.yml` is a cargo-dist 0.22.0 workflow with a **build-and-upload-only**
  publish step: it never creates, publishes or undrafts a release (the
  generated undraft is struck by `release-workflow-gate.patch`), and
  fail-closed `isDraft` guards bracket the upload. A `dist plan` PR check and
  `scripts/tests/release-workflow-gate-test.sh` enforce it, the latter
  regenerating the workflow and requiring the result byte-identical to the
  committed file. Every external action is pinned to a full commit SHA
  (`scripts/check-action-pins.sh`, with `VERIFY_PINS=1` resolving each SHA
  through the API), and `main-guard` plus a local pre-push hook add the merge
  tripwires.
- **`check --format github-actions`** emits one annotation per issue (error
  for a REQUIRED failure, warning otherwise), escaped per SW-03.

- **Vercel provider** (#13, FR-PRV-5, FR-PRV-1): project env variables
  through the Vercel REST API. `push` creates/updates variables as type
  `encrypted` for the configured targets (default production, preview,
  development) using the API's edit call — an update never deletes the
  variable first and never downgrades a stricter type (`sensitive`/
  `secret` records keep their write-only protection). Values are readable
  only where Vercel returns them decrypted (`plain`, and `encrypted` via
  the decrypting read); withheld values are skipped by `validate` and
  `pull` (with a warning naming the provider — a placeholder is never
  written to a file a later `push` would send over the real secret;
  `pull` deletes stale placeholder lines from earlier runs but never a
  real local value for a withheld key; `push` writes a value only if it
  is a real secret — mask text is refused everywhere and empty values
  (padded or not) wherever a value is being protected, so an
  `env_file`-only stage still writes its supported empty values —
  classification trims, the written value is never altered; the skip
  line names the reason per key, and a source whose every value is
  unwritable fails with exit 1 rather than writing nothing). New schema
  field `token_env_var` (default `VERCEL_TOKEN`); the token comes from
  the environment, never from the schema. `SW_VERCEL_API_URL` overrides
  the API base URL. One record per key (exact target-set match wins;
  contested keys error naming the record ids); branch-scoped records
  (`gitBranch`) are never managed — a push creates a project-wide record
  instead of retargeting one; truncated env lists fail loud
  (`pagination.next`); a record that disappears mid-read errors rather
  than answering "absent"; ids are percent-encoded in URLs. Errors carry
  Vercel's `x-vercel-id` request id with actionable 401/403/404
  guidance.
- **Shell provider** (#14, FR-PRV-1): user-defined `push_command`/
  `pull_command` (+ optional `check_command`, `list_command`,
  `exists_command`, `name`) run through `sh -c`, with `{{key}}` substituted
  as a **complete quoted shell word** (the substitution cannot inject shell
  syntax) and the secret value delivered on the command's **standard input**.
  Inline `{{value}}` substitution is **not** available: it is a configuration
  error, because a value in a command template is a value in the child
  process's argv, readable by any process on the machine (#105, SW-04).
  Exit-code contract: a
  failing `pull_command` means "not present"; a failing `push_command` or
  `check_command` errors reporting the exit code; a hanging command is
  killed after 30 seconds and reported. `pull_command`/`exists_command`
  answer "not present" only on exit status 1 (or empty stdout for `pull`);
  any other failure — a missing binary (127), a broken backend (2+) — is an
  error rather than a silent absence. `pull_command` stdout keeps its own
  leading/trailing whitespace and extra lines (only the final newline is
  removed), `exists_command` matches its answer case-insensitively, a
  placeholder with no value to fill it is a configuration error,
  substitution is a single pass (a key containing `{{value}}` is never
  re-expanded), every `{{…}}` other than `{{key}}`/`{{value}}` is passed
  through for other template engines, a timeout kills the command's whole
  process group (backgrounded children no longer outlive it), and
  `list_command` is required because the merged read
  commands list keys before reading values. Secret values are redacted from
  error output. `delete` is unsupported (`can_delete: false`).

- **Multi-provider orchestration** (#15, FR-PRV-7): every stage command
  runs the stage's effective provider chain (base first, child last)
  through a new `engine::orchestrator::Orchestrator`. `push` fans out to
  all providers (`push_all` — a failing provider is reported by name and
  the command exits 1 after all were attempted); `pull` merges the
  readable providers only (never reads a write-only provider); `list`/
  `diff`/`validate` read the merged view — later providers override
  earlier ones, but a masked placeholder never overrides a readable
  value, and keys only a write-only provider holds appear as masked
  `***` placeholders. `push` without `--from` defaults its source to the
  nearest configured `env_file` — searched from the requested stage
  toward its ancestors, at any position within a stage's provider list —
  with `./.env` only as the fallback when no stage configures one. `validate` reads the merged view (plan decision D2,
  `plans/phase-2-completion.md`). Provider construction failures are
  skipped with a named `⚠` warning and a stage with no usable provider is
  an error; because a skipped provider hides part of the stage, `validate`,
  `diff` and `pull` then fail naming it instead of reporting on the
  remainder, `list` keeps its table but marks the output incomplete, and
  `push` exits 1 rather than report success for the providers it reached.
  A single-provider stage behaves exactly as before.

- **Stage provider inheritance** (#72, FR-SCH-7): `effective_providers`
  (the whole chain's providers, base first and child last; an error naming
  the stage when the chain declares none) and `effective_secrets`
  (`(name, is_required)` in declaration order) join the resolver. A stage
  with `inherits_from` may omit `providers`; single-provider commands fall
  back to the nearest ancestor's provider, and `check` rejects a chain
  without any provider. `info` shows each provider's `display_name()` and
  the parent stage (`staging ← base`).

- **Provider capability contract** (#71, ADR-0018): `ProviderCapabilities`
  (`can_read_values`, `can_list_keys`, `can_delete`, `supports_scoping`) and a
  required `capabilities()` on `SecretProvider` replace `values_readable()`;
  the shared conformance suite is capability-gated and returns its failures.

- Documented the agent-assisted code review and promotion workflow, including
  readiness, review, branch synchronization and post-merge verification (#66).

- **Local equivalent of CI** (`scripts/ci-local.sh`): runs the commands of
  `.github/workflows/ci.yml` (fmt, clippy, build, test, CLI smoke test, doc,
  MSRV, audit; `--release` for the release-profile job) and prints a Markdown
  summary to paste into a pull request. A step whose tool is missing is
  reported as `SKIP`, a step that ran in part as `PARTIAL`; `--strict` fails
  on both. `--help` also prints the commands that bring the checkout up to
  date before the checks run, for the branch it is on: `main` or a feature
  branch. It does not replace CI. See
  `docs/engineering/development.md#the-ci-checks-locally`.
- **Offline builds for agent sandboxes** that cannot reach crates.io:
  `scripts/crates-snapshot.py` (run on a machine with internet access) pushes
  the archives that `Cargo.lock` pins, each verified against the lockfile
  checksum, as the branch `crates-snapshot/<hash>`;
  `scripts/agent-sandbox.py` installs a pinned Rust 1.97.0 from PyPI, verifies
  and unpacks that snapshot and runs cargo without network, without
  credentials and on a read-only filesystem. One toolchain, no rustdoc, no
  cargo-audit: development evidence, not CI. See
  `docs/engineering/development.md#building-without-cratesio-agent-sandboxes`.

- `secretweaver completions <bash|zsh|fish|powershell|elvish>` prints a shell
  completion script to stdout. Generated at runtime from the live `clap`
  definition (new dependency: `clap_complete`), so completions never drift from
  the installed version's commands and flags. Install snippets for every shell
  are documented in `docs/engineering/development.md#shell-completions`.
- **Schema strictness** (#24, ADR-0012): unknown keys anywhere in
  `secretweaver.yaml` are a hard parse error with a precise path
  (`secrets.DATABASE_URL: unknown field 'requied'`). Covers root, `project`,
  `stages`, per-provider config, `required_when`, `generate`,
  `provider_options`, `groups`.
- **`provider_options`** (#9, ADR-0013, FR-PRV-6): `scope` (`repository` /
  `environment` for `github_actions`) and `key_name` overrides per secret,
  keyed by provider type; validated at parse; `info` prints effective
  overrides; `SecretDefinition::options_for` / `provider_key_name` helpers.
- **Stage inheritance wired into the CLI** (#10, FR-SCH-6): `validate`,
  `list` and `diff` resolve `inherits_from` chains base-first; dependency
  evaluation and `required_when` expand through the chain. Integration tests
  cover a 2-level chain.
- **`.env` provider hardening** (#17, FR-PRV-8, FR-PRV-2): `export KEY=value`
  read+round-trip, unquoted inline ` #` comments, multiline values via
  double-quoted blocks (raw newlines and `\n` escapes), quoted values with
  trailing comments. Conformance suite gained a special-characters round
  trip.
- **GitHub Actions provider** (#9 (consumer) + #8, ADR-0017, FR-PRV-4,
  FR-PRV-1): repository and environment secret scopes, client-side sealed-box
  encryption (`crypto_box_seal` via libsodium), `exists()` probe, masked
  write-only `get_all()`, `list_keys()` reverse-mapping `key_name` overrides,
  and mixed-scope listing with `Link`-header pagination. `push --dry-run`
  prints the effective plan (`scope · KEY`) without credentials. Auth via a
  PAT exposed through `GITHUB_TOKEN` (or `token_env_var`) — the automatic
  `GITHUB_TOKEN` cannot manage Actions secrets; `SW_GITHUB_API_URL` selects
  an enterprise endpoint. Environment secrets use the
  `/repos/{o}/{r}/environments/{name}/secrets` endpoint family.
  Scope resolution: per-secret `provider_options.github_actions.scope`,
  defaulting to the stage provider's `environment:` (repository otherwise);
  `scope: environment` without a stage-level `environment:` fails fast.
  `validate` on a github_actions stage needs a working token (presence
  semantics; value checks skipped); `pull` is refused with guidance.
  Wire-level tests run against a mock HTTP server that decrypts the
  sealed box; errors for 401/403/404/422 carry remediation hints.

- CI caching with `Swatinem/rust-cache@v2` in every job that invokes cargo
  (#26, ADR-0014): one shared key per artifact family (`debug`, `clippy`,
  `check-<toolchain>`, `release`, `audit`) with exactly one writer per key, the
  compiled `cargo-audit` binary cached and version-pinned, and a
  cache-hit/timing report in every job summary.
- `rustfmt.toml` (edition 2021, rustfmt default style) and a documented
  formatting policy in `CONTRIBUTING.md` (#28, ADR-0015).
- `cargo audit` exceptions policy (#29, ADR-0016): the
  `security/audit-exceptions.toml` registry (advisory, crate, kind, action,
  owner, rationale, added/expires, tracking), the machine-readable
  `.cargo/audit.toml`, and `scripts/check_audit_exceptions.py`, which fails on
  malformed or expired records and on drift between the two files.
- Property-based tests (`tests/property`, proptest — #27): the dependency
  graph, the requirement evaluator and the `.env` provider are now checked
  against independent oracles. A cyclic graph is never reported as acyclic (or
  vice versa), a topological order respects every edge and is a fixpoint,
  `read(write(x)) == x` for generated keys and values, dependency skips stay
  warnings (FR-VAL-6), and unsupported condition shapes fail safe. Failures
  shrink automatically and replay from committed `proptest-regressions/` files.
- Schema fuzzing (`fuzz/`, cargo-fuzz — #53): `parse_schema` drives arbitrary
  bytes through the parser and asserts a serialize → parse fixpoint;
  `graph_model` drives an `arbitrary`-derived graph model through the
  dependency-graph invariants. The seed corpus is committed and fixture-derived
  (`scripts/fuzz_seed.sh`), and CI fails if it drifts from `tests/fixtures`.
- `scripts/fuzz.sh` (runs against a scratch copy of the corpus, so the
  committed seeds stay clean) and `.github/workflows/fuzz.yml`: weekly short
  run, dispatchable long run, and a smoke run when `fuzz/**` or `src/schema/**`
  change. The deterministic half is blocking — the targets compile, the
  requested target exists, the corpus matches the fixtures, and every committed
  seed replays without crashing a target (`scripts/fuzz.sh --replay-corpus`);
  the timed exploratory run is advisory, with annotations, a job summary and
  uploaded crash artifacts. Splitting them is what stops a broken seed from
  hiding behind `continue-on-error`.
- Docs: `docs/engineering/testing.md` gained "Property-Based Testing" and
  "Fuzzing" sections; `CONTRIBUTING.md`, `docs/engineering/development.md`,
  `docs/README.md` and `fuzz/README.md` point at them.

### Changed

- **Phase 3/3.2 backlog applied**: the evaluation of the Phase 3 and Phase 3.2
  proposals (`plans/phase-3-fully-featured.md`) became the backlog on GitHub —
  milestone `Phase 3.2 — Provider expansion (v0.3.x)`, issues #78…#85, the
  rewritten bodies of #31…#36 and a note on #11/#12. Roadmap and FRD updated
  to match.

- Dependabot: major version bumps are excluded from the `rust-dependencies`
  group (`update-types: ["minor", "patch"]`) so breaking bumps land as
  individual reviewable pull requests instead of grouped ones (the
  `rand` 0.8 → 0.10 port churn was the trigger; recovered from session
  branch `arena/0b420145`).

- `stage::resolver::resolve_inheritance` is renamed to `inheritance_chain`
  (#72) — same semantics (base first, the stage itself last; cycles and
  unknown stages rejected).

- **Phase 2 re-scoped to "Environment Featured"**
  (`plans/phase-2-environment-featured.md`): v0.2.0 is the Shell, Vercel and
  GitHub Actions providers, provider capabilities, provider inheritance and
  multi-provider orchestration. AWS Secrets Manager, Vault, diff expansion and
  `doctor` move to the new Phase 2.1; the npm wrapper, cargo-dist, the Docker
  image, the composite Action and release-plz move to milestone 4, so v0.2.0
  is released with the manual procedure. Backlog and documentation only, no
  code change: `scripts/phase2-backlog.py` applies it to the GitHub issues and
  milestones, and the roadmap, FRD, README and the phase labels in the user
  docs follow.

- **Promotion procedure, temporary exception**: while GitHub Actions cannot
  start jobs (billing, since 2026-11-11), the summary table of
  `scripts/ci-local.sh --strict` is accepted as merge evidence in place of the
  CI checks. CI must run on `main` and pass before v0.2.0 is tagged. See
  `docs/engineering/review-and-promotion.md`.

- Updated Rust dependencies and adapted secret generation to the rand 0.10 API.

- FRD/TRD/schema-reference updated for the above; ADR-0012, ADR-0013,
  ADR-0014, ADR-0015, ADR-0016 and ADR-0017.

- CI also runs weekly on the default branch: it surfaces advisories published
  since the last push and keeps the shared caches warm. Workflow permissions
  now default to `contents: read`.
- `audit` is a required status check next to `build-and-test`
  (`scripts/branch-protection.json`), and `cargo audit` is pinned to
  `CARGO_AUDIT_VERSION` 0.22.2 (declared on the `audit` job, not the workflow,
  so bumping it rotates only that job's cache) for reproducible results. The
  single live informational advisory (RUSTSEC-2024-0449, `unsafe-libyaml`
  unmaintained via `serde_yaml`) is acknowledged, not suppressed: no advisory
  is ignored today.
- CI: the `lockfile` job now re-resolves a `Cargo.lock` that no longer
  satisfies `Cargo.toml` (a minimal update via `cargo fetch`, keeping
  every already-locked version) and commits the result — otherwise the
  `--locked` jobs (MSRV, release) fail on any dependency change until
  somebody with a working toolchain re-commits the lock by hand.
- `proptest` is pinned to `~1.12` deliberately: it is the first release built
  on the rand 0.10 line this crate uses, so it adds no second rand tree to the
  dev-dependency graph. proptest <= 1.11 is built on rand 0.8/0.9 and would.
  Moving off `~1.12` means moving `rand` with it — review both together.

### Fixed

- `.env` parser no longer panics on multi-byte UTF-8 lines (e.g. `# ────`
  dividers) — `strip_export_prefix` slices only at char boundaries.
- Empty values before an inline comment (`KEY= # placeholder`) read as `""`;
  inline comments also split on tabs (`KEY=value\t# note`).
- `iter_entries` in the unknown-key walker rejects non-string map keys
  instead of silently skipping them; explicit `null` `scope`/`key_name` in
  `provider_options` are treated as absent.
- `info` prints `provider_options` deterministically (sorted); `validate`
  human output shows `required_when`-gated secrets that have findings
  (tagged `conditional`); `list` honors inherited per-stage `default`
  values (child wins, else nearest parent); `info` shows effective
  provider keys (`key=…`, `scope=…`).
- Docs: Scenario D GitHub Actions example corrected (`environment` lives on
  the stage provider, not in `provider_options`); stale `.env` limitations
  updated (TRD §6, providers.md, cli-reference.md, faq.md).
- `DependencyGraph::topological_sort` no longer depends on `HashMap`/`HashSet`
  iteration order, which Rust randomizes: among the secrets whose dependencies
  are satisfied, the earliest declared one is emitted first. The order is now
  reproducible across runs (found by the property tests above).
- `parse_schema` is idempotent again: a schema that parsed could fail to parse
  once re-serialized. An absent `generate` (or `pattern`, `example`,
  `min_length`, `max_length`, `charset`, `inherits_from`, `scope`, `key_name`)
  deserialized to `None` and serde wrote it back as an explicit `null`, which
  the unknown-key walker then rejected — `secrets.API_KEY.generate: expected a
  mapping`. Every schema without a `generate` block was affected, including the
  template `secretweaver init` writes. `Option<T>` fields now carry
  `skip_serializing_if`, and the walker treats an explicit null as absent
  everywhere rather than only for `provider_options.scope`/`key_name` — which
  also means hand-written `generate:`, `required_when:` or `default:` (all
  equivalent to `None` for serde) are no longer rejected. Found by the
  `parse_schema` fuzz target replaying its own committed seed corpus.
- Review follow-ups on the GitHub Actions provider: environment-secret
  endpoints corrected (no `/actions` segment); secret listings paginate via
  `Link` headers; authentication docs/hints no longer reference the
  nonexistent `secrets: write` job permission (PAT guidance instead).

### Security

- The GitHub Actions provider no longer forwards the PAT to a URL taken from a
  response header (#70). `list_scope_names` follows the API's `Link` pagination and
  `next_page_link` returned the `rel="next"` target verbatim — peer-controlled
  data, which `send_url` then attached the bearer token to with nothing
  comparing it against the configured API base. An endpoint could answer a list
  request with a link to a host it also controls and collect the token there.
  `send_url` now refuses any URL whose origin (scheme, host and port, with
  default ports folded in, so `:443` and no port agree) differs from
  `api_base`'s, and fails closed with a validation error naming the refused URL
  and stating that the token was not sent. The check sits at the one
  `bearer_auth` call site rather than in the `Link` parser, so a caller added
  later is covered without remembering to. It compares against the *configured*
  base, not a hardcoded `api.github.com`, because `SW_GITHUB_API_URL`
  legitimately points at GitHub Enterprise Server. Cross-origin redirects
  needed no matching guard: `reqwest` already drops `Authorization` when a
  redirect changes host or port. The guard also scopes to the API base path
  at segment boundaries (#70): with a base like `https://ghe.example.com/api/v3`,
  a `Link` URL on the same origin but a different path (`…/elsewhere`, or a
  look-alike `…/api/v3x`) is refused before the token is attached; the check
  is applied at every percent-decoding layer (backslashes treated as
  separators, `..` resolved), so encoded traversal like `..%2f..%2f` is
  refused too, and a path that stays encoded beyond eight decoding layers is
  refused conservatively. A base at the origin root scopes nothing on the
  path.
- Security response procedure (#38): `docs/engineering/security-response.md`
  holds the runbooks for a leaked secret value and for a vulnerability
  report, severity levels, the credential inventory, a pre-publication gate
  and the notes of the first response exercise; `scripts/security-drill.sh`
  replays that exercise. `SECURITY.md` gains a fallback contact, response
  targets (48h acknowledgement, 7-day triage, 14 days for Critical/High, 90
  days for Medium/Low), rotation duties and a disclosure timeline.
- Known issue found by the exercise, not fixed yet: `validate` prints the
  rejected value in format and enum errors, also for `sensitive` secrets and
  in `--format json` / `github-actions`, and `list` prints schema `default:`
  values unmasked. Treat the output of a failing `validate` run as sensitive.

## [0.1.0] - 2026-11-10

Initial public release: Phase 1 (MVP) validated and CI-enforced.

### Added

- First verified CI build: `cargo build`, `cargo test`, clippy `-D warnings`,
  rustfmt, `cargo doc -D warnings`, `cargo audit`, MSRV `cargo check --locked`
  on Rust 1.89 — all green.
- `Cargo.lock` committed (auto-generated by CI).
- CI failure diagnostics: failing steps emit `::error`/`::warning` annotations
  via `scripts/ci_annotate.sh`; CI auto-commits `Cargo.lock` and `cargo fmt`.

### Changed

- MSRV is now Rust **1.89** (dependency floor: `icu_normalizer` 2.4 → 1.88,
  `uuid` 1.29 → 1.89); `rust-version` and all docs updated.
- Advisory CI gates flipped to **blocking** (fmt, clippy, audit, MSRV, doc).

### Fixed

- `stage::resolver` tests built YAML with `secrets:{}` (missing space after
  `:`), which fails to parse — now `secrets: {}`.
- Clippy: derive `Default` for `VaultAuthMethod`; collapse a nested `if`;
  `map_or(true, …)` → `is_none_or` (Rust 1.82+).
- `scripts/ci_annotate.sh`: annotation capture widened to panic context and
  rustc `-->` locations (job logs are not downloadable from every network).

### Added (Phase 1 MVP)

- Phase 1 (MVP) implementation: schema parser and self-validation, dependency graph,
  `.env` provider with conformance suite, validation engine, and the full CLI
  (`init`, `check`, `validate`, `push`, `pull`, `list`, `generate`, `diff`, `info`).
- Machine-readable output formats: `--format json` and `--format github-actions`.
- Phase 2 stage-inheritance resolver and Phase 3 heuristic security scanner as
  library modules (not yet wired into the CLI).
- Fixture-backed integration tests and an end-to-end lifecycle test.
- Engineering documentation (`docs/engineering/`) and user documentation (`docs/user/`).
- Repository governance: `SECURITY.md`, `CONTRIBUTING.md`, issue/PR templates,
  Dependabot, code owners.
- Backlog bootstrap: `scripts/create-backlog.py` creates the 52-issue M1–M5
  backlog; milestones and `area:*`/`kind:*` labels created on GitHub.
- Soft guardrails for `main` while server-side branch protection is
  plan-gated: committed `.githooks/pre-push` hook (blocks direct pushes) and
  `.github/workflows/main-guard.yml` (fails when a `main` commit has no merged
  PR). See `docs/engineering/decisions.md` (ADR-0011).

## [0.1.0] - TBD

Initial release (Phase 1). Consulted via `cargo install --path .` and built
from source. Pre-1.0: the schema format (`version: "1"`) is stable, but CLI
behavior may evolve before 1.0.0.
