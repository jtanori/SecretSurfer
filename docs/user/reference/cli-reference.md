# CLI Reference

`secretweaver <command> [options]`

## Global options

Usable before **or** after the subcommand.

| Flag | Default | Description |
|---|---|---|
| `-c`, `--config <PATH>` | `secretweaver.yaml` | Path to the schema file. Relative `env_file` provider paths are resolved against the schema file's directory, not the CWD. |
| `-f`, `--format <FMT>` | `human` | Output format: `human`, `json`, `github-actions` (workflow commands `::error`/`::warning`) |
| `--ci` | off (can also be set by the `CI` env var) | Accepted for compatibility; the CLI is always non-interactive (currently no effect) |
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

Reads the stage's providers (merged view — later providers override
earlier ones; keys only a write-only provider holds count as present but
skip value checks) and checks every secret relevant to the stage:
presence (required/optional), conditional requirements (`required_when`),
dependency-aware skipping, format, pattern, `min_length`/`max_length`, enum
membership. A skipped provider fails the command: a report that cannot see
every provider of the stage must not read as a pass.

- Missing secret whose dependency is absent → **warning** (`skipped`), not an error.
- `--strict`: warnings also fail the run (exit 1).
- json output keys: `stage`, `passed`, `errors`, `warnings`, `total_secrets`,
  `present_secrets`, `issues[]` (`{secret, is_error, detail}`).

Exit 0 = no errors (warnings OK), 1 = errors (or warnings with `--strict`).

### `push`

```bash
secretweaver push --stage <STAGE> [--from <FILE>] [--dry-run] [--allow-undeclared]
```

Pushes every secret from a dotenv file into **all** of the stage's
providers (base first, child last). Default source: the stage's configured
`env_file` path (schema-relative).
Creates/updates keys, leaves others untouched. `--dry-run` prints the plan
per provider and changes nothing; for `github_actions` providers the plan
shows the effective scope and provider-facing key name (`scope · KEY`) and
needs **no credentials** — provider construction is skipped entirely. The
plan therefore lists every *configured* provider — including one a real
push will have to skip — so its provider count is not a guarantee.
Prints `Done! N secrets pushed.`; a provider that fails is reported by
name (`✗ KEY → provider [error]`) and the command exits 1 after every
provider was attempted. A provider that cannot even be constructed
(missing credentials, unusable configuration) is skipped with a `⚠`
warning and then also fails the command — it did not receive the secrets,
so success would be misleading.

**Undeclared source keys are refused by default, across providers.** If
the source file carries keys that are not declared in `secretweaver.yaml`,
the push fails before any write:

```
secret(s) not declared in the schema: A, B; declare them in secretweaver.yaml or pass --allow-undeclared
```

`--allow-undeclared` deliberately opts out of schema enforcement and
pushes the extra keys too. **Compatibility note:** sources carrying extra
keys used to push silently; they now fail until the keys are declared in
the schema or `--allow-undeclared` is passed.

