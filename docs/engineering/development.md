# Development Guide

Environment setup, building, testing, and contributing workflow for
developing SecretWeaver itself. For the product in use, see
[getting started](../user/tutorials/getting-started.md).

## Requirements

| Requirement | Minimum | Check |
|---|---|---|
| OS | macOS 12+, Ubuntu 20.04+, Windows 10+ | — |
| Git | 2.30+ | `git --version` |
| Rust | 1.89+ | `rustc --version` |
| Cargo | 1.89+ | `cargo --version` |
| OpenSSL dev headers | Phase 2 only | see below |

## Platform Setup

### macOS

```bash
xcode-select --install
# Phase 2 only (not needed for Phase 1):
brew install openssl@3 pkg-config
export OPENSSL_DIR=$(brew --prefix openssl@3)
```

### Ubuntu / Debian

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git
# Phase 2 only: sudo apt install -y libssl-dev
```

### Fedora / RHEL

```bash
sudo dnf install -y gcc make pkg-config curl git
# Phase 2 only: sudo dnf install -y openssl-devel
```

### Windows

**WSL2 (recommended)**: same as Ubuntu inside your WSL2 instance.

**Native Windows**: install MSVC Build Tools ("Desktop development with
C++"), then `rustup-init.exe` from https://rustup.rs (or
`winget install Rustlang.Rustup`), then new terminal and verify
`rustc --version`. Prefer MSVC over the GNU toolchain. Phase 2:
`winget install ShiningLight.OpenSSL.Dev` and set `OPENSSL_DIR`.

## Installing the Rust Toolchain

```bash
# Linux and macOS:
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# Verify
rustc --version   # ≥ 1.89
cargo --version   # ≥ 1.89

# Optional components
rustup component add rustfmt clippy rust-analyzer
```

## Building SecretWeaver

```bash
git clone https://github.com/jtanori/SecretSurfer.git
cd SecretSurfer

cargo build                 # debug
cargo build --release       # optimized
cargo run -- --help         # run the CLI
cargo test                  # unit + integration + e2e
```

## Installing the Binary Locally

```bash
cargo install --path .
which secretweaver        # ~/.cargo/bin/secretweaver

