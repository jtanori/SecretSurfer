# SecretWeaver Schema Reference

The `secretweaver.yaml` schema is the heart of SecretWeaver. This document
is the complete reference for version `"1"` of the format.

## Top-level structure

```yaml
version: "1"            # required, must be "1"
project:                # required
  name: "my-app"        # required
  description: "..."    # optional
stages:                 # required, at least one
  <stage-name>:
    description: "..."  # optional
    inherits_from: "<other-stage>"   # optional, Phase 2
    providers:          # required, non-empty
      - type: ...
secrets:                # optional (an empty schema is technically valid)
  <SECRET_NAME>:
    ...
groups:                 # optional, logical organization for bulk operations
  <group-name>:
    description: "..."
    secrets: [SECRET_NAME, ...]
```

## Stages and providers

Each stage maps to one or more providers. Provider order matters: every
stage command runs the effective provider chain through the orchestrator
(#15) — `push` writes to all providers, reads see the merged view (later
providers override earlier ones). A stage with `inherits_from`
may omit `providers` altogether — the chain's providers are then inherited
from ancestors (FR-SCH-7).

Supported providers in this build:

| `type`           | Status        | Notes                          |
|------------------|---------------|--------------------------------|
| `env_file`       | ✅ implemented | `path`, `create_if_missing` (default `true`) |
| `github_actions` | ✅ implemented | `repository`, `environment` (optional), `token_env_var` (default `GITHUB_TOKEN`); write-only |
| `shell`          | ✅ implemented | `name`, `push_command`, `pull_command`, `check_command`, `list_command`, `exists_command`; `{{key}}` template + secret on stdin (#14) |
| `aws_secrets_manager` | parsed, rejected at runtime | Phase 2.1 |
| `hashicorp_vault` | parsed, rejected at runtime | Phase 2.1 |
| `vercel`         | ✅ implemented | `project_id`, `team_id` (optional), `target` (optional list; default production/preview/development), `token_env_var` (default `VERCEL_TOKEN`); writes `encrypted` (#13) |

**Relative `env_file` paths are resolved against the directory that contains
the schema**, not the process working directory.

#### `env_file` format semantics

- `KEY=value` lines, `#` whole-line comments and blank lines are skipped.
- `export KEY=value` lines are accepted on read and preserved on writes
  (round-trip safe).
- Unquoted values cannot contain ` #` — everything from the first ` #`
  onwards is an inline comment. A `#` not preceded by whitespace is part of
  the value (`BARE=a#b` → `a#b`).
- Single-quoted values are literal; double-quoted values support escapes
  (`\\`, `\"`, `\n`, `\t`, `\r`) unescaped on read.
- Multiline values: a double-quoted value may span lines (read; raw
  newlines) and may contain `\n` escapes. Writes always emit the escaped
  single-line form.
- Empty values (`KEY=`) round-trip. Values with whitespace, `#`, `=`,
  quotes, or control characters are written double-quoted.

#### `shell` command templates

`push_command`, `pull_command` and `list_command` are required;
`check_command` and `exists_command` are optional. `{{key}}` is
substituted as a quoted shell word (use it bare in templates); the secret
is delivered on standard input and `{{value}}` is a configuration error;
`pull_command` exits 1 (or prints nothing) to mean "not
present" and any other failure is an error, as is a failing
`push_command`/`check_command`, while commands that hang are killed after
30 seconds and reported. Full contract:
[providers → `shell` details](providers.md#shell-details).

### Stage inheritance (Phase 2)

```yaml
stages:
  staging:
    inherits_from: local
    providers: [...]
```

Requirements are inherited from parent to child (resolved base-first);
`Required` wins over `Optional`. Cycles are rejected by `secretweaver
check`. The resolver lives in `src/stage/resolver.rs` and is enforced by
`validate`, `list` and `diff` — an inherited requirement behaves exactly as
if declared on the child stage (including `required_when` conditions whose
stages match any stage in the chain).

Providers are inherited too (FR-SCH-7): the effective providers of a stage
are those of the whole chain, base first and child last
(`effective_providers`). A child stage may therefore omit `providers`
entirely:

```yaml
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    inherits_from: local        # uses local's provider
```

A chain without any provider is an error that names the stage — `check`
rejects it up front. `info` shows each provider's `display_name()` (e.g.
`env_file (.env.local)`) next to the parent stage: `staging ← local`.

### Multi-provider behavior (Phase 2)

Every stage command runs its effective provider chain through the
orchestrator (#15, FR-PRV-7):

- **`push` writes to all providers** — one write per provider per secret.
  A provider that fails is reported by name and the command exits 1 after
  every provider was attempted.
- **Reads use the merged view** (`validate`, `list`, `diff`, `pull`):
  later providers override earlier ones (a child stage's value wins over
  its base's). `pull` merges the **readable** providers only — it never
  reads from a write-only provider.
- **Write-only providers contribute masked placeholders**: keys only they
  hold appear in `list`/`diff` as `***` and count as present for
  `validate`, but never run format/value checks.
- A stage with a single provider behaves exactly as before.

### Schema strictness

Unknown keys are rejected at parse time with a precise path
(`secrets.DATABASE_URL: unknown field 'requied' (supported: …)`), at every
level — top-level, `project`, `stages`, per-provider configuration (only
fields valid for that provider `type`), `required_when`, `generate`,
`provider_options`, `destinations` and `groups`. See ADR-0012 and ADR-0020.

## Explicit per-secret destinations (issue #129)

Existing schemas without explicit destinations keep their current behavior:
`push` fans out to every effective provider in the stage. To choose one
provider instance for one secret in one stage, give that provider an `id`
and put a single stage-to-ID entry on the secret:

```yaml
stages:
  production:
    providers:
      - type: env_file
        id: production-file
        path: .env.production
      - type: github_actions
        id: production-github
        repository: acme/service
        environment: production
secrets:
  DATABASE_URL:
    required: [production]
    destinations:
      production: production-github
```

An ID identifies a provider instance (not its type) and must be unique among
providers effective for that stage, including inherited providers. The
selected provider is the only destination for that secret in that stage; a
missing or invalid destination in explicit-routing use is an error, not a
fallback to fan-out. One destination per secret/stage is supported; deliberate
replication is outside this schema contract. `provider_options` remains
keyed by provider type and configures provider behavior—it does not route.

This field is new and strict schema validation means older binaries reject
schemas that use `id` or `destinations` (they report an unknown field rather
than silently ignoring routing). Check every CLI version that reads a shared
schema before adopting it.

### Migrating and rolling back routing schemas

- **Migrate deliberately:** add provider `id` values first, then give each
  routed secret a complete `destinations` map for every stage where it applies
  (required, optional, or conditional, including inherited stages).
- **Upgrade CLIs before enabling routed operations:** an older CLI
  rejects the routed schema (parser compatibility), but parser acceptance is
  distinct from command readiness. The reviewed CLI parses routing fields and
  fails closed on `push`, `pull`, `validate`, and other provider-backed
  commands for routed secrets — it does not perform those operations. Only
  upgrade every CLI that may read the schema **and** verify that required
  provider commands support routed operations before relying on routing.
  Preview the complete proposed rewrite and confirm it explicitly.
- **Roll back schema and CLI together:** an older CLI must reject routed
  schemas. Do **not** delete `destinations` (or `id`) as a downgrade shortcut
  to make an older binary accept the file: removing a secret's `destinations`
  opts it back into legacy fan-out to every effective provider in the stage,
  which can silently change where secrets are written. Restore the complete
  reviewed pre-migration schema revision alongside the corresponding CLI, or
  upgrade the CLI instead.
- **Compatibility is strict, not best-effort:** there is no ignore-unknown
  mode. If mixed CLI versions must read the same schema, keep routing out of
  that schema until all clients are upgraded.

A destination declaration does not itself authorize remote writes; normal
preview and confirmation requirements still apply. Schema amendment previews
redact values and require explicit confirmation before replacing the file.

## Secret definition

```yaml
secrets:
  STRIPE_SECRET_KEY:
    description: "Stripe API secret key"   # optional
    required: [staging, production]        # stages where the secret MUST exist
    optional: [local]                      # stages where it may exist
    required_when:                         # conditional requirements
      - condition: "ENABLE_BILLING == true"
        stages: [staging, production]
    format: string                         # see Formats
    pattern: "^sk_(test|live)_"            # regex, validated at `check` time
    example: "sk_test_0123..."             # placeholder, safe to commit
    default:                               # per-stage defaults (not pushed)
      local: "sk_test_1234"
    min_length: 32                         # exclusive of nothing — inclusive bound
    max_length: 128
    enum_values: [debug, info]             # required iff format is `enum`
    sensitive: true                        # default: true; masks value in `list`
    depends_on: [STRIPE_SECRET_KEY]        # dependency for validation ordering
    generate:                              # used by `secretweaver generate`
      type: random                         # random | uuid | hex
      length: 64
      charset: alphanumeric                # alphanumeric | hex | base64
    tags: [billing]                        # free-form labels
    provider_options:                      # per-provider overrides
      github_actions:
        scope: environment                 # or "repository"
        key_name: CUSTOM_NAME              # override the provider key name
```

`provider_options` is keyed by **provider type** (e.g. `github_actions`),
not by stage; each entry accepts only `scope` and `key_name` (anything else
is a parse error — see [Schema strictness](#schema-strictness)). For
`github_actions`, `scope` must be `repository` or `environment`; when unset,
the secret lands in `environment` if the stage provider sets one, else in
`repository`. The schema key stays stable for your `.env` files and
dependents; the provider uses `key_name` (e.g. `STAGING_DB_URL`) when
talking to the backend — `push --dry-run` and `info` show the effective
target, and `list_keys`/`diff` map provider names back to schema keys.

## Formats

`string` (default), `url`, `boolean`, `integer`, `json`, `base64`,
`enum` (requires `enum_values`), `pem`, `hex`.

Validation rules by format:

| Format    | Rule                                                  |
|-----------|-------------------------------------------------------|
| `url`     | parseable by WHATWG URL parser                        |
| `boolean` | `true/false/1/0/yes/no` (case-insensitive)            |
| `integer` | parses as 64-bit signed integer (no floats, no `1e5`) |
| `json`    | parses as JSON                                        |
| `base64`  | strict RFC 4648 standard alphabet decoding            |
| `hex`     | non-empty, ASCII hex digits only                      |
| `enum`    | value ∈ `enum_values`                                 |
| `pem`     | currently permissive                                  |
| `string`  | anything                                              |

## Dependencies (`depends_on`)

`depends_on` declares that a secret only makes sense when its dependencies
are present (example: `STRIPE_WEBHOOK_SECRET` needs `STRIPE_SECRET_KEY`).

During `validate`, a required secret whose dependency is absent is reported
as a **warning** (`skipped`), not an error. Errors fail the command (exit 1);
warnings fail only under `--strict`. The dependency graph must be acyclic;
`secretweaver check` rejects unknown references and cycles.

## Conditional requirements (`required_when`)

```yaml
required_when:
  - condition: "ENABLE_BILLING == true"
    stages: [staging, production]
```

Supported conditions (anything else is false):

- `NAME == value` — secret present and equal to `value`
- `NAME != value` — absent, or present and not equal
- `NAME exists`
- `NAME not_exists`

Conditions evaluate against the secrets actually present in the stage
(i.e. the contents of the configured provider).

## Groups

Groups are named sets of secrets. They do not change validation semantics;
they exist for bulk operations and for documentation. Group members must
reference defined secrets (enforced by `check`).

## Self-validation performed by `check`

1. YAML parses into the schema types (unknown `format` variants rejected).
2. `version == "1"`.
3. At least one stage.
4. All stage references exist (`required`, `optional`, `required_when.stages`,
   per-stage `default` keys, `inherits_from` — acyclic), and every stage's
   inheritance chain contains at least one provider (FR-SCH-7).
5. `enum` secrets declare non-empty `enum_values`.
6. All `pattern` regexes compile.
7. `min_length <= max_length`.
8. All group members reference defined secrets.
9. Dependency references exist and the graph is acyclic.

## Exit codes

`0` = valid / passed, `1` = invalid / failed. Machine output formats:
`--format json` and `--format github-actions`.
