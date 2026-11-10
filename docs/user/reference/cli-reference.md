# CLI Reference

`secretweaver <command> [options]`

## Global options

Usable before **or** after the subcommand.

| Flag | Default | Description |
|---|---|---|
| `-c`, `--config <PATH>` | `secretweaver.yaml` | Path to the schema file. Relative `env_file` provider paths are resolved against the schema file's directory, not the CWD. |
| `-f`, `--format <FMT>` | `human` | Output format: `human`, `json`, `github-actions` (workflow commands `::error`/`::warning`) |
| `--ci` | off (auto-enabled by the `CI` env var) | Non-interactive CI mode |
| `-v`, `--verbose` | off | Log resolved config to stderr |
| `-h`, `--help` | | Print help |
| `-V`, `--version` | | Print version |

## Exit codes

| Code | Meaning |
|---|---|
| `0` | success / validation passed |
| `1` | failure / validation failed / any error |

## Commands

### `init`

```bash
secretweaver init
```

Writes a starter `secretweaver.yaml`. Refuses to overwrite an existing file
(exits 1 with a message). The generated schema passes `secretweaver check`.

### `check`

```bash
secretweaver check
```

Validates the schema itself: YAML well-formedness, `version: "1"`, stage
references, stage-inheritance acyclicity, enum secrets declare values,
regexes compile, `min_length <= max_length`, group members exist, dependency
references exist, dependency graph acyclic.

- success: prints `Schema is valid` (human) or `{"valid": true, ...}` (json); exit 0
- failure: human/json error report; exit 1

### `validate`

```bash
secretweaver validate --stage <STAGE> [--strict]
```

Reads the stage's provider and checks every secret relevant to the stage:
presence (required/optional), conditional requirements (`required_when`),
dependency-aware skipping, format, pattern, `min_length`/`max_length`, enum
membership.

- Missing secret whose dependency is absent → **warning** (`skipped`), not an error.
- `--strict`: warnings also fail the run (exit 1).
- json output keys: `stage`, `passed`, `errors`, `warnings`, `total_secrets`,
  `present_secrets`, `issues[]` (`{secret, is_error, detail}`).

Exit 0 = no errors (warnings OK), 1 = errors (or warnings with `--strict`).

### `push`

```bash
secretweaver push --stage <STAGE> [--from <FILE>] [--dry-run]
```

Pushes every secret from a dotenv file into the stage's provider.
Default source: the stage's configured `env_file` path (schema-relative).
Creates/updates keys, leaves others untouched. `--dry-run` prints what
would be pushed and changes nothing; for `github_actions` stages the plan
shows the effective scope and provider-facing key name (`scope · KEY`) and
needs **no credentials** — construction of the provider is skipped entirely.
Prints `Done! N secrets pushed.`

For `github_actions` stages, authenticate with a PAT exposed via the
`GITHUB_TOKEN` variable (or the provider's `token_env_var`) — the automatic
`GITHUB_TOKEN` cannot manage Actions secrets; see
[providers](../reference/providers.md#github_actions-details).

Exit 0 always on successful push (per design), 1 on error.

### `pull`

```bash
secretweaver pull --stage <STAGE> [--output <FILE>]
```

Writes the stage provider's secrets to a file. Not supported for
write-only providers (`github_actions`) — refuses up front with guidance.
Default output:
`.env.<stage>` next to the schema. For `env_file` providers the default
rewrites the provider's own file (idempotent, quoting normalized).

### `list`

```bash
secretweaver list --stage <STAGE> [--show-values]
```

Tabulates the secrets relevant to a stage with status (`set` / `default` /
unset). Values are shown only if the secret is non-sensitive or
`--show-values` is passed — otherwise `****`.

### `generate`

```bash
secretweaver generate --key <NAME> [--stdout]
```

Generates a random value for a secret using the schema's `generate` block
(`type: random | uuid | hex`, `length`, `charset: alphanumeric | hex |
base64`). Without a `generate` block, emits 32 random alphanumerics.
`--stdout` prints only the raw value (no newline) for scripting; otherwise
prints the value with a human header.

```bash
token=$(secretweaver generate --key API_SECRET_KEY --stdout)
```

### `diff`

```bash
secretweaver diff --stage <STAGE>
```

Compares schema ↔ provider: lists `MISSING` (required/optional) and
`NOT IN SCHEMA` keys, or `Everything is in sync!`.

### `info`

```bash
secretweaver info
```

Prints schema metadata: project, stages (+ provider types), secrets (+ format,
stages, sensitive 🔒), totals, groups.

### `completions`

```bash
secretweaver completions <SHELL>
```

Prints a shell completion script to **stdout** (diagnostics go to stderr, so
piping is always safe). The script is generated at runtime from the same `clap`
definition that parses the CLI, so it always matches the installed version's
commands and flags.

`<SHELL>`: `bash`, `zsh`, `fish`, `powershell`, `elvish` (case-insensitive;
`pwsh` is **not** accepted — use `powershell`). Any other value exits 2.

Quick load without installing:

```bash
# bash / zsh
source <(secretweaver completions bash)
# fish
secretweaver completions fish | source
# PowerShell
secretweaver completions powershell | Out-String | Invoke-Expression
```

Install locations (bash-completion dir, `$fpath/_secretweaver`, fish
`completions/`, `$PROFILE`) and verification steps are in
[development.md § Shell Completions](../../engineering/development.md#shell-completions).

## Output formats

| Format | Used for |
|---|---|
| `human` | interactive terminal (colored when TTY, plain when piped) |
| `json` | scripting/parsing |
| `github-actions` | GitHub Actions annotations (`::error title=SecretWeaver::KEY: …`) |

## Environment variables

| Variable | Effect |
|---|---|
| `CI` | Enables `--ci` behavior when set to a truthy value |

## Notes & invariants

- Secret values are never printed unless `--show-values` is passed.
- Every command is non-interactive and exits 0/1.
- Values containing whitespace/`#`/`=`/quotes are written back quoted with
  proper escaping by `.env` writes (single-line, escaped — multiline values round-trip via `\n`).

See also: [schema reference](../reference/schema-reference.md) ·
[providers](../reference/providers.md) ·
[CI/CD guide](../how-to/ci-cd.md) · [examples](../how-to/examples.md)