# If not found: export PATH="$HOME/.cargo/bin:$PATH"
```

## Shell Completions

Completions are generated **at runtime** from the same `clap` definition that
parses the CLI (`secretweaver completions <shell>`), so they cannot drift from
the real commands and flags — add a subcommand or flag and the script picks it
up on the next run. Nothing is generated at build time, so there is no
`build.rs`, no committed scripts to regenerate, and no extra dependency for
`cargo install`.

Supported shells: `bash`, `zsh`, `fish`, `powershell`, `elvish`.

```bash
secretweaver completions zsh > _secretweaver    # or any of the shells below
```

The script goes to **stdout**; diagnostics stay on stderr, so redirection is
always safe. Load it into the *current* shell without installing anything:

| Shell | One-off (current session) |
|---|---|
| bash | `source <(secretweaver completions bash)` |
| zsh | `source <(secretweaver completions zsh)` |
| fish | `secretweaver completions fish \| source` |
| PowerShell | `secretweaver completions powershell \| Out-String \| Invoke-Expression` |
| elvish | `eval (secretweaver completions elvish \| slurp)` |

Permanent install:

**bash** — needs `bash-completion` loaded (`/etc/bash_completion` or
`brew install bash-completion@2`):

```bash
# Linux (system-wide, needs sudo) / user-local:
mkdir -p ~/.local/share/bash-completion/completions
secretweaver completions bash > ~/.local/share/bash-completion/completions/secretweaver
# Distro-wide: sudo secretweaver completions bash > /etc/bash_completion.d/secretweaver
```

**zsh** — the file name must start with `_` and the dir must be on `$fpath`
*before* `compinit` runs:

```bash
# Homebrew / system: put it on the default fpath
secretweaver completions zsh > "${fpath[1]}/_secretweaver"
# Or user-local (~/.local/share/zsh/site-functions must be in fpath before compinit):
mkdir -p ~/.local/share/zsh/site-functions
secretweaver completions zsh > ~/.local/share/zsh/site-functions/_secretweaver
```

Then start a new shell (or `exec zsh`). `compinit` caches; if completions do
not appear, `rm -f ~/.zcompdump*` and reopen the shell.

**fish**:

```bash
secretweaver completions fish > ~/.config/fish/completions/secretweaver.fish
```

**PowerShell** — append to your profile so it loads in every session:

```powershell
secretweaver completions powershell | Out-File -Append -Encoding utf8 $PROFILE
. $PROFILE
```

**elvish**:

```bash
mkdir -p ~/.config/elvish/lib
secretweaver completions elvish > ~/.config/elvish/lib/secretweaver.elv
# in ~/.config/elvish/rc.elv:  use secretweaver
```

Verify: type `secretweaver ` and press Tab — subcommands should be offered,
`secretweaver validate --` should offer `--stage`/`--strict`.

Notes:

- Regenerating after an upgrade is the same command; nothing needs editing.
- The binary name in the script is taken from the running executable
  (`secretweaver`). If you rename the binary, the completion script follows.
- The same scripts are what `cargo-dist`'s shell/PowerShell installers expect,
  see [distribution.md](distribution.md).

## Local Development Workflow

Use the [code review and promotion procedure](review-and-promotion.md) for
branch synchronization, readiness, review, merge and post-merge verification.
The procedure records applicable local checks and CI evidence; it does not
replace the release procedure below. Use Conventional Commit-style PR titles.

Property tests (`tests/property`) run as part of `cargo test`; to run only
those, or many more cases than the default:

```bash
cargo test --test property
PROPTEST_CASES=8192 cargo test --test property
```

Schema fuzzing (`fuzz/`) is opt-in — it needs a nightly toolchain and
`cargo-fuzz`, and it is a separate cargo workspace:

```bash
rustup toolchain install nightly && cargo install cargo-fuzz   # once
scripts/fuzz_seed.sh                                           # refresh the committed corpus
scripts/fuzz.sh parse_schema 300                               # fuzz one target for 5 min
```

See [testing.md](testing.md) for what the properties and fuzz targets assert,
and what to do with a crash or a `proptest-regressions` file (commit it).


## Release Procedure

> **Pre-production hard gate (ADR-0011)**: before the first production
> release, server-side branch protection on `main` MUST be enabled — make
> the repo public (free tier) or upgrade the account plan — using
> `scripts/branch-protection.json`. Until then, the soft guardrails in
> CONTRIBUTING.md apply.

**Standard**: annotated tag on `main`, always on CI-green, after merge.

### v0.1.0 (manual, first release)

1. PR merged, CI green on `main`. Verify the release profile locally or on CI:
   `cargo build --release --locked` and `cargo test --release --locked`.
2. `CHANGELOG.md`: move `[Unreleased]` notes into `## [0.1.0] - YYYY-MM-DD`,
   set `[Unreleased]` to empty sections, commit (`chore(release): 0.1.0 [direct-push-ok]`) — the `[direct-push-ok]` marker lets the `main guard` tripwire accept the documented direct release push (ADR-0011) without weakening the check.
3. `git tag -a v0.1.0 -m "SecretWeaver v0.1.0" && git push origin v0.1.0`
4. `gh release create v0.1.0 --notes-file RELEASE_NOTES.md` (or `--notes
   "..."` distilled from the changelog).
5. `Cargo.lock` is committed (since 019f23a); release tags build with `--locked`.
6. Verify: clone fresh, build, smoke-test against `examples/`.

### Once release-plz lands (#23)

`release-plz` opens a release PR on each merge that bumps `Cargo.toml`'s
version and rolls the changelog; merging it tags and publishes the GitHub
Release automatically. `cargo-dist` attaches installers on the tag (see
[distribution.md](distribution.md)). Manual checklist above remains the
documented fallback. Until then every release, v0.2.0 included, follows the
manual checklist with its own version number: release-plz and cargo-dist are
milestone 4 work since the Phase 2 re-scope
([plan](../../plans/phase-2-environment-featured.md)).

Rules: never tag from a branch; never retag; breaking changes only in
minor/major bumps pre-1.0 with changelog notes; schema format (`version:
"1"`) is versioned independently of the crate SemVer.

## IDE Setup (Optional)

- **VS Code**: rust-analyzer (+ `rust-analyzer.check.command: "clippy"`),
  Even Better TOML. Settings example:

  ```json
  { "rust-analyzer.check.command": "clippy",
    "rust-analyzer.cargo.features": "all" }
  ```
- **JetBrains (IntelliJ/RustRover)**: Rust plugin; enable Clippy as external
  linter; run configurations from `Cargo.toml`.

