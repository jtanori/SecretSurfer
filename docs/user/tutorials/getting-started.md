# Getting Started with SecretWeaver

This tutorial takes you from nothing to a validated, working secrets setup for
a real project. Time to completion: ~15 minutes.

> **Requirements**: Rust 1.89+ and the `secretweaver` binary
> ([installation](../../engineering/development.md#installing-the-binary-locally)):
> `cargo install --path .` from the repository, or `cargo run -- <args>` while
> developing.

## 1. Create a sample project

```bash
mkdir my-app && cd my-app
secretweaver init          # writes my-app/secretweaver.yaml
```

`init` scaffolds a schema with three stages (`local`, `staging`,
`production`) and three example secrets. Look at it:

```bash
cat secretweaver.yaml
```

The key ideas: SecretWeaver stores **metadata about your secrets, never the
values** — so `secretweaver.yaml` is safe to commit. Values live in `.env`
files (or providers) that you never commit.

## 2. Define your secrets

Edit `secretweaver.yaml` for your app — for example:

```yaml
secrets:
  DATABASE_URL:
    description: "PostgreSQL connection string"
    required: [local, staging, production]
    format: url
    pattern: "^postgres(ql)?://"
    sensitive: true

  LOG_LEVEL:
    description: "Application log level"
    required: [local, staging, production]
    format: enum
    enum_values: [debug, info, warn, error]
    default:
      local: debug
      production: warn
    sensitive: false
```

Every field is documented in the
[schema reference](../reference/schema-reference.md).

## 3. Check the schema itself

```bash
secretweaver check
# ✓ Schema is valid
#   Project:  my-project
#   Stages:   local, staging, production
#   ...
```

`check` catches typos, unknown stage references, bad regexes, enum secrets
without values, and dependency cycles — before any pipeline sees it.

## 4. Provide real values

```bash
cat > .env.local << 'EOF'
DATABASE_URL=postgresql://localhost:5432/myapp
LOG_LEVEL=debug
EOF
```

## 5. Validate your local secrets

```bash
secretweaver validate --stage local
# Validation Report: local
#   ✓ DATABASE_URL        present (required)
#   ✓ LOG_LEVEL           present (required)
# Result: PASS  (0 errors, 0 warnings)
```

## 6. See it fail (on purpose)

```bash
echo 'DATABASE_URL=not-a-url' > .env.local
secretweaver validate --stage local
# ✗ DATABASE_URL        invalid format: expected valid URL, got 'not-a-url'
# Result: FAIL  (1 errors, 0 warnings)
echo $?   # 1
```

Non-zero exit codes are the contract CI relies on — see
[CI/CD integration](../how-to/ci-cd.md).

Restore the good value.

## 7. Push to another stage's env file

```bash
secretweaver push --stage staging --from .env.local
# (or --dry-run to preview)
```

For real providers (GitHub Actions, AWS Secrets Manager, …) see the [provider
matrix](../reference/providers.md) — those land in Phase 2 and 2.1.

## 8. Where to go next

- **Task-oriented guides**: [CI/CD setup](../how-to/ci-cd.md),
  [real-world examples](../how-to/examples.md),
  [troubleshooting](../how-to/troubleshooting.md)
- **Reference**: [CLI reference](../reference/cli-reference.md),
  [schema reference](../reference/schema-reference.md)
- **Understanding**: [why the schema is safe to commit](../explanation/why-schema-is-safe.md),
  [FAQ](../explanation/faq.md)
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md)
