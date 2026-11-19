# Why the Schema Is Safe to Commit

`secretweaver.yaml` is designed to live in git, next to your code. Here's the
reasoning, and the honest limits.

## What the schema contains

- Secret **names** (`DATABASE_URL`, not `DATABASE_URL=postgresql://…`)
- **Requirement** metadata per stage (`required`/`optional`/`required_when`)
- **Validation policy** (`format`, `pattern`, `min_length`, `enum_values`)
- **Structure** (groups, dependencies, per-stage defaults)
- Provider **addresses** (e.g. `.env.local` path, not credentials)

## What it never contains

- Values. There is no field in the schema for a secret value — the format
  has no slot where one could hide. Validation fails if a value-like string
  sneaks into e.g. an `example:` placeholder? No — `example:` is *yours* to
  write and may contain a safe, fake placeholder (`sk_test_1234…`).

## Threat model

| Risk | Mitigation |
|---|---|
| Accidentally committing a value into the schema | No value fields exist; `example:`/`default:` must hold placeholders, never real secrets. `list` masks a `sensitive: true` `default:` unless `--show-values`, but that is a *display* guarantee only: the schema file is committed in plain text, so treat both fields as public — review them like code |
| `.env` committed to git anyway | Default `.gitignore` blocks `.env`/`.env.*`; the CI secret-scan job (M3) flags it; `secretweaver.yaml` never triggers |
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
