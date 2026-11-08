# SecretWeaver — Local Setup Guide

> **Audience**: Developers setting up SecretWeaver on their local machine for the first time.
> **Prerequisites assumed**: Basic terminal familiarity, a project that uses environment variables.

---

## Table of Contents

1. [Prerequisites](#1-prerequisites)
2. [Installing the Rust Toolchain](#2-installing-the-rust-toolchain)
3. [Getting the Source Code](#3-getting-the-source-code)
4. [Building SecretWeaver](#4-building-secretweaver)
5. [Installing the Binary Locally](#5-installing-the-binary-locally)
6. [Your First Project: Step-by-Step Walkthrough](#6-your-first-project-step-by-step-walkthrough)
7. [Local Development Workflow](#7-local-development-workflow)
8. [IDE Setup (Optional)](#8-ide-setup-optional)
9. [Directory Structure Reference](#9-directory-structure-reference)
10. [Troubleshooting](#10-troubleshooting)

---

## 1. Prerequisites

| Requirement | Minimum Version | How to Check |
|---|---|---|
| **OS** | macOS 12+, Ubuntu 20.04+, Windows 10+ (WSL2 recommended) | — |
| **Git** | 2.30+ | `git --version` |
| **Rust** | 1.75+ | `rustc --version` |
| **Cargo** | 1.75+ | `cargo --version` |
| **OpenSSL dev headers** | Phase 2 only | Not needed for Phase 1 (no `openssl-sys` in the dependency tree). Only required once Phase 2 cloud providers land. See [Platform-Specific Notes](#platform-specific-notes) |

### Platform-Specific Notes

#### macOS

```bash
# Install Xcode Command Line Tools (if not already installed)
xcode-select --install

# Phase 2 only (not needed for Phase 1): OpenSSL dev headers for future
# cloud-provider dependencies.
brew install openssl@3 pkg-config

# Phase 2 onward: tell Cargo where to find OpenSSL
export OPENSSL_DIR=$(brew --prefix openssl@3)
# Add this to your ~/.zshrc or ~/.bash_profile to make it permanent:
echo 'export OPENSSL_DIR=$(brew --prefix openssl@3)' >> ~/.zshrc
```

#### Ubuntu / Debian

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git
# Phase 2 only (not needed for Phase 1): OpenSSL dev headers
sudo apt install -y libssl-dev
```

#### Fedora / RHEL

```bash
sudo dnf install -y gcc make pkg-config curl git
# Phase 2 only (not needed for Phase 1): OpenSSL dev headers
sudo dnf install -y openssl-devel
```

#### Windows (WSL2)

```bash
# Inside your WSL2 Ubuntu instance:
sudo apt update
sudo apt install -y build-essential pkg-config curl git
# Phase 2 only (not needed for Phase 1): OpenSSL dev headers
sudo apt install -y libssl-dev
```

#### Windows (native)

WSL2 is recommended, but a fully native Windows install works too:

1. Install the **Visual Studio 2022 Build Tools** with the *"Desktop
   development with C++"* workload from
   <https://visualstudio.microsoft.com/downloads/> — this provides the MSVC
   compiler and linker that Rust needs on Windows.
2. Install Git for Windows: <https://git-scm.com/download/win>
   (or `winget install --id Git.Git`).
3. Download and run **`rustup-init.exe`** from <https://rustup.rs> and choose
   the default installation (it detects MSVC automatically):
   <https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe>
   (or `winget install --id Rustlang.Rustup`).
4. Open a new terminal and verify:

   ```powershell
   rustc --version
   cargo --version
   ```

5. Phase 2 only (not needed for Phase 1): OpenSSL is easiest via
   `winget install ShiningLight.OpenSSL.Dev` or vcpkg, then set `OPENSSL_DIR`.

> **Note**: Native Windows builds are supported but WSL2 is strongly recommended for the smoothest experience, especially during Phase 2 when we add cloud provider integrations. With native Windows, prefer the MSVC toolchain over GNU — some crates (e.g. future AWS/Vault SDKs) link against it.

---

## 2. Installing the Rust Toolchain

If you already have Rust 1.75+, skip to [Section 3](#3-getting-the-source-code).

### Install via `rustup` (recommended)

```bash
# Linux and macOS:
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

When prompted, choose the **default** installation option (press `1` then `Enter`).

> **Windows (native):** the curl one-liner above is for Linux/macOS. On native Windows, download and run `rustup-init.exe` instead (see [Windows (native)](#windows-native)); the rest of this section is identical.

After installation completes, reload your shell:

```bash
source "$HOME/.cargo/env"
```

### Verify the installation

```bash
rustc --version
# Expected: rustc 1.75.0 (or newer)

cargo --version
# Expected: cargo 1.75.0 (or newer)
```

### Install useful Rust components (optional but recommended)

```bash
# Code formatting
rustup component add rustfmt

# Linting
rustup component add clippy

# Rust analyzer support (for IDE integration)
rustup component add rust-analyzer
```

---

## 3. Getting the Source Code

```bash
# Clone the repository
git clone https://github.com/jtanori/SecretSurfer.git
cd SecretSurfer
```

> The repository already contains the complete Phase 1 implementation — no
> scaffolding is needed. (Kept for reference: if the repo did not exist
> yet, `cargo new secretweaver && git init` plus copying `Cargo.toml` and
> `src/` into it would recreate the project.)

### Verify the project structure

```bash
ls -la
# Expected output (among others):
# .git/
# .gitignore
# .github/workflows/
# Cargo.toml
# README.md
# src/
#   main.rs
#   lib.rs
#   schema/
#   providers/
#   engine/
#   stage/
#   security/
# tests/
# docs/
# examples/
```

---

## 4. Building SecretWeaver

### Debug build (fast, for development)

```bash
cargo build
```

**Expected output** (first build takes 1–3 minutes):

```
   Compiling proc-macro2 v1.0.78
   Compiling unicode-ident v1.0.12
   ...
   Compiling secretweaver v0.1.0 (/path/to/secretweaver)
    Finished dev [unoptimized + debuginfo] target(s) in 87.42s
```

### Run a quick smoke test

```bash
cargo run -- --help
```

**Expected output**:

```
Schema-driven development secrets management

Usage: secretweaver [OPTIONS] <COMMAND>

Commands:
  init      Initialize a new secretweaver.yaml schema file
  validate  Validate secrets against the schema for a given stage
  check     Check the schema file itself for correctness
  push      Push secrets from a source to the configured providers
  pull      Pull secrets from configured providers
  diff      Show differences between current state and schema
  generate  Generate a secret value
  list      List secrets for a stage
  info      Show schema information
  help      Print this message or the help of the given subcommand(s)

Options:
  -c, --config <CONFIG>  Path to schema file [default: secretweaver.yaml]
  -f, --format <FORMAT>  Output format [default: human] [possible values: human, json, yaml, github-actions]
      --ci               Non-interactive mode (for CI/CD)
  -v, --verbose          Verbose output
  -h, --help             Print help
  -V, --version          Print version
```

### Release build (optimized, smaller binary)

```bash
cargo build --release
```

The optimized binary will be at `target/release/secretweaver`.

---

## 5. Installing the Binary Locally

To use `secretweaver` as a global command (like `git` or `cargo`):

```bash
cargo install --path .
```

**Verify**:

```bash
which secretweaver
# Expected: /home/youruser/.cargo/bin/secretweaver

secretweaver --version
# Expected: secretweaver 0.1.0
```

> **Tip**: During active development, you may prefer `cargo run -- <args>` over reinstalling. Use `cargo install --path .` when you want a stable snapshot.

---

## 6. Your First Project: Step-by-Step Walkthrough

Now let's set up SecretWeaver in a real (sample) project. We'll simulate a Node.js web app that needs database credentials, an API key, and a feature flag.

### Step 6.1 — Create a sample project

```bash
mkdir ~/my-web-app && cd ~/my-web-app
git init
npm init -y   # or just create an empty directory, the language doesn't matter
```

### Step 6.2 — Initialize SecretWeaver

```bash
secretweaver init
```

**Expected output**:

```
✓ Created secretweaver.yaml with default template
✓ Created .gitignore entries for .env* files

Next steps:
  1. Edit secretweaver.yaml to define your secrets
  2. Create your .env.local file with actual values
  3. Run: secretweaver validate --stage local
```

### Step 6.3 — Examine the generated schema

Open `secretweaver.yaml`. It will look like this:

```yaml
version: "1"

project:
  name: "my-web-app"
  description: "Secrets for my web application"

stages:
  local:
    description: "Local development"
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    description: "Staging environment"
    providers:
      - type: env_file
        path: ".env.staging"

  production:
    description: "Production environment"
    providers:
      - type: env_file
        path: ".env.production"

secrets:
  # TODO: Define your secrets here
  # Example:
  # DATABASE_URL:
  #   description: "PostgreSQL connection string"
  #   required: [local, staging, production]
  #   format: url
  #   pattern: "^postgres(ql)?://"
```

### Step 6.4 — Define your secrets

Replace the contents of `secretweaver.yaml` with a real configuration:

```yaml
version: "1"

project:
  name: "my-web-app"
  description: "Secrets for my web application"

stages:
  local:
    description: "Local development"
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    description: "Staging environment"
    providers:
      - type: env_file
        path: ".env.staging"

  production:
    description: "Production environment"
    providers:
      - type: env_file
        path: ".env.production"

secrets:
  DATABASE_URL:
    description: "PostgreSQL connection string"
    required:
      - local
      - staging
      - production
    format: url
    pattern: "^postgres(ql)?://"
    example: "postgresql://user:pass@localhost:5432/mydb"
    sensitive: true

  REDIS_URL:
    description: "Redis connection string"
    required:
      - staging
      - production
    optional:
      - local
    format: url
    pattern: "^redis(s)?://"
    default:
      local: "redis://localhost:6379"

  API_SECRET_KEY:
    description: "Secret key for signing JWTs"
    required:
      - local
      - staging
      - production
    min_length: 32
    sensitive: true
    generate:
      type: random
      length: 64
      charset: alphanumeric

  ENABLE_BILLING:
    description: "Feature flag for billing module"
    required:
      - local
      - staging
      - production
    format: boolean
    default:
      local: "false"
      staging: "true"
      production: "true"

  LOG_LEVEL:
    description: "Application log level"
    required:
      - local
      - staging
      - production
    format: enum
    enum_values: ["debug", "info", "warn", "error"]
    default:
      local: "debug"
      staging: "info"
      production: "warn"
    sensitive: false
```

### Step 6.5 — Validate the schema itself

Before adding any secret values, make sure the schema is well-formed:

```bash
secretweaver check
```

**Expected output**:

```
✓ Schema is valid
  Project: my-web-app
  Stages:  local, staging, production
  Secrets: 5 defined
  Groups:  0 defined
  Dependencies: 0 edges, no cycles
```

If there's an error (e.g., a typo in a format name), you'll see something like:

```
✗ Schema validation failed
  → secrets.API_SECRET_KEY.format: unknown variant `urll`, expected one of
    `string`, `url`, `boolean`, `integer`, `json`, `base64`, `enum`, `pem`, `hex`
    at line 42, column 12
```

### Step 6.6 — Create your local `.env` file

Create `.env.local` with your actual development values:

```bash
cat > .env.local << 'EOF'
DATABASE_URL=postgresql://dev:devpass@localhost:5432/mywebapp_dev
API_SECRET_KEY=super-secret-key-that-is-at-least-32-chars-long-here
ENABLE_BILLING=false
LOG_LEVEL=debug
EOF
```

> **Important**: Make sure `.env.local` is in your `.gitignore`! SecretWeaver's `init` command adds this automatically, but verify:
>
> ```bash
> cat .gitignore | grep env
> # Expected:
> # .env
> # .env.*
> # !.env.example
> ```

### Step 6.7 — Validate your local secrets

```bash
secretweaver validate --stage local
```

**Expected output**:

```
╭──────────────────────────────────────────────────────────╮
│ Validation Report: local                                 │
├──────────────────────────────────────────────────────────┤
│ ✓ DATABASE_URL        present, valid URL                 │
│ ○ REDIS_URL           optional, not set (has default)    │
│ ✓ API_SECRET_KEY      present, valid (64 chars)          │
│ ✓ ENABLE_BILLING      present, valid boolean (false)     │
│ ✓ LOG_LEVEL           present, valid enum (debug)        │
├──────────────────────────────────────────────────────────┤
│ Result: PASS                                             │
│   Required: 4/4 present                                  │
│   Optional: 1 (0 set, 1 with defaults)                   │
│   Errors: 0  |  Warnings: 0                              │
╰──────────────────────────────────────────────────────────╯
```

### Step 6.8 — Intentionally break something (to see error output)

Edit `.env.local` and change `LOG_LEVEL=debug` to `LOG_LEVEL=verbose`:

```bash
sed -i 's/LOG_LEVEL=debug/LOG_LEVEL=verbose/' .env.local
secretweaver validate --stage local
```

**Expected output**:

```
╭──────────────────────────────────────────────────────────╮
│ Validation Report: local                                 │
├──────────────────────────────────────────────────────────┤
│ ✓ DATABASE_URL        present, valid URL                 │
│ ○ REDIS_URL           optional, not set (has default)    │
│ ✓ API_SECRET_KEY      present, valid (64 chars)          │
│ ✓ ENABLE_BILLING      present, valid boolean (false)     │
│ ✗ LOG_LEVEL           INVALID ENUM VALUE                 │
│                       allowed: [debug, info, warn, error]│
│                       got: "verbose"                     │
├──────────────────────────────────────────────────────────┤
│ Result: FAIL                                             │
│   Required: 4/4 present                                  │
│   Errors: 1  |  Warnings: 0                              │
╰──────────────────────────────────────────────────────────╯
```

**Exit code**: `1` (this is what makes it CI/CD friendly — your pipeline will fail).

Fix it back:

```bash
sed -i 's/LOG_LEVEL=verbose/LOG_LEVEL=debug/' .env.local
```

---

## 7. Local Development Workflow

Here's the day-to-day workflow you'll use once SecretWeaver is set up.

### 7.1 Generate a new secret value

When you need a fresh API key or token:

```bash
# Generate and print to stdout (for copying)
secretweaver generate --key API_SECRET_KEY --stdout
# Output: kX9mQ2vL8nR4wF6jH1pT3yB7cA0eI5sD9gK2mN4qR6tU8xW1zJ3vP7bY5

# Generate and write directly to the .env file
secretweaver generate --key API_SECRET_KEY
# Output: ✓ Generated new value for API_SECRET_KEY → .env.local
```

### 7.2 List all secrets for a stage

```bash
# Overview (values masked)
secretweaver list --stage local
```

**Expected output**:

```
Secrets for stage: local
┌──────────────────┬──────────┬─────────────┬──────────────────────────────┐
│ Key              │ Status   │ Sensitivity │ Value                        │
├──────────────────┼──────────┼─────────────┼──────────────────────────────┤
│ DATABASE_URL     │ ✓ set    │ sensitive   │ postgresql://dev:****@lo...  │
│ REDIS_URL        │ ○ unset  │ —           │ (default: redis://localh...) │
│ API_SECRET_KEY   │ ✓ set    │ sensitive   │ ****                         │
│ ENABLE_BILLING   │ ✓ set    │ —           │ false                        │
│ LOG_LEVEL        │ ✓ set    │ —           │ debug                        │
└──────────────────┴──────────┴─────────────┴──────────────────────────────┘
```

```bash
# Show actual values (use with caution!)
secretweaver list --stage local --show-values
# ⚠️  WARNING: Displaying secret values. Do not share this output.
```

### 7.3 Pull secrets from a provider into a file

```bash
# Pull from the staging provider into .env.staging
secretweaver pull --stage staging
# ✓ Pulled 6 secrets → .env.staging

# Pull with defaults filled in for missing optional secrets
secretweaver pull --stage local --with-defaults
# ✓ Pulled 4 secrets + 1 default → .env.local
```

### 7.4 Push secrets to a provider

```bash
# Push from a file to the staging provider
secretweaver push --stage staging --from .env.staging
# Pushing 6 secrets to env_file (.env.staging)...
#   ✓ DATABASE_URL        [updated]
#   ✓ REDIS_URL           [created]
#   ✓ API_SECRET_KEY      [updated]
#   ✓ STRIPE_SECRET_KEY   [created]
#   ✓ ENABLE_BILLING      [created]
#   ✓ LOG_LEVEL           [created]
# Done! 6 secrets pushed.

# Dry run — see what would happen without making changes
secretweaver push --stage staging --from .env.staging --dry-run
# [DRY RUN] Would update: DATABASE_URL, API_SECRET_KEY
# [DRY RUN] Would create: REDIS_URL, STRIPE_SECRET_KEY, ENABLE_BILLING, LOG_LEVEL
```

### 7.5 See what's out of sync

```bash
secretweaver diff --stage local
```

**Expected output**:

```
=== Diff for stage 'local' ===

Secrets to add:
  + REDIS_URL [MISSING (optional)]

Secrets not in schema:
  - OLD_DEPRECATED_KEY [NOT IN SCHEMA]

2 differences found.
```

### 7.6 CI/CD mode

In your CI pipeline, use `--ci` and `--format json` for machine-readable output:

```bash
# In a GitHub Actions step, for example:
secretweaver validate --stage staging --ci --format json
```

**Expected JSON output**:

```json
{
  "stage": "staging",
  "passed": false,
  "errors": 1,
  "warnings": 0,
  "total_secrets": 5,
  "present_secrets": 4,
  "issues": [
    {
      "type": "missing",
      "severity": "error",
      "secret": "STRIPE_SECRET_KEY",
      "stage": "staging",
      "message": "Required secret is missing"
    }
  ]
}
```

The exit code will be `1` if there are errors, `0` if clean.

---

## 8. IDE Setup (Optional)

### VS Code

Install these extensions:

| Extension | Purpose |
|---|---|
| **rust-analyzer** | Rust language support, inline errors, go-to-definition |
| **Even Better TOML** | Syntax highlighting for `Cargo.toml` |
| **YAML** (Red Hat) | Syntax highlighting and validation for `secretweaver.yaml` |

#### Recommended `settings.json` additions

```json
{
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.cargo.features": "all",
  "[rust]": {
    "editor.formatOnSave": true,
    "editor.defaultFormatter": "rust-lang.rust-analyzer"
  },
  "files.associations": {
    "secretweaver.yaml": "yaml"
  }
}
```

#### YAML Schema Validation (advanced)

You can create a JSON Schema for `secretweaver.yaml` and associate it in VS Code for autocompletion:

```json
// .vscode/settings.json
{
  "yaml.schemas": {
    "./.secretweaver/schema.json": "secretweaver.yaml"
  }
}
```

> The JSON Schema file can be auto-generated from our Rust types using `schemars`. This is a nice Phase 2 enhancement.

### JetBrains (IntelliJ / RustRover)

1. Install the **Rust** plugin (bundled in RustRover).
2. Open the project folder — the IDE will auto-detect `Cargo.toml`.
3. Enable **Clippy** as the external linter: `Settings → Languages & Frameworks → Rust → External Linters → Clippy`.

---

## 9. Directory Structure Reference

After completing the setup, your project should look like this:

```
my-web-app/
├── .git/
├── .gitignore                    # Should include .env* patterns
├── secretweaver.yaml             # ← Your secret schema (committed to git)
├── .env.local                    # ← Local secrets (NOT committed)
├── .env.staging                  # ← Staging secrets (NOT committed)
├── .env.production               # ← Production secrets (NOT committed)
├── .env.example                  # ← Template with placeholders (committed)
├── package.json                  # Your app's files...
├── src/
│   └── ...
└── .secretweaver/                # ← Auto-managed by SecretWeaver
    ├── rotation.yaml             # Rotation tracking (Phase 3)
    └── audit.log                 # Audit log (Phase 3)
```

### What goes in `.gitignore`

```gitignore
# Secrets - NEVER commit actual values
.env
.env.*
!.env.example

# SecretWeaver internal state
.secretweaver/rotation.yaml
.secretweaver/audit.log
```

### What goes in `.env.example` (committed, safe to share)

```env
# Copy this file to .env.local and fill in your values.
# Run `secretweaver validate --stage local` to check.

DATABASE_URL=postgresql://user:password@localhost:5432/dbname
# REDIS_URL=redis://localhost:6379          # Optional for local
API_SECRET_KEY=<run: secretweaver generate --key API_SECRET_KEY --stdout>
ENABLE_BILLING=false
LOG_LEVEL=debug
```

---

## 10. Troubleshooting

### Problem: `cargo build` fails with OpenSSL errors

> **Note**: This can only happen if something in the dependency tree links
> `openssl-sys`. The Phase 1 build doesn't — if you hit this, your lockfile
> or build is pulling in a Phase 2 cloud-provider dependency. The fixes
> below apply from Phase 2 onward.

**Symptoms**:

```
error: failed to run custom build command for `openssl-sys v0.9.101`
  Could not find directory of OpenSSL installation
```

**Fix**:

```bash
# macOS
brew install openssl@3 pkg-config
export OPENSSL_DIR=$(brew --prefix openssl@3)

# Ubuntu/Debian
sudo apt install libssl-dev pkg-config

# Then retry
cargo clean
cargo build
```

### Problem: `secretweaver: command not found` after `cargo install`

**Symptoms**: You installed the binary but your shell can't find it.

**Fix**:

```bash
# Check if the binary exists
ls ~/.cargo/bin/secretweaver

# Make sure ~/.cargo/bin is in your PATH
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.zshrc  # or ~/.bashrc
source ~/.zshrc

# Verify
which secretweaver
```

### Problem: Schema validation says "unknown stage"

**Symptoms**:

```
✗ Error: Unknown stage: dev
  Available stages: local, staging, production
```

**Fix**: The stage name in your command must exactly match a key under `stages:` in `secretweaver.yaml`. Either use an existing stage name or add the new one to the schema:

```yaml
stages:
  dev:                    # ← Add this
    description: "Dev"
    providers:
      - type: env_file
        path: ".env.dev"
```

### Problem: `validate` passes but `push` says "file not found"

**Symptoms**:

```
✗ Provider error: File does not exist: .env.staging
```

**Fix**: The `.env.staging` file doesn't exist yet. Either create it manually or let SecretWeaver create it:

```bash
# Option A: Create an empty file
touch .env.staging

# Option B: Ensure create_if_missing is true in your schema (it is by default)
# Then use push with --force to create it
secretweaver push --stage staging --from .env.local --force
```

### Problem: Secrets with `=` in the value get truncated

**Symptoms**: Your `DATABASE_URL` with `?sslmode=require&options=-c%20search_path=public` gets cut off.

**Fix**: Wrap the value in quotes in your `.env` file:

```env
DATABASE_URL="postgresql://user:pass@host:5432/db?sslmode=require&options=-c%20search_path=public"
```

SecretWeaver handles quoted values correctly when reading and writing.

### Problem: CI pipeline fails but local validation passes

**Symptoms**: Everything works on your machine but GitHub Actions reports missing secrets.

**Diagnosis checklist**:

1. **Different stage?** Make sure the CI is validating the same stage you tested locally.
2. **Different provider?** CI might be checking GitHub Actions secrets while you tested with `.env` files.
3. **Missing env vars?** The CI runner needs access to the provider credentials (e.g., `GITHUB_TOKEN`).

```yaml
# In your GitHub Actions workflow:
- name: Validate production secrets
  run: secretweaver validate --stage production --ci
  env:
    GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}  # ← Required for GitHub provider
```

### Problem: `cargo run` is slow on every invocation

**Fix**: Use the release build for daily use:

```bash
cargo build --release
# Then either:
./target/release/secretweaver validate --stage local
# Or install it:
cargo install --path .
```

Debug builds include extra checks and are ~5x slower. This only matters during active development of SecretWeaver itself.

---

## Quick Reference Card

| Task | Command |
|---|---|
| Initialize schema | `secretweaver init` |
| Validate schema syntax | `secretweaver check` |
| Validate local secrets | `secretweaver validate --stage local` |
| Validate with strict mode | `secretweaver validate --stage production --strict` |
| List secrets (masked) | `secretweaver list --stage local` |
| Generate a secret | `secretweaver generate --key API_SECRET_KEY` |
| Push to provider | `secretweaver push --stage staging --from .env.staging` |
| Dry-run push | `secretweaver push --stage staging --dry-run` |
| Pull from provider | `secretweaver pull --stage staging` |
| Show diff | `secretweaver diff --stage local` |
| CI/CD JSON output | `secretweaver validate --stage staging --ci --format json` |
| Get help | `secretweaver <command> --help` |

---

**Next step**: Once your local setup is working, see the [Testing Strategy](./03-Testing-Strategy.md) to ensure correctness across all providers, stages, and edge cases.
