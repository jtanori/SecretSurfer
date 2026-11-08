# Decision Points — Resolved

Great, we're aligned on the core architecture. Let me address the two open questions (points 2 and 3) in detail, and lock in the rest.

---

## Point 1: Push-on-Demand ✅ Locked

No daemon, no background sync. You run `secretweaver push` when you're ready. CI pipelines run `secretweaver validate` on every PR. Simple, predictable, no surprise side effects.

---

## Point 2: Schema Security in Git — Deep Analysis

### What's Actually in the Schema File?

Let's audit every field in `secretweaver.yaml` for information leakage:

| Field | Example | Sensitivity | Risk |
|---|---|---|---|
| `project.name` | `"my-saas"` | 🟢 None | Public knowledge |
| `stages` names | `local`, `staging`, `production` | 🟢 None | Standard terminology |
| `provider type` | `env_file`, `github_actions` | 🟢 None | Anyone can see your CI setup |
| `repository` | `"acme/platform"` | 🟢 Low | Public repos are visible; private repos are discoverable via GitHub API anyway |
| `environment` | `"production"` | 🟢 None | Standard |
| `secret name` | `DATABASE_URL`, `STRIPE_SECRET_KEY` | 🟢 Low | Knowing you use Stripe/Postgres is not a vulnerability |
| `format` | `url`, `boolean`, `enum` | 🟢 None | Type metadata |
| `pattern` | `^sk_(test\|live)_` | 🟢 None | These are publicly documented formats (Stripe docs, AWS docs, etc.) |
| `example` | `postgresql://user:pass@localhost:5432/mydb` | 🟡 **Medium** | ⚠️ Could leak real hostnames if someone uses a real URL |
| `default` | `local: "redis://localhost:6379"` | 🟢 Low | Localhost defaults are universal |
| `min_length` | `32` | 🟢 None | Security policy, not a secret |
| `depends_on` | `[STRIPE_SECRET_KEY]` | 🟢 None | Structural metadata |
| `enum_values` | `[debug, info, warn, error]` | 🟢 None | Standard log levels |
| `vercel.project_id` | `"prj_abc123"` | 🟡 **Low** | Vercel project IDs are semi-public (visible in deployment URLs) |

### Verdict: **Safe to Commit** ✅

The schema contains **metadata about your secrets, not the secrets themselves**. It's analogous to a database schema — knowing the column names doesn't give you the data.

An attacker who reads your `secretweaver.yaml` learns:
- "This app uses PostgreSQL, Redis, Stripe, and Sentry" → They could figure this out from your `package.json` or network requests anyway.
- "The Stripe key starts with `sk_`" → This is in Stripe's public documentation.
- "The API key must be at least 32 characters" → This actually *helps* security by enforcing good practices.

### Recommended Best Practices

To keep the schema safe, follow these rules (we'll enforce them in Phase 3's policy engine):

```yaml
# ✅ GOOD: Generic example
example: "postgresql://user:pass@localhost:5432/dbname"

# ❌ BAD: Real infrastructure details in example
example: "postgresql://admin:RealP@ss@prod-db-01.internal.acme.com:5432/production_v2"

# ✅ GOOD: Public format pattern
pattern: "^sk_(test|live)_"

# ❌ BAD: Internal naming convention that reveals infrastructure
pattern: "^vault://prod-cluster-01/namespace/secrets/"
```

### What About Extreme Paranoia?

If you're in a regulated industry (finance, healthcare, defense) where even secret *names* are classified, you have two options:

#### Option A: `.gitattributes` + `git-crypt` (Transparent Encryption)

```bash
# Install git-crypt
brew install git-crypt

# Initialize in your repo
git-crypt init

# Create .gitattributes
echo "secretweaver.yaml filter=git-crypt diff=git-crypt" >> .gitattributes

# The file is encrypted in git but transparently decrypted on checkout
git add .gitattributes secretweaver.yaml
git commit -m "Encrypt schema"
```

