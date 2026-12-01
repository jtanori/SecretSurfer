# Why the Schema Is Safe to Commit

`secretweaver.yaml` is designed to live in git, next to your code. Here's the
reasoning, and the honest limits.

## What the schema contains

- Secret **names** (`DATABASE_URL`, not `DATABASE_URL=postgresql://…`)
- **Requirement** metadata per stage (`required`/`optional`/`required_when`)
- **Validation policy** (`format`, `pattern`, `min_length`, `enum_values`)
- **Structure** (groups, dependencies, per-stage defaults)
- Provider **addresses** (e.g. `.env.local` path, not credentials)

## What must not go in the schema

The format does not prevent you from putting secrets in user-supplied text.
`default:`, `example:`, descriptions, patterns, provider settings and other
fields can contain arbitrary strings. They are stored in plain text. Never put
real credentials or secret values there; use synthetic placeholders and review
all schema content before sharing. Validation cannot prove that arbitrary text
is not a secret.

## Threat model

| Risk | Mitigation |
|---|---|
| Accidentally committing a value into the schema | User-entered text can contain values. Treat all schema fields as public and review them before committing; masking a value in command output does not protect the file. |
| `.env` committed to git anyway | Check your project's ignore rules **and tracking status** before adding values. Ignore rules do not untrack files, and no scanner is guaranteed to detect every secret. |
| Schema leaks sensitive *names* (e.g. `ACME_ROOT_CA_KEY`) | Usually acceptable; names alone can't be used to authenticate. If even names are sensitive for you, keep the schema in an ignored file (`.secretweaver.local.yaml`) — you lose shared review of the contract |
| Secret *structure* aids an attacker | Marginally (they learn what integrations you use) — standard accepted trade-off, same as committing `package.json`/`Dockerfile` |

## Recommended hygiene

- Commit the schema; keep `.env*` out of git (the repo default `.gitignore` does).
- Use `example:` with obviously fake values (`sk_test_…`, `xxxx`).
- Prefer `default:` entries for local-only non-secret values; treat anything
  with `sensitive: true` as never-in-git. Only `list` renders `default:` (and
  masks it for `sensitive: true` unless `--show-values`); `example:` is never
  rendered by any command. Either way the value sits in the committed file,
  so the schema must still hold placeholders only.
- If you must inline a reference to an external secret store, use the
  provider configuration (`path`, not credentials).

See also: [FAQ](faq.md) · [schema reference](../reference/schema-reference.md) ·
[security model](../../engineering/security.md)
