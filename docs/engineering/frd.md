# Functional Requirements Document (FRD)

Requirement IDs are stable references for the backlog (`docs/engineering/roadmap.md`
traces issues → requirements). Priority: **P0** (must), **P1** (should),
**P2** (nice-to-have). Phase: when it's scheduled to land. Verify:
**Test** (automated test exists/will exist), **Inspection** (code/docs
review), **Demo** (walkthrough on a real project).

## FR-SCH — Schema & Parsing

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-SCH-1 | The schema file (`secretweaver.yaml`) SHALL parse as YAML into the typed model; unknown enum `format` variants SHALL be rejected | P0 | 1 | Test |
| FR-SCH-2 | `version` SHALL equal `"1"`; anything else SHALL fail `check` with a clear message | P0 | 1 | Test |
| FR-SCH-3 | All stage references (`required`, `optional`, `required_when.stages`, `default` keys, `inherits_from`) SHALL resolve to defined stages | P0 | 1 | Test |
| FR-SCH-4 | Enum-format secrets SHALL declare non-empty `enum_values`; regexes SHALL compile; `min_length <= max_length` SHALL hold | P0 | 1 | Test |
| FR-SCH-5 | The `depends_on` graph SHALL be acyclic; evaluation SHALL downgrade dependency-gated missing secrets to warnings | P0 | 1 | Test |
| FR-SCH-6 | Stage inheritance (`inherits_from`) SHALL resolve base-first with cycles rejected; requirements merge with Required winning over Optional | P1 | 2 | Test |
| FR-SCH-7 | Stages SHALL inherit providers through `inherits_from`: the effective providers are those of the whole chain, base first and child last; `providers` MAY be omitted on a stage that inherits; a chain without any provider SHALL be an error that names the stage | P1 | 2 | Test |

## FR-VAL — Validation Engine

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-VAL-1 | `validate --stage S` SHALL read the stage provider and report per-secret presence (required/optional) | P0 | 1 | Test |
| FR-VAL-2 | Conditional requirements (`required_when`) SHALL be evaluated against present values only (`==`, `!=`, `exists`, `not_exists`) | P0 | 1 | Test |
| FR-VAL-3 | Present values SHALL be checked: `url` (WHATWG parse), `boolean` (true/false/1/0/yes/no), `integer` (i64), `json`, `base64` (strict RFC 4648), `hex`, `enum` | P0 | 1 | Test |
| FR-VAL-4 | Present values SHALL be checked against `pattern` (regex), `min_length`, `max_length` | P0 | 1 | Test |
| FR-VAL-5 | Exit codes SHALL be `0` (pass) / `1` (fail); `--strict` SHALL treat warnings as failures | P0 | 1 | Test |
| FR-VAL-6 | Missing secret with absent dependency → warning `skipped`, never an error | P0 | 1 | Test |

## FR-CLI — Command Line Interface

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-CLI-1 | `init` SHALL scaffold a schema passing `check`; `init` on an existing file SHALL exit 1 without overwriting | P0 | 1 | Test |
| FR-CLI-2 | `check` SHALL validate the schema (FR-SCH-*) and report success/failure with exit code | P0 | 1 | Test |
| FR-CLI-3 | `validate` SHALL validate a stage (FR-VAL-*) and support `--strict` | P0 | 1 | Test |
| FR-CLI-4 | `push --stage S [--from F] [--dry-run]` SHALL create/update keys in the stage provider from a dotenv source; `--dry-run` SHALL make no changes | P0 | 1 | Test |
| FR-CLI-5 | `pull --stage S [--output F]` SHALL write provider secrets to a file (default `.env.<stage>` next to the schema) | P0 | 1 | Test |
| FR-CLI-6 | `list --stage S` SHALL print a table of relevant secrets with values masked unless non-sensitive or `--show-values` | P0 | 1 | Test |
| FR-CLI-7 | `generate --key NAME [--stdout]` SHALL generate values per the schema `generate` block (`random`/`uuid`/`hex`, `length`, `charset`) | P0 | 1 | Test |
| FR-CLI-8 | `diff --stage S` SHALL report `MISSING`/`NOT IN SCHEMA` keys, or "in sync" | P0 | 1 | Test |
| FR-CLI-9 | `info` SHALL print project/stages/secrets/groups summary | P1 | 1 | Test |
| FR-CLI-10 | Output formats: `human` (TTY-aware), `json`, `github-actions` (`::error`/`::warning` annotations) | P0 | 1 | Test |
| FR-CLI-11 | Global flags `-c/--config`, `-f/--format`, `--ci`, `-v/--verbose` SHALL be usable before or after the subcommand | P0 | 1 | Test |
| FR-CLI-12 | All commands SHALL be non-interactive and never print secret values (except with explicit consent flags) | P0 | 1 | Inspection |
| FR-CLI-13 | `doctor` SHALL diagnose the environment: schema discovery, provider health checks, PATH resolution, Rust vs MSRV | P2 | 2.1 | Demo |
| FR-CLI-14 | `diff --stage S` SHALL report created/updated/unchanged keys (not only missing/extra) | P1 | 2.1 | Test |
| FR-CLI-15 | `explain` SHALL provide human-readable explanations for validation failures (offline heuristics first) | P2 | 5 | Demo |
| FR-CLI-16 | `completions <SHELL>` SHALL emit a valid completion script for `bash`, `zsh`, `fish`, `powershell`, `elvish` to stdout, generated from the live CLI definition | P1 | 2 | Test |

