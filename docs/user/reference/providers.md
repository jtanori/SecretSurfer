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
| `github_actions`  | ✅ implemented             | write-only REST API (sealed-box); environment/repository scopes; orchestrator-verified under #8 (mixed `env_file` stages: push writes both, pull reads `env_file` only, GitHub keys masked); live push: see #8; Phase 2 |
| `aws_secrets_manager` | 🧩 typed + factory stub | Phase 2.1 |
| `hashicorp_vault` | 🧩 typed + factory stub    | token/approle/kubernetes auth; Phase 2.1 |
| `vercel`          | ✅ implemented             | project env variables, `encrypted` writes, production/preview/development targets (#13); live checks 5a–5d green (#8, PR #100); Phase 2 |
| `shell`           | ✅ implemented             | generic escape hatch via `{{key}}` command templates with the value on stdin (#14); Phase 2 |

Non-implemented providers parse successfully in `secretweaver.yaml` (so
`check` can validate forward-looking schemas) but the provider factory in
`src/providers/mod.rs` returns `ProviderError::Unsupported` for them.

GitHub and Vercel HTTP clients do not follow redirects, including same-origin
redirects. Configure the final API base explicitly; this prevents credential
forwarding on redirects but may require updating older proxy/enterprise setups.
Remote collection JSON responses are capped at 8 MiB, and GitHub listings at
10,000 names; oversized or incomplete listings fail instead of implying
absence. The opt-in [`discover`](cli-reference.md#discover) flow selects one
scope and reports provider-facing names without retaining or printing values.

**Undeclared source keys are refused by default, across providers:** a
`push` whose source file carries keys absent from the schema fails before
any write, naming the keys; `--allow-undeclared` deliberately opts out of
schema enforcement (see the
[CLI reference](cli-reference.md#push)). Sources carrying extra keys now
fail until the keys are declared or the flag is used.

## `env_file` details

```yaml
providers:
  - type: env_file
    path: ".env.local"        # relative paths resolve against the schema dir
    create_if_missing: true    # default: true
```

Behavior:

- **Default push source**: `push` without `--from` reads its source from
  the nearest configured `env_file` — searched from the requested stage
  toward its ancestors and at any position within a stage's provider
  list. `./.env` is the fallback only when no stage in the chain
  configures an `env_file` provider.
- **Format**: `KEY=value` per line, `#` comment lines, blank lines ignored,
  optional matching single/double quotes around values.
- **Write safety (SW-06)**: writes are atomic (temp file + rename in the
  target directory) and refuse to follow symlinks anywhere in the path —
  `refusing to write {path}: path component {component} is a symbolic
  link -> {target}; pass the real path`. **On Unix, writes are
  component-swap resistant: a symlink planted anywhere in the path,
  before or during the write, cannot redirect the write outside the
  directories pinned by the fd walk** (every path component is opened
  `O_NOFOLLOW` relative to the previous directory fd; the `renameat` into
  the pinned directory is the commit point — a failure before it leaves
  the file untouched, a failure after it is reported as an unconfirmed
  durability error, never as "unchanged"). New files are `0600`;
  overwrites keep the file's existing mode. **On non-Unix the walk
  degrades to check-then-write with a TOCTOU residual**: a local attacker
  swapping components between the check and the write is out of scope
  beyond these controls, and the component-swap guarantee does not hold
  there.
- **Rewrite fidelity (SW-07)**: writes to an existing file are in-place
  merges — user comments, blank lines and their order are kept; an
  existing key's own line is rewritten in place (its `export` marker
  preserved); lines of deleted keys are removed; new keys are appended at
  the end; `# Managed by SecretWeaver` stays first, exactly once. New
  files keep the header-plus-entries form. Duplicate keys are rejected at
  parse time with `duplicate key '{key}' in {path} (lines {a} and {b});
  remove the stale line`.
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

**Error text** reports the HTTP status, the request id and the local hint
only — remote response text (the raw body or the API's `message` field)
is never displayed. The request id is response-controlled data like any
other: occurrences of the token or the just-submitted value are replaced
with `REDACTED` first, remaining characters are filtered to
`[A-Za-z0-9:_-]` (anything else becomes `?`), and the id is capped at 64
characters; if nothing valid remains, the request-id clause is omitted
entirely.

## `shell` details

User-defined commands run through `sh -c` — the escape hatch for backends
SecretWeaver has no native provider for (#14, FR-PRV-1).

```yaml
      - type: shell
        name: "internal-store"          # display name (default "shell")
        push_command: "internal-secrets set {{key}}"   # value arrives on stdin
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

**Placeholders and the stdin contract.** `{{key}}` is replaced by one
complete, single-quoted shell word (embedded quotes escaped), so it cannot
inject shell syntax — write templates with the placeholder **bare** and
let the tool do the quoting. Any other `{{…}}` belongs to whatever the
command pipes into (for example `docker ps --format '{{.Names}}'`) and is
passed through unchanged.

`{{value}}` is **no longer substituted inline** — it is a configuration
error. No expansion of the secret into the command string can keep it out
of a forked external command's argv. Instead the secret is delivered on
the command's **standard input** (raw bytes, EOF after), so a `push_command`
must read it there:

```yaml
push_command: "internal-secrets set-stdin {{key}}"   # reads the value from stdin
push_command: "sh -c 'read -r v; internal-secrets set {{key}} --value \"$v\"'"  # works, but see the warning
```

**The secret is never placed in any process's argv or environment by
SecretWeaver.** One deliberate exception is yours to make: a template that
explicitly reads stdin and passes the value onward as an argument (for
example `"$(cat)"` or `--value "$v"`) re-exposes it in *that* command's
argv, where `ps` and process accounting can see it. That is the user's
deliberate choice, and it is the reason the substitution itself was
removed rather than merely quoted.

Substitution is a single pass: a key whose name contains `{{key}}` is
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
`pull_command`/`list_command`/`exists_command` (and in `push_command`:
see above) — is a configuration error rather than a literal `{{value}}`
reaching the shell. An **empty** secret
value is not redacted from error text (there is nothing to redact).

**Process cleanup.** A timed-out command is killed as a **process group**,
so anything it started — `some-upload & wait`, a helper script — dies with
it instead of surviving in the background.

**Values** round-trip verbatim (whitespace, `#`, `=`, quotes), and the
conformance suite runs against whatever the provider declares
(capability contract, FR-PRV-9/ADR-0018): `can_read_values` yes,
`can_list_keys` always (`list_command` is required), `can_delete` no (`delete`
returns `Unsupported`), `supports_scoping` no.

## `vercel` details

```yaml
providers:
  - type: vercel
    project_id: "prj_xxxxxxxxxxxxx"   # required
    team_id: "team_xxxxxxxxxxxxx"     # optional; sent as teamId when set
    target: ["production"]            # optional; default: all three
    token_env_var: "VERCEL_TOKEN"     # optional; default: "VERCEL_TOKEN"
```

The provider manages **project** environment variables through the Vercel
REST API (`/v10/projects/{project_id}/env`, record reads/edits/deletes by
env id, health through `/v9/projects/{project_id}`). The token is read
from the named environment variable — never from the schema — and should
be a Vercel access token with read/write access to the project's
environment variables. `SW_VERCEL_API_URL` overrides the API base URL
(Enterprise proxies, tests) the same way `SW_GITHUB_API_URL` does for
GitHub Actions.

**Writes are `encrypted` and edit-only.** `push` creates a variable as
type `encrypted` for the configured `target` list (default: production,
preview and development), and updates by editing the existing record — a
variable is never deleted during an update, so a running deployment never
sees its secret vanish mid-push. An update also preserves a stricter
existing type: `sensitive`/`secret` records keep the write-only
protection their operator chose and are never downgraded to `encrypted`.
The API never reports `unchanged` (existence decides `created`/`updated`).

**Values are readable only when Vercel returns them decrypted.** The
list carries each record's *stored form*: the plaintext for a `plain`
value, but Vercel's undecrypted base64 envelope (`{"v":…,"c":…,"k":[…]}`)
for an `encrypted` one, and an empty string for a `sensitive` one whose
real value never comes back (`system` always, `sensitive` even for
write-access tokens — the decrypting read answers null). A stored form
is **no value**: mask text is never a value anywhere, and an empty
read-back or an undecrypted envelope is not a value where a value is
being protected. Such keys are shown masked (`****`), are **not**
format-checked
by `validate`, and are **not** written by `pull` — the same treatment
write-only providers' keys get. `pull` reports what it skipped, naming
the provider: `⚠ N secret(s) not pulled — the provider will not return
their values: KEY (vercel)`, and it **deletes** stale *placeholder* text
for those keys from the output file (`****` / `***` left by an earlier
run can never be pushed back over the real secret). A **real** local
value for a withheld key is never deleted — a human-entered value is
exactly what should stay for a key `pull` cannot fill in. A withheld
value never overrides another provider's readable value for the same
key — and neither does a masked placeholder in the general merged views
(`list`, `validate`): a later provider's withheld record cannot erase an
earlier provider's real value. As the last line of defense, `push` writes a value **only if it is a
real secret** — one predicate covers the whole family: never empty
(`KEY=`, or whitespace-only), never masked placeholder text (`****`,
`***`), padded or not, whatever put it in the source file. Classification
is on the **trimmed** value; the write itself is never altered — a real
value with surrounding whitespace (`"  real value  "`) keeps it exactly.
The rule, in one sentence: **mask text is never a value anywhere; an
empty value is not a value where a value is being protected.** An
`env_file`-only stage writes empty values — a supported value there
(`pull` writes `KEY=""`, and a file never held a secret to destroy) —
while any stage with a non-`env_file` provider refuses empty and
whitespace-only values. Deliberately narrow: a real secret that is
literally asterisks is skipped too. Skipped values are named in a
warning with the reason per key — `HOLD (empty)` vs `B_KEY
(placeholder)`, since the remedies differ (fill in the stub vs copy a
value). When real values remain, the rest is pushed; if *every* value in
the source is unwritable, `push` fails (exit 1) instead of writing
nothing, and an empty source still reports "No secrets found" and
exits 0. The error line is a stable interface — wrappers may match on
`every value in <source> is not a real secret: <key> (<reason>), …`.

**One record per key.** Vercel allows several records to share a key
(different targets or branches). SecretWeaver manages exactly one: the
record whose target set matches the configured `target` list exactly,
else — when exactly one record has the key — that record (retargeted on
the next write). When several compete with no exact match, `get`, `set`
and `delete` fail with an error naming the record ids; batch views
(`list`, `diff`) show such keys masked.

**Branch-scoped records are never managed.** A record carrying
`gitBranch` (a preview-only variable scoped to one git branch) is out of
scope for v0.2.0: it is invisible to SecretWeaver — never read, never
retargeted, never deleted, and skipped by `list`. Pushing a key that
only exists as a branch-scoped record **creates** a new project-wide
record rather than widening the branch one.

**Out of scope (v0.2.0):** setting `gitBranch` on created variables,
team-shared env vars, and pagination — one list call; if Vercel flags
the response as truncated (`pagination.next` cursor) the provider
refuses to continue rather than let keys silently read as missing.

**Errors** carry Vercel's `x-vercel-id` request id and say what to fix
for 401/403/404; they never echo the token or secret values and never
display remote response text. The request id is redacted against the
token and just-submitted value, filtered to `[A-Za-z0-9:_-]` and capped
at 64 characters (omitted if nothing valid remains), as in the GitHub
Actions error policy above.

**Capabilities** (all four declared, FR-PRV-9/ADR-0018): `can_read_values`
yes (where the API returns values), `can_list_keys` yes, `can_delete` yes,
`supports_scoping` yes (deployment targets).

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
