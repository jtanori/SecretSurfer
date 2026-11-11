# FAQ & Design Rationale

### Isn't committing `secretweaver.yaml` exposing my secrets?

No — see [why the schema is safe to commit](why-schema-is-safe.md). The
schema holds names and policy, never values. The file also passes a simple
test: there is no field anywhere in the format that accepts a secret value.

### Push-on-demand vs. sync-on-commit?

Locked: **push-on-demand**. You run `secretweaver push` when you want values
to move. SecretWeaver never writes to a provider implicitly — not on
`validate`, not on `check`, not in CI. (Strategy decision, kept from the
original design docs as Point 1.)

### CLI or multi-language library?

**CLI first.** The Rust crate is also a library (`secretweaver` crate), so a
future `secretweaver-py`/`secretweaver-js` or embedded use is straightforward
later — phase-marked work, not a rewrite. (Point 3 of the original strategy.)

### Why not just use `[env_file] + dotenv` tooling?

You can — SecretWeaver is not a dotenv loader, it's a *contract*: it states
which secrets exist, validates them everywhere they're used (locally, in CI,
in release pipelines), enforces relationships (`STRIPE_WEBHOOK_SECRET` only
with `STRIPE_SECRET_KEY`), and keeps one source of truth per project.

### What's the exit-code contract?

`0` = pass/success, `1` = fail/error. Scripts and pipelines can rely on
nothing else.

### The schema won't validate my actual secrets' entropy, right?

Correct — presence and *format* yes; entropy no (it can't see values until a
provider hands them over). The heuristic security scanner (`docs/engineering/
security.md`) flags weak/example/placeholder patterns when it does see them,
and Phase 3 wires enforcement.

### Multiple providers per stage?

Yes, in Phase 2: providers are tried in schema order (read) and all of them
are written, in order; a configurable write policy follows in Phase 2.1.
Phase 1 uses the first provider only.

### Can I use a provider SecretWeaver doesn't support?

Phase 2 adds the **Shell provider** — an escape hatch that runs your
`push_command`/`pull_command`/`check_command`, so anything scriptable
(Vault CLI, 1Password CLI, Doppler, company-internal stores) works today.
See [the provider matrix](../reference/providers.md) and
[examples](../how-to/examples.md).

### Why `.env` and not a TOML/INI file?

`.env` is the universal format your app already drinks. SecretWeaver writes
its own quoting layer on top so values with spaces/hashes survive round-trips.
Multi-line values are supported: raw double-quoted blocks on disk and `\n` escapes round-trip losslessly (writes always emit the escaped form).

### Where does it store state?

SecretWeaver is stateless in Phase 1. Phase 3 introduces an optional
`.secretweaver/` sidecar (rotation state, audit log) — gitignored by
convention, never containing values.

### Why MIT?

Simple, permissive, standard for Rust tooling. Contributions licensed MIT.
