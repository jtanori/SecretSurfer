# Real-World Examples

Four worked scenarios. Each shows the schema, the commands, and what you see.
Phase 1 uses the `env_file` provider everywhere; cloud providers are Phase 2
and marked accordingly.

## Scenario A — Solo developer, single project

Goal: stop committing `.env` by accident; make onboarding a one-liner.

```yaml
# secretweaver.yaml
version: "1"
project:
  name: "my-side-project"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  DATABASE_URL:
    required: [local]
    format: url
    pattern: "^postgres(ql)?://"
  STRIPE_SECRET_KEY:
    required: [local]
    optional: []
    pattern: "^sk_(test|live)_"
    generate:
      type: random
      length: 32
    example: "sk_test_0123456789abcdef"
```

```bash
secretweaver check
secretweaver validate --stage local
echo 'DATABASE_URL=postgresql://localhost/dev' > .env.local   # gitignored
```

Onboarding for a teammate:

```bash
git clone … && secretweaver check   # they immediately see which secrets exist
```

## Scenario B — Team of 5, multiple services

Monorepo with three services; one shared schema or per-service schemas.

Pattern: keep **one schema per service** in its directory; share the shape
of secrets via groups for bulk ops.

```yaml
groups:
  database:
    secrets: [DATABASE_URL, DB_PASSWORD, DB_URL]
  payments:
    secrets: [STRIPE_SECRET_KEY, STRIPE_WEBHOOK_SECRET, ENABLE_BILLING]
```

Validation in CI per service:

```yaml
- run: secretweaver check
- run: secretweaver validate --stage production --ci --format github-actions
```

The GitHub Actions provider ships since Phase 2 — see
[Scenario D](#scenario-d--github-actions-scoping).

## Scenario C — Tool SecretWeaver doesn't (yet) support

Company stores secrets in an internal service. The **Shell provider**
(#14) solves it without waiting for a native provider — the commands run
through `sh -c` with `{{key}}` substituted as a quoted shell word (write
the placeholder bare) and the secret value delivered on the command's
**standard input** (`{{value}}` inline substitution was removed: it would
re-expose the secret in the command's argv):

```yaml
stages:
  production:
    providers:
      - type: shell
        name: "internal-store"
        push_command: "internal-secrets set-stdin {{key}}"   # reads the value from stdin
        pull_command: "internal-secrets get {{key}}"
        check_command: "internal-secrets ping"
        list_command: "internal-secrets keys"
        exists_command: "internal-secrets has {{key}}"
```

`secretweaver push`, `validate`, `list` and `pull` all work against it:
`pull_command` exits 1 to mean "not present" (any other failure is an
error), a failing `push_command` fails the run with its exit code, and a
hanging command is killed after 30 seconds and reported. See
[providers → `shell` details](../reference/providers.md#shell-details)
for the full contract.

## Scenario D — GitHub Actions scoping

Repository secrets vs. environment secrets. Schema:

```yaml
stages:
  production:
    providers:
      - type: github_actions
        repository: "org/repo"
        environment: "production"        # GitHub environment holding the secrets
secrets:
  PROD_DATABASE_URL:
    required: [production]
    provider_options:
      github_actions:
        scope: environment       # repository | environment
        key_name: PROD_DB_URL    # optional: provider-side key override
  DEV_DATABASE_URL:
    required: [staging]
    provider_options:
      github_actions:
        scope: repository
```

(`environment` names the GitHub environment — it belongs on the stage's
provider config and in `scope`, not as a `provider_options` key;
`scope: environment` plus `key_name:` are the only per-secret overrides.)

```yaml
- name: Push new secrets to GitHub
  run: secretweaver push --stage production --ci
  env:
    # Fine-grained PAT (Repository permissions → Secrets: read and write)
    # stored as SECRETS_ADMIN_TOKEN — the automatic GITHUB_TOKEN cannot
    # manage Actions secrets.
    GITHUB_TOKEN: ${{ secrets.SECRETS_ADMIN_TOKEN }}
```

GitHub secrets are write-only: `exists()` works, `get` returns masked values,
and `list` shows names with `****`.

## Scenario E — Local + CI/CD parity

Same schema validates in all three places:

| Where | Command |
|---|---|
| Local dev | `secretweaver validate --stage local` |
| Pull request | `secretweaver validate --stage staging --ci --format github-actions` |
| Release | `secretweaver validate --stage production --ci --strict --format json` |

With `--strict`, even dependency-skipped optional-ish secrets fail the
release gate — flip it per stage as your policy matures.
