# SecretWeaver

**Schema-driven development secrets management.** SecretWeaver keeps a
declarative `secretweaver.yaml` next to your code that declares *which*
secrets each stage of your app needs, *where* they live, and *how* they
relate — then validates, diffs, pushes and pulls them.

Think of it as a contract for your secrets, enforced in your terminal and
in CI. The schema is intended for non-secret metadata, but user-entered fields
can contain arbitrary text: never put credentials or secret values in it, and
review names and contents before sharing (see
[docs/user/explanation/why-schema-is-safe.md](docs/user/explanation/why-schema-is-safe.md)).

> This repository implements **Phase 1 (MVP)** of the roadmap in
> [`docs/engineering/roadmap.md`](docs/engineering/roadmap.md), plus the Phase 2 stage
> inheritance resolver and the Phase 3 heuristic security scanner as
> library modules. See [Roadmap](#roadmap).

[![CI](https://github.com/jtanori/SecretSurfer/actions/workflows/ci.yml/badge.svg)](https://github.com/jtanori/SecretSurfer/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

## Why

- **One source of truth** — `secretweaver.yaml` documents every secret, its
  format, its requirement per stage, and its dependencies.
- **CI/CD-friendly** — deterministic exit codes (`0` pass / `1` fail),
  `--ci` mode and `--format json` / `--format github-actions` output.
- **Dependency-aware** — `STRIPE_WEBHOOK_SECRET` is only required when
  `STRIPE_SECRET_KEY` is set; cycles are detected at `check` time.
- **Reviewable schema** — intended for names and policies, not secret values; review all user-entered fields before committing.
- **Single binary** — Rust, no runtime, no services, no daemon.

## Requirements

- Rust 1.89+ (`rustc --version`)
- For running on GitHub Actions: nothing else — the CI workflow builds and
  tests the crate on every push.

## Build & test

```bash
cargo build           # debug build
cargo test            # unit + integration + e2e tests
cargo run -- --help   # run the CLI
cargo install --path .# install the `secretweaver` binary
```

> A `Cargo.lock` is committed; releases build `--locked`.

## Quick start

Run the following only in a **new, disposable directory**; the redirection
creates or overwrites `.env.local`. See the [tutorial](docs/user/tutorials/getting-started.md)
for an interactive local-first setup and safety details.

```bash
secretweaver --ci init                     # create the starter schema (no prompts)
# Use only synthetic values for this example; never commit real .env files.
cat > .env.local <<'EOF'
DATABASE_URL=postgresql://localhost/mydb
API_SECRET_KEY=synthetic-test-value-0123456789abcdef
LOG_LEVEL=debug
EOF
secretweaver check                         # is the schema well-formed?
secretweaver validate --stage local        # are the secrets present and valid?
```

For interactive local setup, run `secretweaver init` in a terminal instead;
it offers selected-file discovery and a values-free preview. Verify your
project's ignore rules and tracking status before using real secret values.

Validation reports whether each declared requirement is satisfied and returns a
nonzero exit code on failure. The exact report depends on the chosen schema and
stage.

Try it against the bundled example:

```bash
cd examples && cp secretweaver.example.yaml secretweaver.yaml
echo 'DATABASE_URL=postgresql://localhost/db' >> .env.local
secretweaver validate --stage local -c secretweaver.yaml
```

## Commands

| Command    | Purpose                                              | MVP |
|------------|------------------------------------------------------|-----|
| `init`     | Guided local setup, or a starter template in CI      | ✅  |
| `example`  | Preview or create an empty-value dotenv example      | ✅  |
| `import-env` | Preview or merge dotenv content into a local file   | ✅  |
| `migrate-routing` | Preview a routing migration (no changes)      | Preview |
| `discover` | Preview remote scopes; confirm a names-only discovery | Partial |
| `doctor`   | Check local setup and optionally remote connectivity | ✅  |
| `check`    | Validate the schema file itself (types, refs, cycles)| ✅  |
| `validate` | Validate a stage's secrets against the schema        | ✅  |
| `push`     | Push secrets from a `.env` file to the stage provider| ✅  |
| `pull`     | Pull secrets from the stage provider into a file     | ✅  |
| `list`     | List secrets for a stage (values masked)             | ✅  |
| `generate` | Generate a random value (respects `generate` block)  | ✅  |
| `diff`     | Show schema-vs-provider differences                  | ✅  |
| `info`     | Print schema metadata                                | ✅  |
| `completions` | Print shell completions (bash/zsh/fish/pwsh/elvish) | ✅  |

Global flags (usable before or after the subcommand): `-c/--config` (schema path, default `secretweaver.yaml`), `-f/--format` (`human` | `json` | `github-actions`), `--ci`, `-v/--verbose`. Interactive `init` is local-only and lets you choose secret names, required/optional stages, and basic format hints; `--ci` or a non-terminal keeps the noninteractive starter template.

**Current safety boundary:** legacy `push` targets all effective stage providers,
including inherited ones, and can partially succeed. Routing migration is
preview-only; routed writes are disabled. The Vercel impact-preview API is not
connected to ordinary CLI writes. Review provider targets before any write; see
the [CLI reference](docs/user/reference/cli-reference.md) and
[workflow status](plans/workflow-execution-matrix-0.2.md).

Shell completions: `source <(secretweaver completions bash)` (or `zsh`, `fish`,
`powershell`, `elvish`) — generated at runtime from the CLI definition, so they
never go stale. See [development.md](docs/engineering/development.md#shell-completions).

**Relative provider paths in the schema are resolved relative to the schema
file's directory**, not the current working directory — so
`secretweaver -c some/dir/secretweaver.yaml validate --stage local` works
from anywhere.

## Schema at a glance

```yaml
version: "1"
project:
  name: "my-app"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"

secrets:
  DATABASE_URL:
    description: "PostgreSQL connection string"
    required: [local]
    format: url
    pattern: "^postgres(ql)?://"
    sensitive: true

  STRIPE_WEBHOOK_SECRET:
    required: [production]
    depends_on: [STRIPE_SECRET_KEY]   # only required when the parent is set
    sensitive: true
```

Full reference: [`docs/user/reference/schema-reference.md`](docs/user/reference/schema-reference.md).
Example: [`examples/secretweaver.example.yaml`](examples/secretweaver.example.yaml).
Tutorial: [`docs/user/tutorials/getting-started.md`](docs/user/tutorials/getting-started.md).

## Project layout

```
├── src/
│   ├── main.rs              # CLI entry point (clap), command handlers
│   ├── lib.rs               # library root (usable as a crate)
│   ├── schema/              # types, parser/self-validation, dependency graph
│   ├── providers/           # SecretProvider trait, env_file + GitHub Actions + Shell + Vercel providers, conformance suite
│   ├── engine/              # validation engine (formats, patterns, enums, lengths)
│   ├── stage/               # stage inheritance resolution (Phase 2)
│   └── security/            # heuristic security scanner (Phase 3)
├── tests/
│   ├── cli/                 # CLI integration tests (assert_cmd)
│   ├── e2e/                 # full lifecycle test
│   ├── fixtures/            # sample schemas and .env files
│   ├── fixtures.rs          # fixture-backed library tests
│   └── common/              # shared test helpers
├── examples/                # example secretweaver.yaml
├── docs/
│   ├── user/                # product documentation (Diátaxis: tutorials,
│   │                        #   how-to guides, reference, explanation)
│   └── engineering/           # FRD, TRD, development, testing, distribution,
│                            #   security, decisions, roadmap
└── .github/workflows/       # CI: build + test (+ advisory gates)
```

## Exit codes

| Code | Meaning                        |
|------|--------------------------------|
| 0    | success / validation passed    |
| 1    | failure / validation failed    |

## Roadmap

- **Phase 1 — MVP (this repo)** — schema, `.env` provider, validation,
  dependency graph, CI mode, `init|check|validate|push|pull|list|generate|diff|info`.
- **Phase 2 — Environment Featured (v0.2.0)** — GitHub Actions provider
  (repository and environment scopes — shipped), Shell and Vercel providers
  (shipped), provider capabilities (shipped), stage inheritance for
  requirements and providers (`inherits_from` — shipped), multi-provider
  orchestration (push to all, pull the first hit, merged `list` and `diff` —
  shipped), `.env` quoting hardening (shipped).
- **Phase 2.1 — Cloud providers and CLI follow-ups** — AWS Secrets Manager and
  Vault providers, orchestration policies, richer `diff`, `doctor`.
- **Phase 3 — Security** — rotation tracking, policy enforcement, pre-commit
  hooks, audit log (`.secretweaver/`), optional AI assistant, and the
  heuristic scanner in `src/security/` wired into `validate --strict`.

See [`docs/engineering/roadmap.md`](docs/engineering/roadmap.md) for the phase plan and
[`docs/engineering/distribution.md`](docs/engineering/distribution.md)
for packaging (cargo-dist: shell/PowerShell/Homebrew/npm/Docker), and
[`docs/engineering/development.md`](docs/engineering/development.md) to
set up a build machine.

## License

MIT — see [LICENSE](LICENSE).
