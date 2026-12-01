# CLI Reference

`secretweaver <command> [options]`

## Global options

Usable before **or** after the subcommand.

| Flag | Default | Description |
|---|---|---|
| `-c`, `--config <PATH>` | `secretweaver.yaml` | Path to the schema file. Relative `env_file` provider paths are resolved against the schema file's directory, not the CWD. |
| `-f`, `--format <FMT>` | `human` | Output format: `human`, `json`, `github-actions` (workflow commands `::error`/`::warning`) |
| `--ci` | off (can also be set by the `CI` env var) | Disable interactive setup; `init` uses the existing noninteractive starter template |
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

With a terminal on stdin and stdout, human output and no `--ci`, starts a
local-only guided setup. Choose a project and stages, optionally inspect each
selected dotenv file after confirming its path, add names manually, and choose
which names to include and where they are required or optional. Discovered
stages are suggestions, which can be edited or cleared. Choose an explicit
format hint (`string`, `url`, `boolean`, `integer`, `json`, `base64`, or `hex`);
the wizard never infers a format from a value. Enum, PEM and other schema
options are not offered here yet. Input files are limited to 1 MiB of UTF-8;
invalid or duplicate dotenv entries and symlink paths are refused. Setup is
limited to 128 stages, 4,096 names, 256 bytes per name and 8 KiB per answer.
Values are not displayed or copied into the schema. The proposed schema is
shown before confirmation. It does not create dotenv files or contact a remote
provider. Remote setup through the wizard is not yet implemented. Parent components (`..`) and symlink components are refused for
input and output paths; on non-Unix systems, an ancestor-swap race remains.

Without a terminal, with `--ci`, or with a non-human output format, writes the
existing starter template without prompting, preserving scripted behavior.
Both paths refuse to overwrite an existing schema. The generated schema passes
`secretweaver check`.

### `example`

```bash
secretweaver example --stage local                         # preview on stdout
secretweaver example --stage local --write                 # create .env.example
secretweaver example --stage local --output path --write   # create another file
secretweaver example --stage local --existing merge        # preview a merge
secretweaver example --stage local --existing merge --write
secretweaver example --stage local --existing overwrite     # preview replacement
```

Includes required, optional and conditionally required keys for the selected
stage and its inheritance chain, with empty values. It never reads providers
or copies schema defaults, examples, descriptions, or secret values. Without
`--write`, nothing changes. The default `--existing refuse` never overwrites;
`keep` leaves an existing file alone, `merge` adds missing empty entries while
preserving existing comments and formatting, and `overwrite` replaces the
file, including its comments. Preview the chosen action before adding `--write`.

Merge and overwrite refuse malformed or duplicate entries and **any non-empty
existing value**, including quoted whitespace and masks, rather than risking
user data. Unquoted surrounding whitespace is treated as dotenv formatting.
Existing comments are not scanned for secrets; review them before sharing.
The schema and configured dotenv secret files are refused as destinations,
including existing hard links on Unix. Paths containing `..` and visible symlink
components are refused; the parent must already exist. New Unix files are mode
0600. Unix replacement checks for changes just before writing but is not a
compare-and-swap: concurrent writers can still race it, and a post-commit error
may leave durability uncertain. New-file failures can leave a partial file.

On non-Unix systems, existing-file merge/overwrite is **preview-only**: the
current fallback cannot safely protect hard-linked files. New-file creation
and `keep` remain available, with an ancestor-swap race in non-Unix path checks.
Invalid dotenv key names fail the command.

### `import-env`

```bash
secretweaver import-env --from exported.env --output .env.local
secretweaver import-env --from vercel-export.env --output .env.local --write
cat exported.env | secretweaver import-env --from - --output .env.local --conflict overwrite --write
```

Imports **dotenv data**, not arbitrary provider CLI status output. `--from -`
reads stdin; the command never prompts, so it cannot consume piped secrets as
answers. The default is a names-only preview and `--conflict keep`. `--write`
explicitly applies it; `--conflict overwrite` opts into replacing differing
values; repeat `--overwrite-key NAME` to overwrite only selected keys instead.
A selected key absent from the input is an error. Empty or masked (`***`/`****`) input values are always skipped,
including on overwrite. The command rejects malformed, duplicate, NUL-containing,
non-UTF-8 or over-1-MiB input and does not edit the schema or contact providers.
It preserves unrelated lines and comments; existing destinations use the
provider's atomic replacement on Unix, while new files are exclusively created.
The schema path and existing hard links to it on Unix are refused as outputs.
Input and output symlink components and `..` are refused. On non-Unix systems,
changes to existing files are **preview-only** because the fallback cannot
safely protect hard-linked files; creating a new file and no-op imports remain
available. An ancestor-swap race remains on non-Unix. A concurrent writer can
still race path and change checks on all platforms; coordinate concurrent
writers. A new-file write error can leave a partial file, and a Unix replacement
may report uncertain durability after the commit point.
The destination contains secrets: check Git tracking and ignore status before
committing; the command does not modify `.gitignore`. A provider CLI cannot
recover values the provider refuses to return.