## CI/CD (this repo)

GitHub Actions — `.github/workflows/ci.yml`, triggered on pushes to `main` and
`arena/**`, on every pull request, and weekly on a schedule (surfaces
advisories published since the last push and keeps the shared caches warm).

Required status checks: `build-and-test` (debug build + `cargo test` + CLI
smoke test) and `audit`. Blocking gates: `fmt`, `clippy -D warnings`, MSRV
`cargo check --locked` on 1.89.0 and stable, and `cargo doc -D warnings`. A
`release` job runs **only on pushes to `main`** — `cargo build --release
--locked`, `cargo test --release --locked`, and a smoke test of the release
binary — this is the shipped code path, not a PR gate. Dependabot watches
Cargo + Actions weekly.

`.github/workflows/fuzz.yml` is separate and split in two: the deterministic
half (targets build, committed seeds replay with no mutation) is **blocking**,
and the timed exploratory run is **advisory**: weekly schema fuzzing, plus a
60 s smoke run when `fuzz/**` or `src/schema/**` change. See
[testing.md](testing.md#fuzzing).

### Cargo caching

Every job that invokes cargo restores a cache through
`Swatinem/rust-cache@v2`, which caches `$CARGO_HOME` (registry index,
downloaded crate archives, git checkouts, installed binaries) and the
workspace `target/` directory — pruning everything that is not a dependency,
and all incremental artifacts, before saving.

An automatic key is: prefix + shared-key + OS/arch + hash(rustc/cargo
versions + `CARGO*` / `CC*` / `CFLAGS` / `CXX` / `CMAKE` / `RUST*` env vars) +
hash of every `Cargo.toml` / `Cargo.lock` / `rust-toolchain` /
`.cargo/config.toml` found in the workspace.

| Shared key | Written by | Read by | Why |
|---|---|---|---|
| `debug` | `build-and-test` | `doc`, `fmt`, `fmt-fix`, `lockfile` | `cargo doc` reuses `cargo build` dependency artifacts; the three readers compile nothing and opt out of the target cache |
| `clippy` | `clippy` | — | clippy-driver artifacts are not interchangeable with rustc ones |
| `check-<toolchain>` | `msrv`, per matrix leg | — | `cargo check` artifacts, pinned per toolchain |
| `release` | `release` | — | separate profile, never mixed with debug |
| `audit` | `audit` | — | the compiled `cargo-audit` binary + registry; no `target/` |

Two rules keep that table honest:

1. **Exactly one writer per key.** A cache key can only be written once, so
   every reader sets `save-if: "false"`. Without it the fastest job in the
   workflow wins the race and persists the least useful snapshot — an empty
   `target/` for the whole workflow.
2. **Isolation by construction.** GitHub scopes a cache to the branch that
   wrote it: a run restores caches from its own branch, its base branch, or
   the default branch, and nothing else. A pull request can therefore neither
   read nor poison another pull request's cache, and no PR-written cache is
   ever visible to `main` (which is what the `release` job builds from). The
   lockfile and toolchain hashes keep a stale dependency set from being
   restored for a different one.

Budget: `build-and-test` under 4 minutes warm. Every job reports its own
timings and whether `rust-cache` scored an exact hit to the run's job summary,
so a regression is visible without downloading logs.

### Formatting gate

`fmt` runs `cargo fmt --all -- --check` against the committed
[`rustfmt.toml`](../../rustfmt.toml) (edition 2021, rustfmt default style).
Policy and editor setup: [CONTRIBUTING.md](../../CONTRIBUTING.md#code-style-and-formatting)
(ADR-0015).

### Dependency audit

`audit` restores a pinned `cargo-audit` binary (`CARGO_AUDIT_VERSION`, declared
on the job rather than the workflow: rust-cache hashes every `CARGO_*` variable
into its key, so a workflow-level pin would invalidate the build, clippy, MSRV
and release caches every time the audit tool is bumped), verifies every
exception record in
[`security/audit-exceptions.toml`](../../security/audit-exceptions.toml) is
well formed, dated in the past, unexpired and mirrored into
`.cargo/audit.toml`, then runs
`cargo audit`. Vulnerabilities fail; informational advisories warn. Policy:
[SECURITY.md](../../SECURITY.md#dependency-advisories-cargo-audit) (ADR-0016).

