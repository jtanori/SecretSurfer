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
│   ├── env_file.rs      # .env implementation (MVP)
│   └── conformance.rs   # shared behavioral suite for all providers
├── engine/
│   └── checker.rs       # validate_stage → ValidationReport (format-independent)
├── stage/
│   └── resolver.rs      # Phase 2: inherits_from resolution, effective requirements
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

## 2. Key Type Contracts

- `SecretWeaverSchema { version, project, stages: IndexMap<_, StageConfig>, secrets: IndexMap<_, SecretDefinition>, groups }` — IndexMap preserves schema order in output.
- `ProviderConfig` — internally tagged enum (`#[serde(tag = "type")]`) with
  explicit per-variant renames (`env_file`, `github_actions`,
  `aws_secrets_manager`, `hashicorp_vault`, `vercel`, `shell`).
- `ValidationIssue` (enum) — `Missing | ConditionalMissing | SkippedDueToDependency | InvalidFormat | PatternMismatch | TooShort | TooLong | InvalidEnum`.
  `is_error()` is true for everything except `SkippedDueToDependency`.
- `SecretProvider` (async trait): `health_check`, `get`, `get_all`, `set`,
  `delete`, `exists`, `list_keys`, `set_many` (default: sequential set).
  `list_keys` never returns values.

## 3. Validation Pipeline

```
parse_schema (YAML → reject unknown keys → types)
  → validate_schema (version, stages exist, enum/regex/length/groups, inheritance acyclic)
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
colored, rand 0.8, uuid (v4). Dev-only: tempfile, assert_cmd, predicates.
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
The provider conformance suite (`src/providers/conformance.rs`) is shared
and must pass for every provider.

## 11. Known Limitations (honest list)

- env_file: not atomic via rename (read-modify-write); locking is Phase 3.
- Phase 1 providers: GitHub Actions/AWS/Vault/Vercel/Shell parse but are
  rejected at runtime (Phase 2).
- Stage inheritance is wired into `validate`, `list` and `diff` (base-first
  effective requirements; `required_when` stages expanded through the chain).
- Scanner: heuristic only — flags patterns, proves nothing; advisory until
  Phase 3 wires enforcement.
- No file watching, no daemon, no network in the default path.