### `migrate-routing`

```bash
secretweaver migrate-routing
secretweaver migrate-routing --format json
secretweaver migrate-routing --choose-destinations   # interactive preview only
```

Preview proposed stable provider IDs and per-stage routes for an existing
legacy schema. The initial plan includes every inherited provider and every
**declared** secret, preserving the legacy fan-out for those names. It does not
expand per-secret provider scope or key overrides. Routed mode will not support
legacy `--allow-undeclared` fan-out.

This is **preview only**: the command does not contact providers, run shell
adapters, modify the schema or persist IDs. `--choose-destinations` lets you
narrow each proposed route interactively, including to no destinations; menu
numbers identify instances only within that preview. Enter keeps all inherited
providers for that route, and `q` cancels. **Selections are discarded on exit**;
applying a comment-preserving migration and routed writes are not implemented.
The option requires a terminal, human output, and no `--ci`; it never treats
piped input as consent. The schema must be a regular file of at most 1 MiB;
symlink path components are refused. On
non-Unix systems the path check is best-effort and a concurrent path swap may
race the read. Large route expansions, including excessive repeated route-name
bytes, are refused rather than returning a partial plan. Routed schemas can be
used only with the names-only `push
--dry-run` described below; routed writes and other routed commands remain
unsupported.

### `discover`

```bash
secretweaver discover --stage production                 # offline target preview
secretweaver discover --stage production --format json   # offline preview
secretweaver discover --stage production --choose        # terminal selection and confirmation
```

The default is an offline preview of configured GitHub Actions and Vercel
scopes, including inherited providers, their API bases and project/repository
identifiers. No credentials or provider values are shown, and no provider is
contacted. `--choose` requires human output, an interactive terminal and no
`--ci`. Select exactly one displayed scope and explicitly confirm before the
read. Cancellation or EOF never initiates a request. The choice and target are
bound to the same in-memory configuration snapshot; menu numbers and the
positional `stage:index` IDs are not persistent routing IDs. No shell adapter
is run, no files are changed, and discovery does not configure a provider or
persist a schema mapping. Routed draft schemas are not supported here.

GitHub returns provider-facing names only, not values; repository and configured
environment scopes are separate choices. Pagination must stay within the
selected scope and advance sequentially. Names are not reverse-mapped through
schema `key_name` overrides. Vercel requires a project-wide environment listing
that may return values for **other targets** as well; values are discarded,
then names are filtered to the selected target. Branch-scoped records are
excluded. Withheld values cannot be recovered; use a trusted local or manual
source. Missing credentials, 403/404, partial pages, malformed or ambiguous
metadata and invalid names return an error/unknown, never an empty success.
Names alone do not prove write access, value equality, or safe mutation. Empty
and masked values are never displayed. API endpoints must use HTTPS except for
loopback-IP test endpoints; URLs with userinfo, query or fragment are rejected.
Never put credentials in an API base path. A default Vercel account is not
independently verified. Discovery output is human-only after selection.

### `doctor`

```bash
secretweaver doctor --stage local
secretweaver doctor --stage local --example-output .env.example
secretweaver doctor --stage local --import-output .env.local
secretweaver doctor --stage production --check-remotes --format json
```

By default, checks the local schema, dependencies, stage, configured dotenv
paths and PATH candidates, and lists configured provider targets (including
inherited ones). A missing dotenv file is a warning when configured to be
created later, otherwise a failure. `--check-remotes` explicitly opts in to read-only
project/repository connectivity checks for **all** listed GitHub and Vercel
providers in the stage's inheritance chain. Check the default report before
opting in. A reachable project does not establish secret read or write
permissions; they remain unknown. A failed or unavailable requested check
exits 1. Shell adapters are never executed by doctor, even with this flag.

Doctor inspects PATH for the first SecretWeaver executable candidate and for
Git and Rust compiler candidates, without running any of them. Missing tools or
a different SecretWeaver candidate are warnings; a Rust candidate's version
and MSRV remain unknown. Rust 1.89 or later is needed to build from source,
not to run the installed binary. These are hints, not proof of shell resolution,
identity or executability: aliases, shell functions, platform extensions, ACLs
and races can change the result.

`--example-output PATH` explicitly checks a prospective `example` destination
without reading the output file or creating any probe. It flags obvious unsafe
paths and protected schema/configured secret paths (including Unix hard links),
and warns if an example already exists. On Unix it also asks the OS whether
the parent currently permits effective-user write and search access; on other
platforms this check is unknown. An access pass is only a point-in-time hint,
not proof of a safe or successful write: filesystem restrictions, race
conditions, quotas and existing contents still matter. Non-Unix hard-link
aliases cannot be reliably identified by this check. A detected unsafe path or
denied Unix directory access exits 1.

`--import-output PATH` performs the same advisory path and parent-access checks
for a prospective `import-env` destination, without reading it or creating a
probe. It refuses a known schema alias, including Unix hard links, but allows a
configured dotenv file as a destination. Existing files are warnings: preview
conflicts before applying. On non-Unix, hard-link identity is unknown and
changes to existing destinations remain preview-only. Both options may be used
together. Without the corresponding option a particular output path and its
writability are not checked; neither diagnostic authorizes a write or removes
concurrent-change risks.

