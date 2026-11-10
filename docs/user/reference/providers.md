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
| `github_actions`  | 🧩 typed + factory stub    | write-only API (seal-box encryption); Phase 2 |
| `aws_secrets_manager` | 🧩 typed + factory stub | Phase 2 |
| `hashicorp_vault` | 🧩 typed + factory stub    | token/approle/kubernetes auth; Phase 2 |
| `vercel`          | 🧩 typed + factory stub    | production/preview/development targets; Phase 2 |
| `shell`           | 🧩 typed + factory stub    | generic escape hatch via push/pull commands; Phase 2 |

Non-`env_file` providers parse successfully in `secretweaver.yaml` (so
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

Every provider must pass the shared conformance suite in
`src/providers/conformance.rs` (health check, set/get/update, exists,
list_keys, delete) — the `.env` provider runs it as a unit test.

## Design contract (all providers)

- `get`/`get_all` may return values only when the backend supports it.
  GitHub Actions secrets are write-only; the GitHub provider will expose
  `exists()`/`list_keys()` and mask values with `***` on `get_all`
  (see the GitHub Actions provider spec in the roadmap / FRD FR-PRV-4).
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