For `github_actions` stages, authenticate with a PAT exposed via the
`GITHUB_TOKEN` variable (or the provider's `token_env_var`) — the automatic
`GITHUB_TOKEN` cannot manage Actions secrets; see
[providers](../reference/providers.md#github_actions-details).

Exit 0 always on successful push (per design), 1 on error.

### `pull`

```bash
secretweaver pull --stage <STAGE> [--output <FILE>]
```

Writes the merged secrets of the stage's **readable** providers to a file
(later providers override earlier ones). Never reads from a write-only
provider (`github_actions`) — a write-only-only stage refuses up front
with guidance. A provider that had to be skipped fails the command (the
file would be missing its keys) and nothing is written.
Default output:
`.env.<stage>` next to the schema. For `env_file` providers the default
rewrites the provider's own file (idempotent, quoting normalized).

### `list`

```bash
secretweaver list --stage <STAGE> [--show-values]
```

Tabulates the secrets relevant to a stage with status (`set` / `default` /
unset) over the merged view of the stage's providers. Values are shown
only if the secret is non-sensitive or `--show-values` is passed —
otherwise `****`. Keys only a write-only provider holds are shown as `***`
(masked, never readable). If a provider was skipped, the table still prints
but a warning on stderr says the output is incomplete and names it.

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

Compares schema ↔ providers (union of the keys across the stage's
providers): lists `MISSING` (required/optional) and
`NOT IN SCHEMA` keys, or `Everything is in sync!`. A skipped provider
fails the command instead of comparing against part of the stage.

### `info`

```bash
secretweaver info
```

Prints schema metadata: project, stages (+ provider types), secrets (+ format,
stages, sensitive 🔒), totals, groups.

### `example`

```bash
secretweaver example [--output <PATH>] [--preview] [--if-exists keep|merge|overwrite]
```

Creates a values-free `.env.example` next to the schema (or at `--output`)
containing every schema secret's name with a safe placeholder: sensitive
secrets are always `<redacted>`; non-sensitive secrets use the schema
`example` value (or the first `enum_values` entry) when it is a safe
single-line value, otherwise a generic placeholder. Values are serialized
with dotenv quoting rules so every entry round-trips as one logical value.

- `--preview` prints the proposed file to stdout and writes nothing.
- `--if-exists keep` (default) leaves an existing file unchanged.
- `--if-exists merge` preserves the existing file byte-for-byte and appends
  only schema keys that are missing (a no-op when there are none). The
  destination is never read or written through a symlink.
- `--if-exists overwrite` replaces the whole file; the command prints a
  warning that existing content will be replaced before writing.

Writes are atomic and refuse symlinked paths (SW-06). Nothing secret-bearing
is ever written; no backup files are created.

### `import-env`

```bash
secretweaver import-env [--from <FILE>] [--preview]
                        [--on-conflict keep|overwrite-selected|cancel]
                        [--overwrite-keys <K1,K2,…>] [--no-confirm]
```

Imports dotenv entries from `--from <FILE>` (or stdin) into the stage's local
`.env` file next to the schema. The preview shows **key names and conflict
names only — never values**: keys absent from the destination are listed as
new, keys already present as conflicts, and keys not declared in the schema
are flagged.

- `--on-conflict keep` (default) keeps every existing value and adds keys the
  destination is missing.
- `--on-conflict overwrite-selected` replaces only the existing keys named in
  `--overwrite-keys` and adds the rest.
- `--on-conflict cancel` writes nothing.

Empty (`KEY=`) and masked (`****`) source values are never written over real
values; rejected keys are reported by name. Confirmation is read from the
controlling terminal, never from a piped source stdin; when no terminal is
available the command fails and asks for `--no-confirm`. A parse failure
(including an unterminated quoted value, reported by key and line) or a
cancellation leaves the destination unchanged, and the destination is
re-checked against the pre-import snapshot before anything is written.

The destination is never read or written through a symlink (SW-06), writes are
atomic, and the command warns when the destination is tracked by Git or not
ignored — it never edits `.gitignore` itself.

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
| `CI` | Sets the compatibility `--ci` flag; it does not enable a separate interactive or CI mode |

## Notes & invariants

- Secret values are never printed unless `--show-values` is passed.
- Every command is non-interactive and exits 0/1.
- Multi-provider stages (#15): every stage command runs through the
  orchestrator over the effective provider chain (base first, child last).
  Later providers override earlier ones in every read; write-only providers
  are written to but never read. A single-provider stage behaves exactly
  as before.
- Values containing whitespace/`#`/`=`/quotes are written back quoted with
  proper escaping by `.env` writes (single-line, escaped — multiline values round-trip via `\n`).

See also: [schema reference](../reference/schema-reference.md) ·
[providers](../reference/providers.md) ·
[CI/CD guide](../how-to/ci-cd.md) · [examples](../how-to/examples.md)
