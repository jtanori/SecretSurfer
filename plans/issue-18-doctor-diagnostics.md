Goal: Implement `secretweaver doctor` — environment diagnostics for the local-first
journey: configuration validity, provider health (explicit only), PATH/binary
resolution, Rust/MSRV, Git presence, and writable output paths. JSON + human output,
remediation hints, exit 0/1.

Non-Goals:
- No secret reads or value display (presence/health only)
- No shell command execution (PATH check resolves binaries, never runs them)
- No automatic fixes (hints only); no silent network calls (remote checks opt-in)
- No schema mutation

Reuse inventory (actual paths/types — audited against d5a84fb):
- src/main.rs — `Commands` enum (doctor does NOT exist yet; #129's earlier doctor
  work was on the unmerged arena branch, not in tree); OutputFormat {Human, Json,
  GithubActions}; `read_terminal_confirmation` pattern for any consent prompt
- src/providers/traits.rs — `SecretProvider::health_check() -> Result<(), ProviderError>`
  implemented by env_file/github_actions/vercel/shell; `ProviderCapabilities`
- src/stage/resolver.rs — `effective_providers(schema, stage)` to enumerate providers
  per stage; `inheritance_chain` for reporting
- src/schema/parser.rs — `load_schema` for the configuration check
- src/main.rs `cmd_check`/`cmd_info` — existing rendering patterns (human/json)
- Existing MSRV data: rust-toolchain.toml (1.97.0) + ci.yml msrv matrix (1.89.0)

Type & signature changes:
- New `Commands::Doctor { #[arg(long)] stage: Option<String>, #[arg(long)] remote:
  bool, #[arg(long)] json: bool }` — reuses global `--format`? Decide: dedicated
  `--json` to keep `--format` semantics stable for existing commands
- New diagnostics module (src/doctor.rs, ~200 lines): `Diagnostic { id, severity
  {ok|warn|error}, title, detail, hint }` + `Vec<Diagnostic> -> exit code` mapping
  (any error → 1; warns → 0)
- Checks (each infallible, returns Diagnostic):
  1. config: load_schema result with parse-error detail
  2. providers: health_check per effective provider of `--stage` (or all stages);
     network-based providers checked ONLY with `--remote`; **exclude shell provider
     `health_check`** — it runs `sh -c` on `check_command` (shell.rs:142-148,
     shell.rs:374-382) which can perform network requests or other side effects even
     without `--remote`. Report shell checks as unavailable, not skipped silently.
  3. git: presence via `git --version` (Command, no mutation, directory-independent).
     `git rev-parse --is-inside-work-tree` checks the working directory (exit 128
     outside a repository) and must not be used for presence detection.
  4. rust: `rustc --version` vs MSRV floor 1.89.0 (warn below, ok at/above)
  5. path: `PATH` contains cargo home binaries (cargo/rustc resolvable)
  6. outputs: schema-adjacent directories writable (probe with temp file + cleanup,
     reuse the #140 no-follow helpers where a write is probed)
- JSON output: `{"diagnostics":[{id,severity,title,detail,hint}],"exit":N}` — stable
  field order for CI consumption

Steps (verification = CI jobs; local only fmt/check-diff):
1. Implement src/doctor.rs + `Doctor` command wiring; human + JSON renderers.
   CI: build-and-test, clippy, fmt, doc.
2. Tests (tests/cli/doctor_tests.rs): happy offline path (temp schema + env_file
   provider), broken schema, unwritable output dir, missing git, MSRV warn, JSON
   schema snapshot, `--remote` refused without consent, no network without `--remote`
   (wiremock unused unless remote mocked). CI: build-and-test.
3. Docs: cli-reference.md `doctor` section + CHANGELOG. CI: doc job.
4. CI verification: full gate on the PR head; CodeRabbit review; two-round cap.

Plan-audit notes:
- #129 E scopes doctor to: provider health_check, PATH/binary resolution, Rust/MSRV,
  writable output paths, Git presence, JSON + hints + exit 0/1, remote checks explicit.
  All six mapped to steps above; nothing added beyond them.
- "cargo/rustc resolvable" check must not invoke cargo builds — `--version` only.
- Sequenced last of the five so it can diagnose the commands shipped by #138/#137.