JSON contains `passed`, `checks`, `configured_providers`, and `remote_checks`;
warnings and unknown checks not explicitly requested do not fail the command.
Human and JSON formats are supported; GitHub Actions format is not yet
supported.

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

For legacy schemas, pushes every secret from a dotenv file into **all** of the
stage's providers (base first, child last). Default source: the stage's configured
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

For a draft schema with explicit routing, only `push --dry-run --stage STAGE
--from FILE` is supported. It validates all names and displays selected IDs,
provider targets and possible overlaps without contacting providers or printing
values. It rejects duplicate, undeclared or unrouted source names and the
`--allow-undeclared` flag. The source must be a regular UTF-8 dotenv file of at
most 1 MiB and 4,096 keys, without symlink components or `..`; stdin is not
supported here. The preview identifies empty and masked source values, which
would not be written in routed mode, without showing them. It checks usable values
with destinations against declared format, pattern, byte-length and enum rules;
failures are reported by name without values, patterns or lengths. PEM remains a
permissive format, matching existing validation. Empty, masked and no-destination
values are not checked. This informational preview exits successfully even when
such checks fail; it is not a write authorization. Stage-wide requirements,
provider configuration and actual remote impact are **not** verified. Missing
overlap warnings do not prove targets distinct. Routed writes and other routed
CLI operations remain disabled; on non-Unix systems path checks can race a
concurrent swap. Pattern checks have separate resource limits and refuse the
preview rather than return a partial report.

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
secretweaver diff --stage <STAGE> --per-provider
secretweaver diff --stage <STAGE> --per-provider --include-remote --format json
secretweaver diff --stage <STAGE> --compare-from SOURCE --compare-to DESTINATION
secretweaver diff --stage <STAGE> --compare-from SOURCE --compare-to DESTINATION --format json
```

Without the new flags, compares schema ↔ providers (union of the keys across
the stage's providers): lists `MISSING` (required/optional) and
`NOT IN SCHEMA` keys, or `Everything is in sync!`. A skipped provider fails
the command instead of comparing against part of the stage; this legacy
behavior and its exit codes are unchanged.

`--per-provider` instead reports each effective provider instance and scope,
including inherited instances, with names and `present`, `missing`, or
`unknown`—never values or value equality. Instance IDs are `stage:index`
(one-based declaration order), useful for reading this report but **not**
stable routing identifiers. Remote providers are unknown by default;
`--include-remote` explicitly opts in to read-only presence checks for **all**
GitHub and Vercel instances inherited by the stage. Review the provider list
first using `doctor`. Shell adapters are never executed in this mode. Missing
credentials, denied access, invalid/incomplete pages, and ambiguous scopes
are unknown and make the report incomplete (exit 1); missing keys alone do
not change the legacy success exit convention. Empty requirement sets are
also unknown rather than proof of access. JSON contains `complete`,
`values_compared`, and per-provider entries and scopes. Human and JSON formats
are supported; GitHub Actions format is not supported in this mode.

`--compare-from` and `--compare-to` explicitly select two existing local
files for a separate, read-only comparison against one effective dotenv provider
(including inherited providers). The destination must match exactly one known
provider instance; source and destination must be different. This mode never
calls providers, executes adapters, or contacts remotes. It cannot be combined
with `--per-provider` or `--include-remote`, and does not support routed draft
schemas. IDs in its report are positional and are not durable routing IDs.

The names-only JSON arrays and human summary mean:

- `created`: declared source keys with a usable value and no destination entry;
- `updated` / `unchanged`: declared source keys with usable values on both
  sides that differ / match after dotenv parsing;
- `unknown`: source keys whose source or destination value is empty or masked;
- `missing`: stage-relevant keys absent from the destination; `extra`: destination
  keys not declared in the schema; `missing_from_source`: stage-relevant keys
  absent from the source.

Conditional names are included without evaluating their conditions. All declared
source keys are compared, even if not stage-relevant, matching legacy push's
scope; undeclared source keys are rejected. `complete` is false and the command
exits 1 if a comparison is unknown or a relevant source name is absent. Missing
and extra destination names alone do not change exit status. `values_compared`
is true only if at least one pair of usable values was actually compared. The
report is a snapshot, not authorization to write or a guarantee about later
file contents. No values or fingerprints are shown.

Both files and the schema must be regular UTF-8 files no larger than 1 MiB;
malformed/duplicate dotenv entries and visible symlink components are refused.
Unix checks identify hard-link aliases for selected files. On non-Unix systems,
canonical-path checks cannot detect distinct hard links and an ancestor swap
can race path checks. The two files are read separately and concurrent changes
can race the snapshot; coordinate with other writers.

GitHub returns Actions secret names, **not values**. Vercel presence is per
configured deployment target and excludes branch-scoped records; its API may
withhold secret values. Presence does not establish equal values, write
permissions, or that the provider can uniquely manage the record. The report
covers declared stage-relevant names, not undeclared remote extras.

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