With this approach:
- The file is **encrypted at rest** in the git repository
- Developers with the `git-crypt` key see it as plaintext on their machine
- CI/CD pipelines unlock it with the key stored as a CI secret
- SecretWeaver reads it normally (it's plaintext on disk)

#### Option B: Schema Splitting (Phase 3 Enhancement)

We could add support for splitting the schema into a public structure and a private overlay:

```yaml
# secretweaver.yaml (committed, public)
version: "1"
project:
  name: "my-app"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  SECRET_001:
    description: "Primary database connection"
    required: [local, staging, production]
    format: url
  SECRET_002:
    description: "Payment processor key"
    required: [staging, production]
    sensitive: true

# .secretweaver/overlay.yaml (git-crypt encrypted or .gitignored)
aliases:
  SECRET_001: DATABASE_URL
  SECRET_002: STRIPE_SECRET_KEY
```

**My recommendation**: Start with the plain schema in git (it's safe). Add `git-crypt` support as a Phase 3 option for regulated environments. Don't over-engineer this now.

---

## Point 3: CLI Binary vs. Multi-Language Library — Trade-off Analysis

### What You Get with CLI-Only (Current Plan)

| Benefit | Detail |
|---|---|
| **Single artifact** | One binary, no runtime dependencies, no `npm install`, no `pip install`, no version conflicts |
| **Universal** | Works in any CI system, any language project, any Docker image |
| **Fast** | Rust binary starts in < 10ms, validates in < 100ms |
| **Simple distribution** | `curl | sh`, Homebrew, Docker, GitHub Action — all trivial |
| **No FFI headaches** | No segfaults from crossing language boundaries, no memory safety issues |
| **Security** | Single attack surface, no dependency trees from other ecosystems |

### What You'd Gain with Library Bindings

| Use Case | How a Library Helps | How the CLI Handles It Today |
|---|---|---|
| **IDE plugin** (VS Code extension that validates as you type) | Native integration, real-time feedback | CLI can be called via `child_process`, but slower |
| **Custom CI tool** (e.g., a Rust-based deploy tool that validates secrets before deploying) | Direct function call, no subprocess overhead | CLI via `std::process::Command` — works fine, ~10ms overhead |
| **Application runtime** (app reads schema to know which env vars to expect at startup) | Import as a crate/module, zero overhead | App reads `.env` directly; schema validation is a CI concern, not a runtime concern |
| **Web dashboard** (internal tool showing secret health across teams) | WASM module running in the browser | CLI runs on a server, outputs JSON, dashboard consumes it |
| **Terraform/Pulumi provider** (validate secrets exist before `terraform apply`) | Native Go bindings | CLI called from Terraform `external` data source |

### My Recommendation: CLI-First, Library Later

```
Phase 1-2: CLI binary only
    ↓
Phase 3: Publish as a Rust crate (lib.rs)
    ↓  (if demand exists)
Phase 3+: WASM build for browser/Node.js
    ↓  (if demand exists)
Phase 3+: FFI bindings for Python/Go via cbindgen
```

**Why this order**:

1. **95% of use cases are CLI**. Developers run `secretweaver validate` in their terminal or CI. A library doesn't help them.

2. **Rust crate is free**. Once the CLI works, publishing `secretweaver` as a crate on crates.io costs nothing. Other Rust projects can `cargo add secretweaver` and use the validation engine directly. The architecture already separates `lib.rs` from `main.rs`.

3. **WASM is the best cross-language path**. If you need SecretWeaver in a Node.js build tool or a browser dashboard, compiling to WASM (`wasm-pack build`) gives you a portable module that works everywhere without FFI complexity.

4. **FFI bindings are expensive to maintain**. Python bindings (PyO3), Go bindings (cgo), Node bindings (NAPI) each require separate build pipelines, testing matrices, and version synchronization. Only do this if you have concrete demand.

### Concrete Example: What the Rust Crate Looks Like

If someone wants to embed SecretWeaver in their Rust deploy tool:

```rust
// In another Rust project's Cargo.toml:
// [dependencies]
// secretweaver = "0.3"

use secretweaver::schema::parser::parse_schema;
use secretweaver::engine::checker::ValidationEngine;

async fn pre_deploy_check() -> Result<(), Box<dyn std::error::Error>> {
    let schema_yaml = std::fs::read_to_string("secretweaver.yaml")?;
    let schema = parse_schema(&schema_yaml)?;

    let report = ValidationEngine::validate_stage(
        &schema,
        "production",
        &my_custom_provider,
    ).await?;

    if !report.passed {
        eprintln!("❌ {} secret validation errors. Aborting deploy.", report.errors);
        std::process::exit(1);
    }

    println!("✅ All {} secrets validated.", report.present_secrets);
    Ok(())
}
```

This works out of the box once we publish the crate — no additional work needed beyond what we're already building.

---

## Points 4 & 5: Confirmed ✅

- **Point 4**: GitHub's write-only limitation is handled gracefully. The engine checks `capabilities().can_read_values` and falls back to `exists()` / `list_keys()` for write-only providers.

- **Point 5**: Shell provider is the agnosticism escape hatch. 5–6 native providers for popular platforms, shell provider for everything else.

---

## Updated Architecture Summary

With all decisions locked:

```
┌─────────────────────────────────────────────────────────────┐
│                    SecretWeaver v1.0                        │
├─────────────────────────────────────────────────────────────┤
│  Distribution: Single Rust binary                          │
│  Install: curl|sh, Homebrew, npm, Docker, GitHub Action    │
│  Schema: secretweaver.yaml (committed to git, safe)        │
│  Model: Push-on-demand (no daemon)                         │
│  Providers: 6 native + shell escape hatch                  │
│  Library: Rust crate (Phase 3), WASM/FFI if demanded       │
│  AI: Optional Phase 3 add-on, never required               │
├─────────────────────────────────────────────────────────────┤
│  Phase 1 (MVP): Schema + .env + validation + CI mode       │
│  Phase 2 (Env):  GitHub/AWS/Vault/Vercel + scoping + diff  │
│  Phase 3 (Full): Security + rotation + policies + AI       │
└─────────────────────────────────────────────────────────────┘
```

---

## What's Next?

We now have a complete design. The logical next steps are:

1. **Scaffold the Rust project** — Set up `Cargo.toml`, directory structure, and the CLI skeleton with `clap`
2. **Implement the schema parser** — Parse `secretweaver.yaml` into Rust types with full validation
3. **Implement the `.env` provider** — Read/write `.env` files with the conformance suite
4. **Implement the validation engine** — Format checking, pattern matching, dependency graph
5. **Wire up the CLI commands** — `init`, `check`, `validate`, `push`, `pull`, `list`, `generate`

Which of these would you like to start building first? Or would you prefer to refine any other aspect of the design before writing code?