## FR-PRV — Providers

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-PRV-1 | All providers SHALL implement the `SecretProvider` contract incl. `list_keys` (never returns values) and pass the shared conformance suite | P0 | 1 | Test |
| FR-PRV-2 | The `env_file` provider SHALL read/write classic dotenv with quoting/escaping round-trips and parent-dir creation | P0 | 1 | Test |
| FR-PRV-3 | Relative `env_file` paths SHALL resolve against the schema file's directory | P0 | 1 | Test |
| FR-PRV-4 | GitHub Actions provider: environment/repository secret scope, `exists` probe, masked `get_all` | P0 | 2 | Test |
| FR-PRV-5 | AWS Secrets Manager, HashiCorp Vault, Vercel, Shell providers (per spec in roadmap issues) | P0 | 2 (Vercel, Shell), 2.1 (AWS, Vault) | Test |
| FR-PRV-6 | `provider_options` per secret: `scope` (`repository`/`environment`), `key_name` override | P1 | 2 | Test |
| FR-PRV-7 | Multi-provider orchestration: the providers of a stage SHALL be driven in schema order — write to all, read the first readable hit, merged `list` and `diff`; a write policy configurable per provider block and conflicting-value detection follow | P1 | 2 (fixed policy), 2.1 (configurable policy, conflicts) | Test |
| FR-PRV-8 | `env_file` hardening: `export KEY=…` lines, unquoted inline `#` comments after values, and quoted multiline blocks (opt-in) | P1 | 2 | Test |
| FR-PRV-9 | Every provider SHALL declare its capabilities (`can_read_values`, `can_list_keys`, `can_delete`, `supports_scoping`) through `capabilities()`; the CLI and the shared conformance suite SHALL act on them: value checks, `pull` and round-trip tests apply only where values are readable | P0 | 2 | Test |

## FR-SEC — Security

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-SEC-1 | The schema format SHALL have no field capable of holding a secret value (`default:`/`example:` hold placeholders only; a `sensitive: true` `default:` is masked in `list` output unless `--show-values`); docs SHALL state the schema is safe to commit | P0 | 1 | Inspection |
| FR-SEC-2 | Secret values SHALL be masked in all output by default | P0 | 1 | Test |
| FR-SEC-3 | Heuristic scanner (weak/example/JWT/localhost/test-key-in-prod) SHALL exist as a library with a 0–100 score | P1 | 3 | Test |
| FR-SEC-4 | `validate --strict` SHALL enforce the scanner (policy-configurable threshold) | P1 | 3 | Test |
| FR-SEC-5 | Rotation tracking (`rotate_every_days`, `.secretweaver/rotation.json`, `secretweaver rotation status`) | P1 | 3 | Test |
| FR-SEC-6 | Policies file `.secretweaver/policies.yaml` SHALL be enforceable per stage | P1 | 3 | Test |
| FR-SEC-7 | Pre-commit hook integration (`secretweaver scan --staged`) | P2 | 3 | Demo |
| FR-SEC-8 | Audit log `.secretweaver/audit.log` for `push`/`pull`/`delete` (opt-in) | P2 | 3 | Inspection |
| FR-SEC-9 | `secretweaver scan` SHALL run the scanner standalone (advisory mode) | P1 | 3 | Test |
| FR-SEC-10 | A production-safety rules pack SHALL flag test credentials/localhost endpoints in production stages | P1 | 3 | Test |
| FR-SEC-11 | git-crypt integration (`encrypt git-crypt-init`, managed `.gitattributes`, status) | P2 | 3 | Test |
| FR-SEC-12 | Schema splitting (`encrypt split`, `secretweaver.private.yaml`, transparent merge) | P2 | 3 | Test |

## FR-DIST — Distribution

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-DIST-1 | Builds from source with stable Rust (MSRV 1.89) | P0 | 1 | Test |
| FR-DIST-2 | cargo-dist release: shell/PowerShell/Homebrew/npm installers + checksums | P0 | 4 | Demo |
| FR-DIST-3 | npm wrapper package `@secretweaver/cli` | P1 | 4 | Demo |
| FR-DIST-4 | Docker image (distroless) on GHCR | P1 | 4 | Demo |
| FR-DIST-5 | Composite GitHub Action for PR validation | P1 | 4 | Demo |
| FR-DIST-6 | GitHub Release process documented (SemVer, annotated tags on green main) | P0 | 4 | Inspection |
| FR-DIST-7 | Release automation: release-plz SHALL open release PRs from Conventional Commits | P1 | 4 | Demo |
| FR-DIST-8 | Ecosystem CI examples (GitLab CI, Bitbucket Pipelines) SHALL live in docs | P2 | 4 | Inspection |

## FR-DEV — Development Process

| ID | Requirement | P | Phase | Verify |
|---|---|---|---|---|
| FR-DEV-1 | CI builds and tests every push/PR | P0 | 1 | Inspection |
| FR-DEV-2 | Server-side branch protection on `main` (require CI green + PR), OR documented soft guardrails with real enforcement as a hard gate before the first production release (ADR-0011, private free tier) | P1 | 1 | Inspection |
| FR-DEV-3 | Dependency hygiene: Dependabot + `cargo audit` (advisory gate) | P1 | 1 | Inspection |
| FR-DEV-4 | Backlog traceability: issues ↔ FRD ↔ milestones ↔ roadmap | P0 | 1 | Inspection |
| FR-DEV-5 | User docs SHALL be published as an mdBook site on GitHub Pages (Diátaxis tree) | P1 | 4 | Demo |
| FR-DEV-7 | Library bindings exploration (Python/Node) — feasibility spike | P2 | 5 | Demo |
