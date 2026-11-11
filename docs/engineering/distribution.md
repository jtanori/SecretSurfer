# Distribution & Packaging

How SecretWeaver reaches users and how releases are produced. The v0.1.0
release is manual; automation follows (M4 issues).

## Installation Methods

| Method | Status | Notes |
|---|---|---|
| `cargo install --path .` (from clone) | ✅ now | the auditable path; requires Rust 1.89+ |
| GitHub Release binaries (manual build matrix) | 🔜 v0.1.0 | maintainer builds on Linux/macOS/Windows, attaches artifacts |
| cargo-dist shell/PowerShell installers | 🔜 M4 | `curl ... | sh` one-liners, checksums |
| Homebrew tap (`jtanori/homebrew-secretweaver`) | 🔜 M4 | formula + CI bump on release |
| npm wrapper (`@secretweaver/cli`) | 🔜 M4 | thin shim that downloads the right binary |
| Docker (distroless, GHCR) | 🔜 M4 | `ghcr.io/jtanori/secretweaver` |
| Composite GitHub Action | 🔜 M4 | `uses: jtanori/secretweaver-action@v1` |

## Shell Completions

Shipped in-binary: `secretweaver completions <shell>` prints the script at
runtime, so release artifacts need no separate completion files and no
post-install step. Users run the command once after installing (or installers
can call it — see [development.md § Shell Completions](development.md#shell-completions)).
cargo-dist's `shell`/`powershell` installers do not generate completions
themselves; the install snippets in the docs cover bash/zsh/fish/PowerShell/elvish.

## Build Matrix (targets)

`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`,
`x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`.
Static musl builds avoid glibc coupling; macOS builds on macOS runners;
Windows on MSVC (per [development.md](development.md)).

## cargo-dist

`dist-workspace.toml` (already in repo) declares:

```toml
[dist]
cargo-dist-version = "0.22.0"
ci = "github"
installers = ["shell", "powershell", "homebrew", "npm"]
targets = [ ...same matrix... ]
```

Milestones: `cargo dist init` PR (review plan), `cargo dist plan` dry run,
tag release → artifacts + `secretweaver-installer.sh` + `.ps1` + checksums +
Homebrew formula. Note: not exercised by CI until the first automated
release — verify everything on a `cargo dist plan` dry run first (#20).

## npm Wrapper (M4)

`@secretweaver/cli` package.json `bin: secretweaver`, postinstall resolves
platform → downloads `secretweaver` binary from the GitHub Release → chmod.
No Rust toolchain needed for npm users. Pin by version, verify checksum.

## Docker (M4)

`FROM gcr.io/distroless/cc` — binary + ca-certificates only. Tags: `latest`,
`0.1.0`, `0.1`. Multi-stage build; GHCR publish on tag.

## Composite GitHub Action (M4)

```yaml
- uses: jtanori/secretweaver-action@v1
  with: { stage: production, strict: true }
```

Implements: install binary (release download w/ cache) → `secretweaver
validate --stage … --ci --format github-actions`.

## Release Checklist (v0.1.0, manual)

1. PR merged into `main`; CI green **on `main`**; `cargo build --release --locked` and `cargo test --release --locked` pass. `CHANGELOG.md` `[0.1.0]` dated; commit (`chore(release): 0.1.0 [direct-push-ok]`) — the `[direct-push-ok]` marker lets the `main guard` tripwire accept the documented direct release push (ADR-0011) without weakening the check.
2. Tag **on `main`, never on a branch**: `git tag -a v0.1.0 -m "SecretWeaver v0.1.0" && git push origin v0.1.0` — annotated tag, SemVer 2.0.0 (`vX.Y.Z`), always created after the merge, never retagged.
3. Build artifacts or wait for cargo-dist run (M4, #20).
4. `gh release create v0.1.0 --notes-file notes.md`; attach checksums.
5. Verify install one-liner on a clean machine/VM.
6. Update docs (README badge/version) — same PR as the changelog bump.

## Versioning & Compatibility

- SemVer crate; schema format (`version: "1"`) versioned independently.
- Pre-1.0: breaking CLI changes → minor bump + changelog note; schema format
  changes → new `version:` (never silently).
- MSRV 1.89 (`rust-version` in Cargo.toml); raising MSRV = minor bump + note.
