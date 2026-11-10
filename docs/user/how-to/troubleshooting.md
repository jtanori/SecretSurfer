# Troubleshooting

## Build & install

### `cargo build` fails with OpenSSL errors

Can only happen if something links `openssl-sys` — the Phase 1 build does
not. See [development setup](../../engineering/development.md#platform-specific-notes)
for the Phase 2 builds that need OpenSSL dev headers.

### `secretweaver: command not found` after `cargo install`

`~/.cargo/bin` isn't on your PATH:

```bash
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.zshrc   # or ~/.bashrc
source ~/.zshrc
which secretweaver
```

### `error: linker 'cc' not found` (Linux)

Install a C toolchain: `sudo apt install build-essential pkg-config`
(Ubuntu/Debian) or `sudo dnf install gcc make pkg-config` (Fedora/RHEL).
Native Windows: install MSVC Build Tools (see development guide).

### Build is slow every invocation

Use `cargo build` once, then `cargo run -- <args>`; avoid `cargo install --path .`
inner loops. `sccache` helps for repeated cold builds.

## Schema errors (`secretweaver check`)

### "Secret 'X' references unknown stage 'Y'"

Your `required`/`optional`/`required_when`/`default` mentions a stage that
doesn't exist. `check` prints the available stages — fix the name or add the
stage.

### "Circular stage inheritance detected"

Stage A `inherits_from` B and B `inherits_from` A (or a longer cycle). Break
the chain.

### "Secret 'X' has format 'enum' but no enum_values defined"

Add `enum_values: [a, b, c]` to the secret.

### "invalid regex pattern"

The `pattern` field must be a valid regex (Rust `regex` crate syntax — note
it does **not** support look-around/backreferences). Simple character classes
and anchors are safest.

### "min_length greater than max_length"

Swap or delete one bound.

### "Group 'X' references unknown secret 'Y'"

Rename the member or define the secret.

## Validation (`secretweaver validate`)

### Exit 1 with `Result: FAIL` and `MISSING (required)`

The stage provider doesn't have the key. Create it (or `secretweaver push`).
Remember relative `env_file` paths resolve against the **schema file's
directory**, not where you ran the command.

### Warnings don't fail the build, but I want them to

`validate --strict` exits 1 on warnings too.

### A required secret shows as `skipped`

Its `depends_on` dependency is absent — it's a warning by design. Present the
dependency or remove the `depends_on`.

### URL format rejects my database URL

Example: `postgresql://user:pass@localhost:5432/db` — parses fine. Something
like `postgres://` also works. What fails: bare strings, `{{ }}` templating,
`host:port/db` without a scheme. Add `pattern: "^postgres(ql)?://"` if you
want scheme enforcement beyond parseability.

## Push / pull

### Push says "No secrets found in <file>"

The source `.env` is empty or unreadable. `--from` paths are relative to
**your current working directory** (unlike schema provider paths, which are
schema-relative).

### Pull rewrote my `.env.local` and normalized quotes

Expected — the writer re-quotes values that need it. Existing values round
trip unchanged modulo quoting normalization. Keep a backup if you hand-edit.

## CI

### Local passes, CI fails on the same schema

Check the environment CI runs in: `CI=true` is set on GitHub Actions (enables
`--ci`), working directory differs (remember: provider paths are
schema-relative; `--from` is CWD-relative), and `.env` files aren't committed
(so they don't exist in CI — validate against the *provider*, not a missing
local file, or commit nothing and use `--ci` with a stage provider).

### `::error` annotations don't show as PR annotations

They must be printed to **stdout** with the exact format
`::error title=…::message` (github-actions format does this). Check you
didn't override `--format` to `json` in the same step.

## Exit codes

`0` pass, `1` fail — including partial/unknown-stage errors (message on
stderr). There is no exit code 2+.
