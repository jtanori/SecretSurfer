# Providers

Providers are the backends SecretWeaver reads from and writes to. Every
provider implements the `SecretProvider` trait (`src/providers/traits.rs`):

```rust
#[async_trait]
pub trait SecretProvider: Send + Sync {
    fn name(&self) -> &str;
    async fn health_check(&self) -> Result<(), ProviderError>;
    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError>;
    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError>;
    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError>;
    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError>;
    async fn exists(&self, key: &str) -> Result<bool, ProviderError>;
    async fn list_keys(&self) -> Result<Vec<String>, ProviderError>;
    async fn set_many(&self, secrets: &[(&str, &str)]) -> Result<Vec<(String, WriteResult)>, ProviderError>;
}
```

## Status matrix

| Provider          | Status                    | Notes |
|-------------------|---------------------------|-------|
| `env_file`        | ✅ implemented             | local `.env` files; MVP |
| `github_actions`  | ✅ implemented             | write-only REST API (sealed-box); environment/repository scopes; Phase 2 |
| `aws_secrets_manager` | 🧩 typed + factory stub | Phase 2.1 |
| `hashicorp_vault` | 🧩 typed + factory stub    | token/approle/kubernetes auth; Phase 2.1 |
| `vercel`          | 🧩 typed + factory stub    | production/preview/development targets; Phase 2 |
| `shell`           | ✅ implemented             | generic escape hatch via `{{key}}`/`{{value}}` command templates (#14); Phase 2 |

Non-implemented providers parse successfully in `secretweaver.yaml` (so
`check` can validate forward-looking schemas) but the provider factory in
`src/providers/mod.rs` returns `ProviderError::Unsupported` for them.

## `env_file` details

```yaml
providers:
  - type: env_file
    path: ".env.local"        # relative paths resolve against the schema dir
    create_if_missing: true    # default: true
```

Behavior:

- **Format**: `KEY=value` per line, `#` comment lines, blank lines ignored,
  optional matching single/double quotes around values.
- **Writing**: values containing whitespace, `#`, `=`, quotes or nothing are
  written double-quoted with `\\` and `\"` escapes; other values are written
  bare. Parent directories are created as needed.
- **Round-tripping**: double-quoted values are unescaped on read.
- **Supported constructs**: `export KEY=value` round-trips; unquoted inline
  ` #` comments are stripped; multiline values via raw double-quoted blocks
  or `\n` escapes round-trip losslessly.

Every provider runs the shared, capability-gated conformance suite in
`src/providers/conformance.rs` (FR-PRV-9) for the checks its
`capabilities()` declare: health check, set semantics and `exists` always;
value round trips and the special-character round trip when
`can_read_values`; `list_keys` and `delete` when declared. The suite
returns its failures instead of panicking. The `.env` provider runs it as
a unit test and passes every check. Write-only providers
(`github_actions`) skip the value round trips and instead verify
encryption-on-the-wire against a mock HTTP server.

## `github_actions` details

```yaml
providers:
  - type: github_actions
    repository: "octocat/hello-world"
    environment: "production"        # optional; omit for repository-only secrets
    token_env_var: "GITHUB_TOKEN"    # optional; this is the default
```

**Authentication.** The token is read from `token_env_var` (default
`GITHUB_TOKEN`) — never from the schema. The automatic `GITHUB_TOKEN`
**cannot manage Actions secrets** (there is no `secrets` job permission
key) — use a fine-grained PAT with *Repository permissions → Secrets (read
and write)* or a classic PAT with `repo`, stored as a repository secret:

```yaml
steps:
  - run: secretweaver push --stage production --ci
    env:
      GITHUB_TOKEN: ${{ secrets.SECRETS_ADMIN_TOKEN }}
```

(or set `token_env_var: SW_SECRETS_TOKEN` on the provider and expose that
variable instead).

**Write-only.** GitHub never returns secret values over the API. `get`
returns `****`, `diff` works on key presence only, and the value-dependent
checks in `validate` are skipped (presence and dependencies still enforced;
needs network + token). `pull` is rejected with guidance.

**Scope resolution** (`provider_options.github_actions.scope`, per secret;
see ADR-0013):

| stage provider `environment:` | `scope`        | pushed to                        |
|-------------------------------|----------------|----------------------------------|
| unset                         | unset          | repository secrets               |
| unset                         | `repository`   | repository secrets               |
| unset                         | `environment`  | **error** — set `environment:` on the stage provider |
| set                           | unset          | that environment's secrets       |
| set                           | `environment`  | that environment's secrets       |
| set                           | `repository`   | repository secrets               |

`key_name` overrides the provider-facing name (`PROD_DB_URL` for schema key
`PROD_DATABASE_URL`); the schema key stays stable. Secret names must match
`[A-Za-z_][A-Za-z0-9_]*` and must not start with `GITHUB_`.
`secretweaver info` shows the effective scope/key per secret, and
`push --dry-run` prints the resolved plan without needing a token.

**GitHub Enterprise Server:** set `SW_GITHUB_API_URL` to the API root, e.g.
`https://ghe.example.com/api/v3` (default `https://api.github.com`).

That base is also the trust anchor for the token. Listing secrets follows the
API's `Link` pagination, and a `rel="next"` URL on a different origin (scheme,
host or port) is refused instead of being sent the PAT — an endpoint should not
be able to move your credential elsewhere just by answering a request. A
refusal therefore means either a misconfigured `SW_GITHUB_API_URL` or an
endpoint you should not be pointing a PAT at.

