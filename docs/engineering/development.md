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
| C toolchain (C compiler + `make`) | required | `cc --version`, `make --version` — libsodium is compiled from the source bundled with `libsodium-sys` |

## Platform Setup

For synthetic cross-platform test steps, early Windows baseline, virtualization
limits and evidence recording, see [Platform Testing](platform-testing.md).
Container and VM tests supplement rather than automatically replace native
platform and final release gates.

### macOS

```bash
xcode-select --install   # provides clang and make
```

### Ubuntu / Debian

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git
```

### Fedora / RHEL

```bash
sudo dnf install -y gcc make pkg-config curl git
```

### Windows

**WSL2 (recommended)**: same as Ubuntu inside your WSL2 instance.

**Native Windows**: install MSVC Build Tools ("Desktop development with
C++" — also the C toolchain that builds libsodium), then `rustup-init.exe`
from https://rustup.rs (or `winget install Rustlang.Rustup`), then new
terminal and verify `rustc --version`. Prefer MSVC over the GNU toolchain.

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

### The CI checks, locally

`scripts/ci-local.sh` runs what `.github/workflows/ci.yml` runs for a pull
request, with the same commands: `fmt`, `clippy`, `build`, `test`, the CLI
smoke test, `doc`, the MSRV check and `audit`. `--release` adds the
release-profile job that CI runs on `main`. It ends with a Markdown summary
(commit, host, toolchain, result and duration of each step) that can be pasted
into a pull request as the local evidence the procedure asks for.

```bash
scripts/ci-local.sh                    # everything a pull request gets in CI
scripts/ci-local.sh --only fmt,clippy  # a subset
scripts/ci-local.sh --strict           # a skipped or partial step fails the run
```

`scripts/ci-local.sh --help` prints, after the usage text, the commands that
bring the checkout up to date before the checks run. They depend on the branch
the checkout is on:

- On `main`: `git pull --ff-only origin main`, then the checks with
  `--strict --release`, because CI also runs the release-profile job there.
- On a feature branch: `git fetch origin`, a fast-forward to what was pushed
  to the branch, `git merge --no-edit origin/main`, then the checks with
  `--strict`.

Both lists also update the tools: `rustup update stable`, the MSRV toolchain
and the pinned cargo-audit. Every line of the list is a plain command, so the
list can be pasted into a shell. The help only reads the repository. It does
not fetch, so the numbers it shows (commits behind `origin/main`, commits not
pushed) are the state at the last fetch.

A step whose tool is missing is reported as `SKIP` and says how to install it:
the MSRV step needs `rustup toolchain install 1.89.0 --profile minimal`, and
`audit` needs `cargo install cargo-audit --locked --version 0.22.2`. `PARTIAL`
means that a part of a step could not run. Cargo runs with `--locked`, so a
stale `Cargo.lock` fails here, where CI's `lockfile` job would repair it on an
`arena/*` branch.

It does not replace CI. It runs on your operating system with the toolchain
`cargo` resolves to, not on a clean `ubuntu-latest` runner with the current
stable, and it does not cover the Fuzz and Main guard workflows. There is one
exception, limited in time: while GitHub Actions cannot start jobs, the
`--strict` summary is accepted as merge evidence. The
[procedure](review-and-promotion.md#temporary-exception-github-actions-cannot-start-jobs)
states the conditions.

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

## Building Without crates.io (Agent Sandboxes)

The sandbox in which a coding agent works on this repository reaches
github.com, pypi.org and registry.npmjs.org and nothing else. `rustup` and
`cargo` cannot download anything there, so without help the agent can only
read the code and wait for CI. Two scripts give it a build and test loop.

**On a machine with internet access**, once, and again whenever `Cargo.lock`
changes:

```bash
python3 scripts/crates-snapshot.py --dry-run   # download and verify only
python3 scripts/crates-snapshot.py             # ... and push the snapshot branch
```

It downloads the `.crate` archive of every package in `Cargo.lock` from
crates.io, checks each one against the SHA-256 in the lockfile and pushes them
as one parentless commit to the branch `crates-snapshot/<first 12 hex digits
of the SHA-256 of Cargo.lock>`. It needs Python, git and curl, not Rust. The
working tree and the current branch are left alone. The branch is never
merged and starts no workflow. The archives are git objects, so the repository
and every clone that fetches the branch grow by the size the script prints;
delete a branch that is no longer needed with
`git push origin --delete crates-snapshot/<hash>`.

**In the sandbox:**

```bash
python3 scripts/agent-sandbox.py setup    # Rust 1.97.0, from PyPI
python3 scripts/agent-sandbox.py crates   # fetch the snapshot, verify, unpack
python3 scripts/agent-sandbox.py ci       # scripts/ci-local.sh --offline, isolated
python3 scripts/agent-sandbox.py run -- cargo test --locked some_test
python3 scripts/agent-sandbox.py status   # what is installed; tests the isolation
```

What this is and is not:

- **The toolchain is an unofficial repack.** `setup` installs
  `arena-rust-toolchain` 1.97.0 from PyPI: the official Rust 1.97.0 components
  as repacked by an individual publisher. The wheels are pinned by SHA-256 and
  `rustc -vV` must report the commit of the official `1.97.0` tag, but the
  binaries cannot be compared with the official checksums from inside the
  sandbox. They are therefore treated as untrusted.
- **Everything it runs is isolated**, with Linux namespaces:
  - no network. This is the part that matters most: in the sandbox this was
    written for, a proxy adds the GitHub credentials to every request, so any
    process that can reach github.com can read and push to the repository,
    with or without a token;
  - the whole filesystem read-only, except a copy of the working tree, the
    build directory and empty scratch mounts over the home directory, the
    checkout, `/tmp`, `/run`, `/dev/shm` and `/dev/pts`. Nothing can be left
    behind for a later process that runs without the isolation;
  - an empty environment, no view of other processes, no terminal.

  Nothing is copied back: only the printed output leaves, and it is data, not
  instructions. This is isolation by the kernel, not a virtual machine. Never
  run a binary from the sandbox's build directory outside it.
- **The crates need no trust.** `crates` checks every archive against the
  working tree's `Cargo.lock` before it unpacks anything, and the unpacked
  files are read-only inside the isolation. cargo compares a crate's files
  with the recorded hashes too, but only when it compiles that crate, not when
  it reuses one that is already built.
- **It covers part of CI.** The steps it can run are `fmt`, `clippy`, `build`,
  `test` and the smoke test. When this was written, only `fmt` had run on
  SecretWeaver itself; the other four had passed on a small test project, and
  SecretWeaver's dependencies include a C library that is built from source
  (libsodium — the reason a C toolchain is a build requirement). Treat them
  as unproven until a pull request records a full run.
  There is one toolchain, 1.97.0: CI uses the current stable, which is
  newer and whose clippy and rustfmt may see what this one does not, and the
  MSRV 1.89.0. There is no rustdoc (no `doc` step, no doctests) and no
  cargo-audit. A change to `Cargo.lock` needs a new snapshot first.
- **Its result is development evidence, not CI.** Report it as what it is; the
  summary of `ci` names the toolchain and the environment. It is never used to
  build a release.

The toolchain and the unpacked crates live in `/var/tmp/secretweaver-sandbox`
(`SW_SANDBOX_DIR`) and are gone when the sandbox is recycled; `setup` and
`crates` are repeatable.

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

