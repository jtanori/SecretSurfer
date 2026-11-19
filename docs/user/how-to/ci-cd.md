# CI/CD Guide

SecretWeaver is built for pipelines: deterministic exit codes, no
interactivity, and machine-readable output.

## Exit codes

| Code | Meaning |
|------|---------|
| `0`  | success, or `validate` passed |
| `1`  | any failure, or `validate` found errors (or warnings with `--strict`) |

## GitHub Actions (validation gate)

```yaml
name: Validate secrets

on:
  pull_request:
    paths:
      - 'secretweaver.yaml'
      - '.github/workflows/**'
  push:
    branches: [main]

jobs:
  secretweaver:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Install SecretWeaver
        run: |
          curl -sSL https://github.com/jtanori/SecretSurfer/releases/latest/download/secretweaver-installer.sh | sh

      - name: Check schema validity
        run: secretweaver check --format github-actions

      - name: Validate schema-referenced secrets
        run: secretweaver validate --stage production --ci --format github-actions
        env:
          # Provider credentials go here — for the github_actions provider,
          # the automatic GITHUB_TOKEN cannot manage secrets; use a PAT.
          GITHUB_TOKEN: ${{ secrets.SECRETS_ADMIN_TOKEN }}
```

Errors are emitted as `::error title=SecretWeaver::KEY: detail` annotations
(and warnings as `::warning`), so they appear inline on the PR diff.

## JSON output for custom tooling

```bash
secretweaver validate --stage local --ci --format json
```

```json
{
  "stage": "local",
  "passed": true,
  "errors": 0,
  "warnings": 0,
  "total_secrets": 8,
  "present_secrets": 6,
  "issues": [
    { "secret": "REDIS_URL", "is_error": false, "detail": "skipped (REDIS_URL not set)" }
  ]
}
```

`secretweaver check --format json` prints `{"valid": true, ...}`.

## Common pipeline patterns

**Schema lint on every PR** — cheap, catches typos in `secretweaver.yaml`:

```yaml
- run: secretweaver check
```

**Fail on warnings** — enforce zero-tolerance for e.g. production:

```yaml
- run: secretweaver validate --stage production --ci --strict
```

**Environment parity check** — surface drift between schema and provider:

```yaml
- run: secretweaver diff --stage production
```

## This repository's own CI

`.github/workflows/ci.yml` builds and tests the crate on pushes and PRs
(`cargo build`, `cargo test`, plus a small smoke test of the binary).

## Tips

- Commit `secretweaver.yaml`; never commit `.env*` files (the default
  `.gitignore` does this).
- The schema is safe to commit: it contains metadata, not values.
- `--ci` is accepted for compatibility; the CLI is always non-interactive
  (currently no effect). The `CI` environment variable is likewise accepted
  (clap reads it into the same flag) and likewise has no effect.

## GitHub Actions (pushing secrets)

With the `github_actions` provider, `push` encrypts values client-side with
the repository/environment public key and uploads them to GitHub — values
never transit or persist unencrypted:

```yaml
jobs:
  sync:
    runs-on: ubuntu-latest
    steps:
      - run: secretweaver push --stage production --ci
        env:
          # The automatic GITHUB_TOKEN cannot manage Actions secrets —
          # use a fine-grained PAT (Secrets: read and write) stored as
          # a repository secret, e.g. SECRETS_ADMIN_TOKEN.
          GITHUB_TOKEN: ${{ secrets.SECRETS_ADMIN_TOKEN }}
```

`push --dry-run` prints the effective plan (`scope · KEY` per secret) without
any credentials. Scope defaults to the stage provider's `environment` when
set (repository otherwise) — see
[providers](../reference/providers.md#github_actions-details). For GitHub
Enterprise Server, set `SW_GITHUB_API_URL` (e.g.
`https://ghe.example.com/api/v3`). `validate` on a github_actions stage
needs a working token (it lists secret names; values are never read).