The check covers the origin *and* the API base path: with a
`SW_GITHUB_API_URL` like `https://ghe.example.com/api/v3`, a `Link` URL on the
same host but a different path (`…/elsewhere`, or a look-alike `…/api/v3x`) is
refused before the token is attached. The check is applied at every
percent-decoding layer (with backslashes treated as separators and `..`
resolved), so an encoded traversal such as `..%2f..%2f` in a `Link` URL is
refused as well; a path that stays encoded beyond eight decoding layers is
refused conservatively. A base at the origin root
(`https://api.github.com`) serves its whole API there and therefore scopes
nothing on the path.

**Values** are encrypted client-side (NaCl sealed box, `crypto_box_seal`)
against the per-scope public key; 401/403/404/422 map to errors with
remediation hints (token validity, PAT permission for secrets, repository
spelling/visibility, name rules).

## `shell` details

User-defined commands run through `sh -c` — the escape hatch for backends
SecretWeaver has no native provider for (#14, FR-PRV-1).

```yaml
      - type: shell
        name: "internal-store"          # display name (default "shell")
        push_command: "internal-secrets set {{key}} --value {{value}}"
        pull_command: "internal-secrets get {{key}}"
        check_command: "internal-secrets ping"   # optional
        list_command: "internal-secrets keys"    # required
        exists_command: "internal-secrets has {{key}}"  # optional
```

| field | required | meaning |
|---|---|---|
| `name` | no (default `shell`) | instance label shown by `info` and in warnings |
| `push_command` | yes | runs on `set` |
| `pull_command` | yes | runs on `get`; its stdout is the value |
| `list_command` | **yes** | runs on `list_keys`; one key per stdout line (see below) |
| `check_command` | no | runs on health check |
| `exists_command` | no | runs on `exists`; `true`/`1`/`yes` (case-insensitive) means present; without it, `exists` falls back to `get` |

`list_command` is required because every read the CLI does (merged `list`,
`diff`, `validate`, `pull`) lists keys before reading any value. A shell
provider without it would fail those commands outright, so `check` rejects the
configuration up front instead.

**Placeholders.** `{{key}}` and `{{value}}` are each replaced by one
complete, single-quoted shell word (embedded quotes escaped), so neither
can inject shell syntax — write templates with the placeholders **bare**
and let the tool do the quoting. Only those two names are placeholders:
any other `{{…}}` belongs to whatever the command pipes into (for example
`docker ps --format '{{.Names}}'`) and is passed through unchanged:

```yaml
push_command: "internal-secrets set {{key}} --value {{value}}"
```

A simple value still works inside template single quotes (e.g.
`echo '{{key}}={{value}}' >> f`), but a value containing quotes or shell
metacharacters then misbehaves — keep placeholders bare. Substitution is a
single pass, so a key that itself contains `{{value}}` or `{{key}}` is
inserted literally and never expanded again.

**Exit codes and timeouts.** `pull_command` and `exists_command` answer
"not present" in exactly two cases: **exit status 1** (the convention shared
by `grep`, `test` and `[`) or, for `pull_command`, **empty stdout**. Any
other non-zero status — 127 for a missing binary, 2+ for a failing backend —
is an **error** that reports the command and exit code, because a typo or an
outage must not read as "the secret is absent" (that would skip the secret's
format checks and mask the failure). A failing `push_command` or
`check_command` is always an error that reports the exit code. A command that
hangs is killed after **30 seconds** and reported — including `pull_command`,
where a hang is not an "absent" answer. Secret values are redacted from error
output.

**Values are taken verbatim.** `pull_command` stdout has only its final
newline removed: leading and trailing spaces are part of the value, and so
are further lines (use `printf`, not `echo`, when exact bytes matter).
A placeholder the command has no value for — `{{value}}` in
`pull_command`/`list_command`/`exists_command` — is a configuration error
rather than a literal `{{value}}` reaching the shell. An **empty** secret
value is not redacted from error text (there is nothing to redact).

**Process cleanup.** A timed-out command is killed as a **process group**,
so anything it started — `some-upload & wait`, a helper script — dies with
it instead of surviving in the background.

**Where the value goes.** The substituted value is part of the command
string, so it is visible in the process table (`ps`) on a multi-user host.
Pass it on stdin or via a file *inside* the command (the placeholder itself
is only substituted into the template text) if that matters to you.

**Values** round-trip verbatim (whitespace, `#`, `=`, quotes), and the
conformance suite runs against whatever the provider declares
(capability contract, FR-PRV-9/ADR-0018): `can_read_values` yes,
`can_list_keys` always (`list_command` is required), `can_delete` no (`delete`
returns `Unsupported`), `supports_scoping` no.

## Design contract (all providers)

- What a backend supports is declared through `capabilities()`
  (FR-PRV-9, ADR-0018):

  | provider | can_read_values | can_list_keys | can_delete | supports_scoping |
  |---|---|---|---|---|
  | `env_file` | yes | yes | yes | no |
  | `github_actions` | no | yes | yes | yes |
  | `shell` | yes | yes (`list_command` required) | no | no |

- `get`/`get_all` may return values only when `can_read_values` is set.
  GitHub Actions secrets are write-only; the provider exposes
  `exists()`/`list_keys()` and masks values as `****` on `get_all`
  (FR-PRV-4). `pull` is refused for such providers before any network call.
- `list_keys` never returns values.
- The CLI never logs values unless `--show-values` is explicitly passed to
  `list`.

## Adding a provider

1. Create `src/providers/<name>.rs` implementing `SecretProvider`.
2. Register the module in `src/providers/mod.rs` and extend
   `create_provider`.
3. Add the variant's serde wiring in `src/schema/types.rs` if missing.
4. Run the conformance suite from the provider's `#[cfg(test)]` module.
5. Document the provider in this file and in [`schema-reference.md`](schema-reference.md).

Phase 2 provider notes (auth, API endpoints, encryption) are in
[`../../engineering/distribution.md`](../../engineering/distribution.md) and [`../../engineering/roadmap.md`](../../engineering/roadmap.md).
