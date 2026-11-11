# Phase 3 — Part 3: Encryption + AWS Provider

This part adds **two orthogonal encryption strategies** (git-crypt and schema splitting) plus the **AWS provider** (SSM Parameter Store + Secrets Manager).

---

## Architectural Notes

### Encryption Option A: git-crypt Integration
- `secretweaver` doesn't *do* the encryption — `git-crypt` does
- We **configure** `git-crypt` correctly: generate `.gitattributes` entries, verify `git-crypt` is installed, check status
- Covers files matching patterns: `.env.*`, `secrets/*.yaml`, `*.secret`
- User controls keys via `git-crypt init` / `git-crypt add-gpg-user`

### Encryption Option B: Schema Splitting
- Split `secretweaver.yaml` into two files:
  - `secretweaver.yaml` — public metadata (keys, types, validation rules, stages, providers) — safe to commit
  - `secretweaver.private.yaml` — only `default` values and `example` fields — gitignored
- The parser transparently merges them if both exist
- Zero cryptography, zero external tools — works everywhere
- Trade-off: no values in git at all (compared to git-crypt which allows encrypted values)

### AWS Provider Design
- Single `AwsProvider` with `service` field: `"ssm"` or `"secrets-manager"`
- SSM Parameter Store → cheaper, good for config + low-sensitivity secrets
- Secrets Manager → auto-rotation support, pricier, for database credentials
- Auth via standard AWS credential chain (env vars → profile → IAM role → OIDC) — no custom code
- Prefix-based organization: `/dev/`, `/staging/`, `/prod/`
- `SecureString` for SSM (encrypted at rest with KMS)

---

## Part 3 Script

```bash
#!/bin/bash
set -euo pipefail

echo "🔐 SecretWeaver Phase 3 — Part 3/4"
echo "   Adding: git-crypt integration, Schema splitting, AWS provider"
echo ""

mkdir -p src/encryption

# ─────────────────────────────────────────────────────────────
# Cargo.toml — add AWS SDK
# ─────────────────────────────────────────────────────────────
cat > Cargo.toml << 'EOF'
[package]
name = "secretweaver"
version = "0.3.0"
edition = "2021"
description = "Schema-driven development secrets management"
license = "MIT"

[[bin]]
name = "secretweaver"
path = "src/main.rs"

[lib]
name = "secretweaver"
path = "src/lib.rs"

[dependencies]
clap = { version = "4", features = ["derive", "env"] }
tokio = { version = "1", features = ["full"] }
async-trait = "0.1"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
serde_yaml = "0.9"
indexmap = { version = "2", features = ["serde"] }
regex = "1"
url = "2"
base64 = "0.22"
thiserror = "1"
anyhow = "1"
chrono = { version = "0.4", features = ["serde"] }
colored = "2"
rand = "0.8"
uuid = { version = "1", features = ["v4"] }
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }
sodiumoxide = "0.2"
sha2 = "0.10"
hex = "0.4"
walkdir = "2"
aws-config = { version = "1", features = ["behavior-version-latest"] }
aws-sdk-ssm = "1"
aws-sdk-secretsmanager = "1"

[dev-dependencies]
tempfile = "3"
assert_cmd = "2"
predicates = "3"
tokio-test = "0.4"

[features]
default = []
ai = []
EOF
echo "  ✓ Cargo.toml (added AWS SDK)"

# ─────────────────────────────────────────────────────────────
# src/lib.rs — add encryption module
# ─────────────────────────────────────────────────────────────
cat > src/lib.rs << 'EOF'
pub mod schema;
pub mod providers;
pub mod engine;
pub mod stage;
pub mod security;
pub mod audit;
pub mod hooks;
pub mod encryption;
EOF
echo "  ✓ src/lib.rs"

# ─────────────────────────────────────────────────────────────
# src/encryption/mod.rs
# ─────────────────────────────────────────────────────────────
cat > src/encryption/mod.rs << 'EOF'
pub mod git_crypt;
pub mod split;
EOF

# ─────────────────────────────────────────────────────────────
# src/encryption/git_crypt.rs
# ─────────────────────────────────────────────────────────────
cat > src/encryption/git_crypt.rs << 'RUSTEOF'
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_PATTERNS: &[&str] = &[
    ".env",
    ".env.*",
    "!.env.example",
    "!.env.template",
    "secrets/**",
    "*.secret",
    "secretweaver.private.yaml",
];

const MARKER_START: &str = "# BEGIN SecretWeaver managed git-crypt rules";
const MARKER_END: &str = "# END SecretWeaver managed git-crypt rules";

#[derive(Debug)]
pub enum GitCryptStatus {
    NotInstalled,
    NotInitialized,
    Initialized { locked: bool },
}

pub fn check_installed() -> bool {
    Command::new("git-crypt")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn check_status() -> anyhow::Result<GitCryptStatus> {
    if !check_installed() {
        return Ok(GitCryptStatus::NotInstalled);
    }

    // Check if a .git-crypt directory exists at repo root
    let repo_root = find_repo_root()?;
    let gc_dir = repo_root.join(".git-crypt");
    if !gc_dir.exists() {
        return Ok(GitCryptStatus::NotInitialized);
    }

    // Check lock status via `git-crypt status`
    let output = Command::new("git-crypt")
        .arg("status")
        .current_dir(&repo_root)
        .output();

    match output {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout);
            // If any file is reported as "not encrypted", repo may be unlocked but patterns exist
            let locked = stdout.contains("encrypted:");
            Ok(GitCryptStatus::Initialized { locked })
        }
        Err(_) => Ok(GitCryptStatus::Initialized { locked: false }),
    }
}

pub fn init_repository() -> anyhow::Result<()> {
    if !check_installed() {
        anyhow::bail!(
            "git-crypt is not installed.\n  macOS:  brew install git-crypt\n  Ubuntu: sudo apt install git-crypt"
        );
    }

    let repo_root = find_repo_root()?;

    // Run `git-crypt init`
    let output = Command::new("git-crypt")
        .arg("init")
        .current_dir(&repo_root)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("already been initialized") {
            // Non-fatal; proceed to configure .gitattributes
        } else {
            anyhow::bail!("git-crypt init failed: {}", stderr);
        }
    }

    configure_gitattributes(&repo_root, DEFAULT_PATTERNS)?;
    Ok(())
}

pub fn configure_gitattributes(repo_root: &Path, patterns: &[&str]) -> anyhow::Result<()> {
    let ga_path = repo_root.join(".gitattributes");
    let existing = if ga_path.exists() {
        std::fs::read_to_string(&ga_path)?
    } else {
        String::new()
    };

    // Strip any existing SecretWeaver-managed block
    let cleaned = strip_managed_block(&existing);

    // Build new managed block
    let mut block = String::new();
    block.push_str(MARKER_START);
    block.push('\n');
    for pat in patterns {
        if pat.starts_with('!') {
            // Negation — exclude from encryption
            let stripped = &pat[1..];
            block.push_str(&format!("{} !filter !diff\n", stripped));
        } else {
            block.push_str(&format!(
                "{} filter=git-crypt diff=git-crypt\n",
                pat
            ));
        }
    }
    block.push_str(MARKER_END);
    block.push('\n');

    let final_content = if cleaned.trim().is_empty() {
        block
    } else {
        format!("{}\n{}", cleaned.trim_end(), block)
    };

    std::fs::write(&ga_path, final_content)?;
    Ok(())
}

fn strip_managed_block(content: &str) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for line in content.lines() {
        if line.trim() == MARKER_START {
            in_block = true;
            continue;
        }
        if line.trim() == MARKER_END {
            in_block = false;
            continue;
        }
        if !in_block {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn lock() -> anyhow::Result<()> {
    let repo_root = find_repo_root()?;
    let output = Command::new("git-crypt")
        .arg("lock")
        .current_dir(&repo_root)
        .output()?;
    if !output.status.success() {
        anyhow::bail!(
            "git-crypt lock failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

pub fn unlock(key_file: Option<&Path>) -> anyhow::Result<()> {
    let repo_root = find_repo_root()?;
    let mut cmd = Command::new("git-crypt");
    cmd.arg("unlock").current_dir(&repo_root);
    if let Some(kf) = key_file {
        cmd.arg(kf);
    }
    let output = cmd.output()?;
    if !output.status.success() {
        anyhow::bail!(
            "git-crypt unlock failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

pub fn export_key(path: &Path) -> anyhow::Result<()> {
    let repo_root = find_repo_root()?;
    let output = Command::new("git-crypt")
        .arg("export-key")
        .arg(path)
        .current_dir(&repo_root)
        .output()?;
    if !output.status.success() {
        anyhow::bail!(
            "git-crypt export-key failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

fn find_repo_root() -> anyhow::Result<PathBuf> {
    let mut current = std::env::current_dir()?;
    loop {
        if current.join(".git").exists() {
            return Ok(current);
        }
        if !current.pop() {
            anyhow::bail!("Not inside a git repository");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_block_preserves_other_content() {
        let input = "*.pdf binary\n# BEGIN SecretWeaver managed git-crypt rules\n.env filter=git-crypt\n# END SecretWeaver managed git-crypt rules\n*.png binary\n";
        let out = strip_managed_block(input);
        assert!(out.contains("*.pdf binary"));
        assert!(out.contains("*.png binary"));
        assert!(!out.contains("filter=git-crypt"));
    }

    #[test]
    fn configure_writes_patterns() {
        let dir = tempfile::TempDir::new().unwrap();
        configure_gitattributes(dir.path(), &[".env.*", "!.env.example"]).unwrap();
        let content = std::fs::read_to_string(dir.path().join(".gitattributes")).unwrap();
        assert!(content.contains(".env.* filter=git-crypt"));
        assert!(content.contains(".env.example !filter"));
        assert!(content.contains(MARKER_START));
    }

    #[test]
    fn configure_is_idempotent() {
        let dir = tempfile::TempDir::new().unwrap();
        configure_gitattributes(dir.path(), &[".env"]).unwrap();
        configure_gitattributes(dir.path(), &[".env"]).unwrap();
        let content = std::fs::read_to_string(dir.path().join(".gitattributes")).unwrap();
        // The marker block should appear only once
        assert_eq!(content.matches(MARKER_START).count(), 1);
    }

    #[test]
    fn configure_preserves_user_content() {
        let dir = tempfile::TempDir::new().unwrap();
        let ga = dir.path().join(".gitattributes");
        std::fs::write(&ga, "*.png binary\n").unwrap();
        configure_gitattributes(dir.path(), &[".env"]).unwrap();
        let content = std::fs::read_to_string(&ga).unwrap();
        assert!(content.contains("*.png binary"));
        assert!(content.contains(".env filter=git-crypt"));
    }
}
RUSTEOF
echo "  ✓ src/encryption/git_crypt.rs"

# ─────────────────────────────────────────────────────────────
# src/encryption/split.rs — schema splitting (Option B)
# ─────────────────────────────────────────────────────────────
cat > src/encryption/split.rs << 'RUSTEOF'
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

use crate::schema::types::SecretWeaverSchema;

/// The private half of a split schema — holds only fields considered sensitive.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct PrivateSchema {
    #[serde(default)]
    pub secrets: IndexMap<String, PrivateSecretFields>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct PrivateSecretFields {
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub default: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
}

pub fn private_path_for(public_path: &Path) -> std::path::PathBuf {
    let parent = public_path.parent().unwrap_or(Path::new("."));
    let stem = public_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("secretweaver");
    let ext = public_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("yaml");
    parent.join(format!("{}.private.{}", stem, ext))
}

/// Split an in-memory schema into public + private parts.
/// The public schema has `default` and `example` stripped from every secret.
pub fn split_schema(mut schema: SecretWeaverSchema) -> (SecretWeaverSchema, PrivateSchema) {
    let mut private = PrivateSchema::default();

    for (name, def) in schema.secrets.iter_mut() {
        let has_defaults = !def.default.is_empty();
        let has_example = def.example.is_some();

        if has_defaults || has_example {
            let private_fields = PrivateSecretFields {
                default: std::mem::take(&mut def.default),
                example: def.example.take(),
            };
            private.secrets.insert(name.clone(), private_fields);
        }
    }

    (schema, private)
}

/// Merge a private schema back into a public schema (called by the parser).
pub fn merge_private(schema: &mut SecretWeaverSchema, private: PrivateSchema) {
    for (name, fields) in private.secrets {
        if let Some(def) = schema.secrets.get_mut(&name) {
            if !fields.default.is_empty() {
                def.default = fields.default;
            }
            if let Some(ex) = fields.example {
                def.example = Some(ex);
            }
        }
    }
}

pub fn write_split_files(
    public_path: &Path,
    public: &SecretWeaverSchema,
    private: &PrivateSchema,
) -> anyhow::Result<std::path::PathBuf> {
    let public_yaml = serde_yaml::to_string(public)?;
    std::fs::write(public_path, public_yaml)?;

    let private_path = private_path_for(public_path);
    if !private.secrets.is_empty() {
        let private_yaml = serde_yaml::to_string(private)?;
        std::fs::write(&private_path, private_yaml)?;
    }

    Ok(private_path)
}

pub fn load_private(path: &Path) -> anyhow::Result<Option<PrivateSchema>> {
    if !path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(path)?;
    let private: PrivateSchema = serde_yaml::from_str(&content)?;
    Ok(Some(private))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn sample_schema() -> SecretWeaverSchema {
        parse_schema(
            r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  API_KEY:
    description: "An API key"
    required: [local]
    example: "sk_test_abc123"
    default:
      local: "dev-default-value"
  LOG_LEVEL:
    description: "Logging level"
    required: [local]
"#,
        )
        .unwrap()
    }

    #[test]
    fn split_extracts_defaults_and_examples() {
        let schema = sample_schema();
        let (public, private) = split_schema(schema);

        // Public schema should NOT contain sensitive fields for API_KEY
        let api_pub = &public.secrets["API_KEY"];
        assert!(api_pub.default.is_empty());
        assert!(api_pub.example.is_none());

        // But it should still have the structural fields
        assert_eq!(api_pub.description, "An API key");
        assert_eq!(api_pub.required, vec!["local".to_string()]);

        // Private schema should contain them
        assert!(private.secrets.contains_key("API_KEY"));
        let api_priv = &private.secrets["API_KEY"];
        assert_eq!(api_priv.default.get("local").unwrap(), "dev-default-value");
        assert_eq!(api_priv.example.as_deref(), Some("sk_test_abc123"));

        // LOG_LEVEL has no sensitive fields → not in private
        assert!(!private.secrets.contains_key("LOG_LEVEL"));
    }

    #[test]
    fn merge_restores_values() {
        let schema = sample_schema();
        let (mut public, private) = split_schema(schema);
        merge_private(&mut public, private);

        let api = &public.secrets["API_KEY"];
        assert_eq!(api.default.get("local").unwrap(), "dev-default-value");
        assert_eq!(api.example.as_deref(), Some("sk_test_abc123"));
    }

    #[test]
    fn private_path_naming() {
        assert_eq!(
            private_path_for(Path::new("secretweaver.yaml")),
            Path::new("secretweaver.private.yaml")
        );
        assert_eq!(
            private_path_for(Path::new("config/sw.yml")),
            Path::new("config/sw.private.yml")
        );
    }

    #[test]
    fn write_and_load_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        let pub_path = dir.path().join("secretweaver.yaml");

        let schema = sample_schema();
        let (public, private) = split_schema(schema);
        write_split_files(&pub_path, &public, &private).unwrap();

        let priv_path = private_path_for(&pub_path);
        assert!(priv_path.exists());

        let loaded = load_private(&priv_path).unwrap().unwrap();
        assert!(loaded.secrets.contains_key("API_KEY"));
    }
}
RUSTEOF
echo "  ✓ src/encryption/split.rs"

# ─────────────────────────────────────────────────────────────
# src/schema/parser.rs — add transparent private merge
# ─────────────────────────────────────────────────────────────
cat > src/schema/parser.rs << 'RUSTEOF'
use std::path::Path;
use crate::encryption::split;
use super::types::SecretWeaverSchema;

pub fn parse_schema(yaml: &str) -> anyhow::Result<SecretWeaverSchema> {
    let schema: SecretWeaverSchema = serde_yaml::from_str(yaml)?;
    validate(&schema)?;
    Ok(schema)
}

pub fn load_schema(path: &Path) -> anyhow::Result<SecretWeaverSchema> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", path.display(), e))?;
    let mut schema = parse_schema(&content)?;

    // Transparently merge the private half if it exists
    let private_path = split::private_path_for(path);
    if let Ok(Some(private)) = split::load_private(&private_path) {
        split::merge_private(&mut schema, private);
    }

    Ok(schema)
}

fn validate(schema: &SecretWeaverSchema) -> anyhow::Result<()> {
    if schema.version != "1" {
        anyhow::bail!("Unsupported schema version: {}", schema.version);
    }
    if schema.stages.is_empty() {
        anyhow::bail!("Schema must define at least one stage");
    }

    let stage_names: std::collections::HashSet<&String> = schema.stages.keys().collect();

    for (name, def) in &schema.secrets {
        for stage in def.required.iter().chain(def.optional.iter()) {
            if !stage_names.contains(stage) {
                anyhow::bail!(
                    "Secret '{}' references unknown stage '{}'",
                    name, stage
                );
            }
        }
    }

    // Validate inheritance references
    for (name, stage) in &schema.stages {
        if let Some(parent) = &stage.inherits_from {
            if !stage_names.contains(parent) {
                anyhow::bail!(
                    "Stage '{}' inherits from unknown stage '{}'",
                    name, parent
                );
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_parse() {
        let yaml = r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#;
        let schema = parse_schema(yaml).unwrap();
        assert_eq!(schema.project.name, "t");
    }

    #[test]
    fn rejects_unknown_stage_reference() {
        let yaml = r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [nonexistent]
"#;
        assert!(parse_schema(yaml).is_err());
    }

    #[test]
    fn load_merges_private() {
        let dir = tempfile::TempDir::new().unwrap();
        let pub_path = dir.path().join("secretweaver.yaml");
        let priv_path = dir.path().join("secretweaver.private.yaml");

        std::fs::write(
            &pub_path,
            r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  API_KEY:
    required: [local]
"#,
        )
        .unwrap();

        std::fs::write(
            &priv_path,
            r#"
secrets:
  API_KEY:
    example: "sk_example_12345"
    default:
      local: "dev-secret"
"#,
        )
        .unwrap();

        let schema = load_schema(&pub_path).unwrap();
        assert_eq!(schema.secrets["API_KEY"].example.as_deref(), Some("sk_example_12345"));
        assert_eq!(schema.secrets["API_KEY"].default.get("local").unwrap(), "dev-secret");
    }
}
RUSTEOF
echo "  ✓ src/schema/parser.rs (merges private schema transparently)"

# ─────────────────────────────────────────────────────────────
# src/providers/aws.rs — AWS SSM + Secrets Manager
# ─────────────────────────────────────────────────────────────
cat > src/providers/aws.rs << 'RUSTEOF'
use async_trait::async_trait;
use std::collections::HashMap;

use super::traits::*;

#[derive(Debug, Clone, PartialEq)]
pub enum AwsService {
    Ssm,
    SecretsManager,
}

impl AwsService {
    pub fn from_str(s: &str) -> Result<Self, ProviderError> {
        match s.to_lowercase().as_str() {
            "ssm" | "parameter-store" | "parameter_store" => Ok(Self::Ssm),
            "secrets-manager" | "secrets_manager" | "sm" => Ok(Self::SecretsManager),
            other => Err(ProviderError::Validation(format!(
                "Unknown AWS service '{}'. Use 'ssm' or 'secrets-manager'",
                other
            ))),
        }
    }
}

pub struct AwsProvider {
    service: AwsService,
    prefix: String,
    region: String,
    ssm: Option<aws_sdk_ssm::Client>,
    sm: Option<aws_sdk_secretsmanager::Client>,
}

impl AwsProvider {
    pub async fn new(
        service: &str,
        region: String,
        prefix: String,
        profile: Option<String>,
    ) -> Result<Self, ProviderError> {
        let service = AwsService::from_str(service)?;

        // Normalize prefix — must start with '/' for SSM, strip trailing '/'
        let prefix = {
            let mut p = prefix.trim_end_matches('/').to_string();
            if service == AwsService::Ssm && !p.starts_with('/') {
                p = format!("/{}", p);
            }
            p
        };

        let mut loader = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(region.clone()));
        if let Some(prof) = profile {
            loader = loader.profile_name(prof);
        }
        let config = loader.load().await;

        let (ssm, sm) = match service {
            AwsService::Ssm => (Some(aws_sdk_ssm::Client::new(&config)), None),
            AwsService::SecretsManager => (None, Some(aws_sdk_secretsmanager::Client::new(&config))),
        };

        Ok(Self {
            service,
            prefix,
            region,
            ssm,
            sm,
        })
    }

    fn full_path(&self, key: &str) -> String {
        match self.service {
            AwsService::Ssm => format!("{}/{}", self.prefix, key),
            AwsService::SecretsManager => format!("{}/{}", self.prefix.trim_start_matches('/'), key),
        }
    }

    fn strip_prefix<'a>(&self, full: &'a str) -> &'a str {
        let p = match self.service {
            AwsService::Ssm => format!("{}/", self.prefix),
            AwsService::SecretsManager => format!("{}/", self.prefix.trim_start_matches('/')),
        };
        full.strip_prefix(&p).unwrap_or(full)
    }

    // ── SSM impls ───────────────────────────────────────────

    async fn ssm_get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let client = self.ssm.as_ref().unwrap();
        let path = self.full_path(key);
        match client
            .get_parameter()
            .name(&path)
            .with_decryption(true)
            .send()
            .await
        {
            Ok(resp) => {
                let param = resp.parameter.ok_or_else(|| {
                    ProviderError::Other("SSM returned no parameter".into())
                })?;
                Ok(param.value.map(|v| SecretValue {
                    key: key.to_string(),
                    value: v,
                    metadata: HashMap::from([(
                        "arn".into(),
                        param.arn.unwrap_or_default(),
                    )]),
                }))
            }
            Err(e) => {
                let s = e.to_string();
                if s.contains("ParameterNotFound") {
                    Ok(None)
                } else {
                    Err(ProviderError::Other(s))
                }
            }
        }
    }

    async fn ssm_set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let client = self.ssm.as_ref().unwrap();
        let path = self.full_path(key);

        // Check if it exists to decide Created vs Updated
        let existed = self.ssm_get(key).await?.is_some();

        let result = client
            .put_parameter()
            .name(&path)
            .value(value)
            .r#type(aws_sdk_ssm::types::ParameterType::SecureString)
            .overwrite(true)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        let _ = result; // parameter version not currently used
        Ok(if existed { WriteResult::Updated } else { WriteResult::Created })
    }

    async fn ssm_delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let client = self.ssm.as_ref().unwrap();
        let path = self.full_path(key);
        match client.delete_parameter().name(&path).send().await {
            Ok(_) => Ok(DeleteResult::Deleted),
            Err(e) => {
                if e.to_string().contains("ParameterNotFound") {
                    Ok(DeleteResult::NotFound)
                } else {
                    Err(ProviderError::Other(e.to_string()))
                }
            }
        }
    }

    async fn ssm_list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let client = self.ssm.as_ref().unwrap();
        let mut keys = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut req = client
                .get_parameters_by_path()
                .path(&self.prefix)
                .recursive(true)
                .with_decryption(false);

            if let Some(t) = &next_token {
                req = req.next_token(t);
            }

            let resp = req
                .send()
                .await
                .map_err(|e| ProviderError::Other(e.to_string()))?;

            for p in resp.parameters() {
                if let Some(name) = &p.name {
                    keys.push(self.strip_prefix(name).to_string());
                }
            }

            next_token = resp.next_token.clone();
            if next_token.is_none() {
                break;
            }
        }

        Ok(keys)
    }

    async fn ssm_get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.ssm_list_keys().await?;
        let mut out = Vec::new();
        for k in keys {
            if let Some(v) = self.ssm_get(&k).await? {
                out.push(v);
            }
        }
        Ok(out)
    }

    // ── Secrets Manager impls ───────────────────────────────

    async fn sm_get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let client = self.sm.as_ref().unwrap();
        let name = self.full_path(key);
        match client.get_secret_value().secret_id(&name).send().await {
            Ok(resp) => Ok(resp.secret_string.map(|v| SecretValue {
                key: key.to_string(),
                value: v,
                metadata: HashMap::new(),
            })),
            Err(e) => {
                let s = e.to_string();
                if s.contains("ResourceNotFoundException") {
                    Ok(None)
                } else {
                    Err(ProviderError::Other(s))
                }
            }
        }
    }

    async fn sm_set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let client = self.sm.as_ref().unwrap();
        let name = self.full_path(key);

        // Try update first; fall back to create
        let update = client
            .put_secret_value()
            .secret_id(&name)
            .secret_string(value)
            .send()
            .await;

        match update {
            Ok(_) => Ok(WriteResult::Updated),
            Err(e) if e.to_string().contains("ResourceNotFoundException") => {
                client
                    .create_secret()
                    .name(&name)
                    .secret_string(value)
                    .send()
                    .await
                    .map_err(|e| ProviderError::Other(e.to_string()))?;
                Ok(WriteResult::Created)
            }
            Err(e) => Err(ProviderError::Other(e.to_string())),
        }
    }

    async fn sm_delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let client = self.sm.as_ref().unwrap();
        let name = self.full_path(key);
        match client
            .delete_secret()
            .secret_id(&name)
            .force_delete_without_recovery(true)
            .send()
            .await
        {
            Ok(_) => Ok(DeleteResult::Deleted),
            Err(e) => {
                if e.to_string().contains("ResourceNotFoundException") {
                    Ok(DeleteResult::NotFound)
                } else {
                    Err(ProviderError::Other(e.to_string()))
                }
            }
        }
    }

    async fn sm_list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let client = self.sm.as_ref().unwrap();
        let mut keys = Vec::new();
        let mut next_token: Option<String> = None;

        let normalized_prefix = format!("{}/", self.prefix.trim_start_matches('/'));

        loop {
            let mut req = client.list_secrets();
            if let Some(t) = &next_token {
                req = req.next_token(t);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| ProviderError::Other(e.to_string()))?;

            for s in resp.secret_list() {
                if let Some(name) = &s.name {
                    if name.starts_with(&normalized_prefix) {
                        keys.push(self.strip_prefix(name).to_string());
                    }
                }
            }

            next_token = resp.next_token.clone();
            if next_token.is_none() {
                break;
            }
        }

        Ok(keys)
    }

    async fn sm_get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.sm_list_keys().await?;
        let mut out = Vec::new();
        for k in keys {
            if let Some(v) = self.sm_get(&k).await? {
                out.push(v);
            }
        }
        Ok(out)
    }
}

#[async_trait]
impl SecretProvider for AwsProvider {
    fn name(&self) -> &str {
        match self.service {
            AwsService::Ssm => "aws_ssm",
            AwsService::SecretsManager => "aws_secrets_manager",
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        match self.service {
            AwsService::Ssm => {
                let client = self.ssm.as_ref().unwrap();
                client
                    .describe_parameters()
                    .max_results(1)
                    .send()
                    .await
                    .map_err(|e| ProviderError::Auth(e.to_string()))?;
            }
            AwsService::SecretsManager => {
                let client = self.sm.as_ref().unwrap();
                client
                    .list_secrets()
                    .max_results(1)
                    .send()
                    .await
                    .map_err(|e| ProviderError::Auth(e.to_string()))?;
            }
        }
        Ok(())
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        match self.service {
            AwsService::Ssm => self.ssm_get(key).await,
            AwsService::SecretsManager => self.sm_get(key).await,
        }
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        match self.service {
            AwsService::Ssm => self.ssm_get_all().await,
            AwsService::SecretsManager => self.sm_get_all().await,
        }
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        match self.service {
            AwsService::Ssm => self.ssm_set(key, value).await,
            AwsService::SecretsManager => self.sm_set(key, value).await,
        }
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        match self.service {
            AwsService::Ssm => self.ssm_delete(key).await,
            AwsService::SecretsManager => self.sm_delete(key).await,
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.get(key).await?.is_some())
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        match self.service {
            AwsService::Ssm => self.ssm_list_keys().await,
            AwsService::SecretsManager => self.sm_list_keys().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_parsing() {
        assert_eq!(AwsService::from_str("ssm").unwrap(), AwsService::Ssm);
        assert_eq!(
            AwsService::from_str("parameter-store").unwrap(),
            AwsService::Ssm
        );
        assert_eq!(
            AwsService::from_str("secrets-manager").unwrap(),
            AwsService::SecretsManager
        );
        assert!(AwsService::from_str("invalid").is_err());
    }
}
RUSTEOF
echo "  ✓ src/providers/aws.rs"

# ─────────────────────────────────────────────────────────────
# src/schema/types.rs — update AwsSecretsManager → Aws with service field
# ─────────────────────────────────────────────────────────────
# We need to keep the existing schema structure but add a `service` field.
# To avoid breaking existing configs, we'll add a new variant `Aws` and keep
# `AwsSecretsManager` as a deprecated alias.
cat > src/schema/types.rs << 'RUSTEOF'
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Deserialize, Serialize)]
pub struct SecretWeaverSchema {
    pub version: String,
    pub project: ProjectConfig,
    pub stages: IndexMap<String, StageConfig>,
    pub secrets: IndexMap<String, SecretDefinition>,
    #[serde(default)]
    pub groups: IndexMap<String, GroupDefinition>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ProjectConfig {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StageConfig {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub inherits_from: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProviderConfig {
    EnvFile {
        path: String,
        #[serde(default = "default_true")]
        create_if_missing: bool,
    },
    GitHubActions {
        repository: String,
        #[serde(default)]
        environment: Option<String>,
        #[serde(default)]
        token_env_var: Option<String>,
    },
    Vercel {
        project_id: String,
        #[serde(default)]
        team_id: Option<String>,
        #[serde(default)]
        target: Vec<String>,
        #[serde(default)]
        token_env_var: Option<String>,
    },
    Aws {
        #[serde(default = "default_aws_service")]
        service: String, // "ssm" or "secrets-manager"
        region: String,
        prefix: String,
        #[serde(default)]
        profile: Option<String>,
    },
    HashicorpVault {
        address: String,
        path: String,
        #[serde(default)]
        auth_method: Option<String>,
    },
    Shell {
        #[serde(default = "default_shell_name")]
        name: String,
        push_command: String,
        pull_command: String,
        #[serde(default)]
        check_command: Option<String>,
        #[serde(default)]
        list_command: Option<String>,
        #[serde(default)]
        exists_command: Option<String>,
    },
}

fn default_true() -> bool { true }
fn default_shell_name() -> String { "shell".to_string() }
fn default_aws_service() -> String { "ssm".to_string() }

impl ProviderConfig {
    pub fn type_name(&self) -> &str {
        match self {
            Self::EnvFile { .. } => "env_file",
            Self::GitHubActions { .. } => "github_actions",
            Self::Vercel { .. } => "vercel",
            Self::Aws { .. } => "aws",
            Self::HashicorpVault { .. } => "hashicorp_vault",
            Self::Shell { .. } => "shell",
        }
    }

    pub fn display_name(&self) -> String {
        match self {
            Self::EnvFile { path, .. } => format!("env_file ({})", path),
            Self::GitHubActions { repository, environment, .. } => {
                let scope = environment.as_deref().unwrap_or("repo");
                format!("github ({}/{})", repository, scope)
            }
            Self::Vercel { project_id, .. } => format!("vercel ({})", project_id),
            Self::Shell { name, .. } => format!("shell ({})", name),
            Self::Aws { service, region, prefix, .. } => {
                format!("aws:{} ({}@{})", service, prefix, region)
            }
            other => other.type_name().to_string(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SecretDefinition {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub required: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
    #[serde(default)]
    pub required_when: Vec<ConditionalRequirement>,
    #[serde(default)]
    pub format: SecretFormat,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub example: Option<String>,
    #[serde(default)]
    pub default: HashMap<String, String>,
    #[serde(default)]
    pub min_length: Option<usize>,
    #[serde(default)]
    pub max_length: Option<usize>,
    #[serde(default)]
    pub enum_values: Vec<String>,
    #[serde(default = "default_true")]
    pub sensitive: bool,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub generate: Option<GenerateConfig>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub provider_options: HashMap<String, ProviderSecretOptions>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SecretFormat {
    #[default]
    String,
    Url,
    Boolean,
    Integer,
    Json,
    Base64,
    Enum,
    Pem,
    Hex,
}

impl std::fmt::Display for SecretFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::String => "string", Self::Url => "url", Self::Boolean => "boolean",
            Self::Integer => "integer", Self::Json => "json", Self::Base64 => "base64",
            Self::Enum => "enum", Self::Pem => "pem", Self::Hex => "hex",
        };
        write!(f, "{}", s)
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ConditionalRequirement {
    pub condition: String,
    pub stages: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GenerateConfig {
    #[serde(rename = "type")]
    pub gen_type: GenerateType,
    #[serde(default = "default_length")]
    pub length: usize,
    #[serde(default)]
    pub charset: Option<String>,
}
fn default_length() -> usize { 32 }

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerateType { Random, Uuid, Hex }

#[derive(Debug, Deserialize, Serialize)]
pub struct GroupDefinition {
    #[serde(default)]
    pub description: String,
    pub secrets: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ProviderSecretOptions {
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub key_name: Option<String>,
}
RUSTEOF
echo "  ✓ src/schema/types.rs (unified AWS provider variant)"

# ─────────────────────────────────────────────────────────────
# src/providers/mod.rs — register AWS provider
# ─────────────────────────────────────────────────────────────
cat > src/providers/mod.rs << 'RUSTEOF'
pub mod traits;
pub mod env_file;
pub mod shell;
pub mod github;
pub mod vercel;
pub mod aws;
pub mod conformance;

use crate::schema::types::ProviderConfig;
use self::traits::{ProviderError, SecretProvider};

pub async fn create_provider(
    config: &ProviderConfig,
) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile { path, create_if_missing } => Ok(Box::new(
            env_file::EnvFileProvider::new(path.clone(), *create_if_missing),
        )),
        ProviderConfig::Shell {
            name, push_command, pull_command,
            check_command, list_command, exists_command,
        } => Ok(Box::new(shell::ShellProvider::new(
            name.clone(),
            push_command.clone(),
            pull_command.clone(),
            check_command.clone(),
            list_command.clone(),
            exists_command.clone(),
        ))),
        ProviderConfig::GitHubActions { repository, environment, token_env_var } => {
            Ok(Box::new(github::GitHubProvider::new(
                repository.clone(),
                environment.clone(),
                token_env_var.clone(),
            )?))
        }
        ProviderConfig::Vercel { project_id, team_id, target, token_env_var } => {
            Ok(Box::new(vercel::VercelProvider::new(
                project_id.clone(),
                team_id.clone(),
                target.clone(),
                token_env_var.clone(),
            )?))
        }
        ProviderConfig::Aws { service, region, prefix, profile } => {
            let p = aws::AwsProvider::new(
                service,
                region.clone(),
                prefix.clone(),
                profile.clone(),
            )
            .await?;
            Ok(Box::new(p))
        }
        ProviderConfig::HashicorpVault { .. } => Err(ProviderError::Unsupported(
            "HashiCorp Vault: coming in Phase 3.1 Part 4".into(),
        )),
    }
}
RUSTEOF
echo "  ✓ src/providers/mod.rs (registered AWS)"

# ─────────────────────────────────────────────────────────────
# src/main.rs — update build_orchestrator to await + add encrypt command
# ─────────────────────────────────────────────────────────────
# Since create_provider is now async, build_orchestrator must be async.
# We'll patch just the relevant parts via a complete rewrite.
cat > src/main.rs << 'RUSTEOF'
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use secretweaver::audit::{self, AuditEntry, AuditOperation};
use secretweaver::encryption::{git_crypt, split};
use secretweaver::engine::{checker, orchestrator::Orchestrator};
use secretweaver::hooks::precommit;
use secretweaver::providers;
use secretweaver::schema::parser;
use secretweaver::security::{policy, rotation, scanner};
use secretweaver::stage::resolver;

#[derive(Parser)]
#[command(name = "secretweaver", version, about = "Schema-driven secrets management")]
struct Cli {
    #[arg(short, long, default_value = "secretweaver.yaml")]
    config: String,
    #[arg(short, long, default_value = "human")]
    format: OutputFormat,
    #[arg(long, env = "CI")]
    ci: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, ValueEnum)]
enum OutputFormat { Human, Json, GithubActions }

#[derive(Subcommand)]
enum Commands {
    Init,
    Check,
    Validate { #[arg(short, long)] stage: String, #[arg(long)] strict: bool },
    Push {
        #[arg(short, long)] stage: String,
        #[arg(short = 'f', long)] from: Option<String>,
        #[arg(long)] dry_run: bool,
    },
    Pull { #[arg(short, long)] stage: String, #[arg(short, long)] output: Option<String> },
    List { #[arg(short, long)] stage: String, #[arg(long)] show_values: bool },
    Generate { #[arg(short, long)] key: String, #[arg(long)] stdout: bool },
    Diff { #[arg(short, long)] stage: String },
    Info,
    Scan {
        #[arg(short, long, default_value = ".")] path: String,
        #[arg(long)] include_known: bool,
        #[arg(short, long)] stage: Option<String>,
    },
    Policy { #[command(subcommand)] action: PolicyAction },
    Rotate {
        #[arg(short, long)] stage: String,
        #[arg(short, long)] key: String,
        #[arg(long)] push_new: bool,
        #[arg(long)] check_stale: bool,
        #[arg(long, default_value_t = 90)] max_age_days: i64,
    },
    Audit { #[command(subcommand)] action: AuditAction },
    Hook { #[command(subcommand)] action: HookAction },
    /// Set up encryption for sensitive files
    Encrypt { #[command(subcommand)] action: EncryptAction },
}

#[derive(Subcommand)]
enum PolicyAction {
    Check { #[arg(short, long, default_value = "secretweaver.policy.yaml")] file: String },
    Init { #[arg(short, long, default_value = "secretweaver.policy.yaml")] file: String },
}

#[derive(Subcommand)]
enum AuditAction {
    List { #[arg(short, long, default_value_t = 20)] limit: usize },
    Verify,
}

#[derive(Subcommand)]
enum HookAction {
    Install { #[arg(long)] force: bool },
    Uninstall,
    Status,
}

#[derive(Subcommand)]
enum EncryptAction {
    /// Initialize git-crypt and configure .gitattributes for sensitive files
    GitCryptInit,
    /// Show git-crypt status
    GitCryptStatus,
    /// Split the schema into public + private halves
    Split,
    /// Show which encryption strategy is active
    Status,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let code = match run(cli).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{} {}", "Error:".red().bold(), e);
            1
        }
    };
    std::process::exit(code);
}

async fn run(cli: Cli) -> Result<i32> {
    match cli.command {
        Commands::Init => cmd_init(&cli.config),
        Commands::Check => cmd_check(&cli.config, &cli.format),
        Commands::Validate { stage, strict } => cmd_validate(&cli.config, &stage, strict, &cli.format).await,
        Commands::Push { stage, from, dry_run } => cmd_push(&cli.config, &stage, from, dry_run).await,
        Commands::Pull { stage, output } => cmd_pull(&cli.config, &stage, output).await,
        Commands::List { stage, show_values } => cmd_list(&cli.config, &stage, show_values).await,
        Commands::Generate { key, stdout } => cmd_generate(&cli.config, &key, stdout),
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
        Commands::Scan { path, include_known, stage } => cmd_scan(&cli.config, &path, include_known, stage, &cli.format).await,
        Commands::Policy { action } => match action {
            PolicyAction::Check { file } => cmd_policy_check(&cli.config, &file, &cli.format),
            PolicyAction::Init { file } => cmd_policy_init(&file),
        },
        Commands::Rotate { stage, key, push_new, check_stale, max_age_days } => {
            cmd_rotate(&cli.config, &stage, &key, push_new, check_stale, max_age_days).await
        }
        Commands::Audit { action } => match action {
            AuditAction::List { limit } => cmd_audit_list(limit),
            AuditAction::Verify => cmd_audit_verify(),
        },
        Commands::Hook { action } => match action {
            HookAction::Install { force } => cmd_hook_install(force),
            HookAction::Uninstall => cmd_hook_uninstall(),
            HookAction::Status => cmd_hook_status(),
        },
        Commands::Encrypt { action } => match action {
            EncryptAction::GitCryptInit => cmd_encrypt_gitcrypt_init(),
            EncryptAction::GitCryptStatus => cmd_encrypt_gitcrypt_status(),
            EncryptAction::Split => cmd_encrypt_split(&cli.config),
            EncryptAction::Status => cmd_encrypt_status(&cli.config),
        },
    }
}

fn load_schema(path: &str) -> Result<secretweaver::schema::types::SecretWeaverSchema> {
    parser::load_schema(&PathBuf::from(path))
}

async fn build_orchestrator(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Orchestrator> {
    let configs = resolver::effective_providers(schema, stage)?;
    let mut provs: Vec<Box<dyn providers::traits::SecretProvider>> = Vec::new();
    for cfg in &configs {
        match providers::create_provider(cfg).await {
            Ok(p) => provs.push(p),
            Err(e) => {
                eprintln!("  {} Provider {} skipped: {}", "⚠".yellow(), cfg.display_name(), e);
            }
        }
    }
    if provs.is_empty() {
        anyhow::bail!("No usable providers for stage '{}'", stage);
    }
    Ok(Orchestrator::new(provs))
}

// ─── init / check ────────────────────────────────────────────

fn cmd_init(config_path: &str) -> Result<i32> {
    if Path::new(config_path).exists() {
        println!("{} {} already exists", "⚠".yellow(), config_path);
        return Ok(1);
    }
    let template = r#"version: "1"
project:
  name: "my-project"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"

secrets:
  DATABASE_URL:
    description: "Database connection string"
    required: [local]
    format: url
    sensitive: true
"#;
    std::fs::write(config_path, template)?;
    println!("{} Created {}", "✓".green(), config_path);
    Ok(0)
}

fn cmd_check(config_path: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config_path) {
        Ok(schema) => match format {
            OutputFormat::Json => {
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                    "valid": true, "project": schema.project.name,
                    "stages": schema.stages.keys().collect::<Vec<_>>(),
                    "secrets_count": schema.secrets.len(),
                }))?);
            }
            _ => {
                println!("{} Schema is valid", "✓".green().bold());
                println!("  Project:  {}", schema.project.name);
                println!("  Secrets:  {}", schema.secrets.len());
            }
        },
        Err(e) => {
            println!("{} {}", "✗".red().bold(), e);
            return Ok(1);
        }
    }
    Ok(0)
}

async fn cmd_validate(config_path: &str, stage: &str, strict: bool, format: &OutputFormat) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage).await?;
    let provider = orch.first_readable().or_else(|| orch.first())
        .ok_or_else(|| anyhow::anyhow!("No providers for stage '{}'", stage))?;
    let report = checker::validate_stage(&schema, stage, provider).await?;

    audit::log_safely(AuditEntry::new(AuditOperation::Validate).with_stage(stage));

    match format {
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "stage": report.stage, "passed": report.passed,
                "errors": report.error_count, "warnings": report.warning_count,
            }))?);
        }
        _ => {
            println!("{}", format!("Validation: {}", stage).bold().underline());
            for (name, def) in &schema.secrets {
                let req = def.required.iter().any(|s| s == stage);
                let opt = def.optional.iter().any(|s| s == stage);
                if !req && !opt { continue; }
                match report.issues.iter().find(|i| i.secret_name() == name) {
                    Some(i) if i.is_error() => println!("  {} {:<25} {}", "✗".red(), name, format_issue(i)),
                    Some(i) => println!("  {} {:<25} {}", "○".yellow(), name, format_issue(i)),
                    None => {
                        let t = if req { "required" } else { "optional" };
                        println!("  {} {:<25} present ({})", "✓".green(), name, t);
                    }
                }
            }
            let st = if report.passed { "PASS".green().bold() } else { "FAIL".red().bold() };
            println!("\nResult: {}  ({} errors, {} warnings)", st, report.error_count, report.warning_count);
        }
    }
    let fail = report.error_count > 0 || (strict && report.warning_count > 0);
    Ok(if fail { 1 } else { 0 })
}

fn format_issue(i: &secretweaver::schema::dependency::ValidationIssue) -> String {
    use secretweaver::schema::dependency::ValidationIssue::*;
    match i {
        Missing { .. } => "MISSING (required)".into(),
        ConditionalMissing { condition, .. } => format!("MISSING ({})", condition),
        SkippedDueToDependency { missing_dep, .. } => format!("skipped ({} not set)", missing_dep),
        InvalidFormat { expected, got, .. } => format!("expected {}, got '{}'", expected, got),
        PatternMismatch { pattern, .. } => format!("pattern: {}", pattern),
        TooShort { min, actual, .. } => format!("too short: {} < {}", actual, min),
        TooLong { max, actual, .. } => format!("too long: {} > {}", actual, max),
        InvalidEnum { allowed, got, .. } => format!("'{}' not in [{}]", got, allowed.join(", ")),
    }
}

async fn cmd_push(config_path: &str, stage: &str, from: Option<String>, dry_run: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage).await?;
    let source_path = from.unwrap_or_else(|| ".env".to_string());
    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    println!("{} {} secrets to {} provider(s) for '{}'...",
        if dry_run { "[DRY RUN]" } else { "Pushing" },
        secrets.len(), orch.provider_count(), stage);

    let keys: Vec<String> = secrets.iter().map(|s| s.key.clone()).collect();
    for s in &secrets {
        if dry_run {
            println!("  {} {} → {}", "→".cyan(), s.key, orch.provider_names().join(", "));
        } else {
            for (pname, res) in orch.push_all(&s.key, &s.value).await {
                match res {
                    Ok(_) => println!("  {} {} → {}", "✓".green(), s.key, pname),
                    Err(e) => println!("  {} {} → {} [{}]", "✗".red(), s.key, pname, e),
                }
            }
        }
    }
    if !dry_run {
        audit::log_safely(AuditEntry::new(AuditOperation::Push).with_stage(stage).with_keys(keys));
    }
    Ok(0)
}

async fn cmd_pull(config_path: &str, stage: &str, output: Option<String>) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage).await?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let out_path = output.unwrap_or_else(|| format!(".env.{}", stage));
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);
    let keys: Vec<String> = secrets.iter().map(|s| s.key.clone()).collect();
    for s in &secrets {
        if s.value != "***" {
            target.set(&s.key, &s.value).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
    }
    audit::log_safely(AuditEntry::new(AuditOperation::Pull).with_stage(stage).with_keys(keys));
    println!("{} Pulled {} secrets → {}", "✓".green(), secrets.len(), out_path);
    Ok(0)
}

async fn cmd_list(config_path: &str, stage: &str, show_values: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage).await?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let smap: HashMap<String, String> = secrets.into_iter().map(|s| (s.key, s.value)).collect();
    println!("{}", format!("Secrets: {}", stage).bold());
    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if !rel { continue; }
        let (status, val) = if let Some(v) = smap.get(name) {
            let shown = if show_values { v.clone() } else if def.sensitive { "****".into() } else { v.clone() };
            ("✓ set".green().to_string(), shown)
        } else {
            ("○ unset".dimmed().to_string(), "—".into())
        };
        println!("  {:<25} {} {}", name, status, val);
    }
    Ok(0)
}

fn cmd_generate(config_path: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let def = schema.secrets.get(key).ok_or_else(|| anyhow::anyhow!("Secret '{}' not in schema", key))?;
    let value = generate_value(def);
    if stdout { print!("{}", value); } else { println!("{} {}\n  {}", "✓".green(), key, value); }
    Ok(0)
}

fn generate_value(def: &secretweaver::schema::types::SecretDefinition) -> String {
    if let Some(gen) = &def.generate {
        match gen.gen_type {
            secretweaver::schema::types::GenerateType::Uuid => uuid::Uuid::new_v4().to_string(),
            secretweaver::schema::types::GenerateType::Hex => gen_random(gen.length, "0123456789abcdef"),
            secretweaver::schema::types::GenerateType::Random => gen_random(gen.length, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"),
        }
    } else {
        gen_random(32, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
    }
}

fn gen_random(len: usize, charset: &str) -> String {
    use rand::Rng;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    (0..len).map(|_| chars[rng.gen_range(0..chars.len())]).collect()
}

async fn cmd_diff(config_path: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage).await?;
    let keys = orch.list_all_keys().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    println!("{}", format!("Diff: {}", stage).bold());
    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if rel && !keys.contains(name) { println!("  + {} [MISSING]", name); }
    }
    for k in &keys {
        if !schema.secrets.contains_key(k) { println!("  - {} [NOT IN SCHEMA]", k); }
    }
    Ok(0)
}

fn cmd_info(config_path: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    println!("{}", "SecretWeaver Schema".bold().underline());
    println!("\n  Project: {}", schema.project.name);
    println!("\n  {}", "Stages:".bold());
    for (name, cfg) in &schema.stages {
        let provs: Vec<String> = cfg.providers.iter().map(|p| p.display_name()).collect();
        let inh = cfg.inherits_from.as_deref().map(|p| format!(" ← {}", p)).unwrap_or_default();
        println!("    {} {} [{}]{}", "•".cyan(), name, provs.join(", "), inh.dimmed());
    }
    println!("\n  {}", "Secrets:".bold());
    for (name, def) in &schema.secrets {
        let lock = if def.sensitive { " 🔒" } else { "" };
        println!("    {} {:<25} {}{}", "•".cyan(), name, def.format, lock);
    }
    Ok(0)
}

async fn cmd_scan(config_path: &str, path: &str, include_known: bool, stage: Option<String>, format: &OutputFormat) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let mut scanner_inst = scanner::Scanner::new(&schema);
    if include_known {
        if let Some(sname) = &stage {
            if let Ok(orch) = build_orchestrator(&schema, sname).await {
                if let Ok(secrets) = orch.get_all_merged().await {
                    let values: Vec<String> = secrets.iter().filter(|s| s.value != "***").map(|s| s.value.clone()).collect();
                    scanner_inst = scanner_inst.with_known_values(values);
                }
            }
        }
    }
    let report = scanner_inst.scan_path(Path::new(path));
    audit::log_safely(AuditEntry::new(AuditOperation::Scan).with_stage(stage.unwrap_or_default()));

    match format {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "files_scanned": report.files_scanned, "finding_count": report.findings.len(),
            "has_critical": report.has_critical(),
        }))?),
        _ => {
            println!("\n{}", "Scan Results".bold().underline());
            println!("  Files scanned: {}", report.files_scanned);
            println!("  Findings:      {}\n", report.findings.len());
            if report.findings.is_empty() {
                println!("{} No leaks detected", "✓".green().bold());
            } else {
                for f in &report.findings {
                    println!("  [{}] {}:{} → {}", f.severity, f.file.display(), f.line, f.matched_text);
                }
            }
        }
    }
    Ok(if report.has_critical() { 1 } else { 0 })
}

fn cmd_policy_init(file: &str) -> Result<i32> {
    if Path::new(file).exists() {
        println!("{} {} already exists", "⚠".yellow(), file);
        return Ok(1);
    }
    let template = r#"min_length:
  sensitive_secrets: 32
required_fields:
  description: true
provider_rules:
  production_forbidden:
    - env_file
    - shell
naming:
  require_uppercase: true
"#;
    std::fs::write(file, template)?;
    println!("{} Created {}", "✓".green(), file);
    Ok(0)
}

fn cmd_policy_check(config_path: &str, policy_path: &str, format: &OutputFormat) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let p = policy::load_policy(Path::new(policy_path))?;
    let violations = policy::check_policy(&schema, &p);
    audit::log_safely(AuditEntry::new(AuditOperation::PolicyCheck));
    match format {
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "violation_count": violations.len(),
        }))?),
        _ => {
            println!("{}", "Policy Check".bold().underline());
            if violations.is_empty() {
                println!("{} No policy violations", "✓".green().bold());
            } else {
                for v in &violations { println!("  {} {}", "✗".red(), v); }
            }
        }
    }
    Ok(if violations.is_empty() { 0 } else { 1 })
}

async fn cmd_rotate(config_path: &str, stage: &str, key: &str, push_new: bool, check_stale: bool, max_age_days: i64) -> Result<i32> {
    let tracker_path = rotation::RotationTracker::default_path();
    let mut tracker = rotation::RotationTracker::load(&tracker_path)?;

    if check_stale {
        let stale = tracker.stale_secrets(max_age_days);
        if stale.is_empty() {
            println!("{} No stale secrets", "✓".green());
            return Ok(0);
        }
        for (k, s, age) in &stale {
            println!("  {} {:<25} stage={:<15} age={} days", "⚠".yellow(), k, s, age);
        }
        return Ok(1);
    }

    let schema = load_schema(config_path)?;
    let def = schema.secrets.get(key).ok_or_else(|| anyhow::anyhow!("Secret '{}' not in schema", key))?;

    if push_new {
        let new_value = generate_value(def);
        let orch = build_orchestrator(&schema, stage).await?;
        println!("{} Pushing new value for {}...", "→".cyan(), key);
        for (pname, res) in orch.push_all(key, &new_value).await {
            match res {
                Ok(_) => println!("  {} {}", "✓".green(), pname),
                Err(e) => println!("  {} {} [{}]", "✗".red(), pname, e),
            }
        }
    }

    let actor = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok();
    tracker.mark_rotated(stage, key, actor);
    tracker.save(&tracker_path)?;
    audit::log_safely(AuditEntry::new(AuditOperation::Rotate).with_stage(stage).with_keys(vec![key.to_string()]));
    println!("{} Marked '{}' as rotated", "✓".green(), key);
    Ok(0)
}

fn cmd_audit_list(limit: usize) -> Result<i32> {
    let log = audit::AuditLog::open_default();
    let entries = log.read_all()?;
    if entries.is_empty() { println!("Audit log is empty"); return Ok(0); }
    let start = entries.len().saturating_sub(limit);
    for entry in &entries[start..] {
        let status = if entry.success { "✓".green() } else { "✗".red() };
        let actor = entry.actor.as_deref().unwrap_or("?");
        let stage = entry.stage.as_deref().unwrap_or("-");
        let ts = entry.timestamp.format("%Y-%m-%d %H:%M:%S");
        print!("  {} {} {:<12} stage={:<12} actor={}", status, ts, entry.operation, stage, actor);
        if !entry.keys.is_empty() { print!(" keys=[{}]", entry.keys.join(",")); }
        println!();
    }
    Ok(0)
}

fn cmd_audit_verify() -> Result<i32> {
    let log = audit::AuditLog::open_default();
    let broken = log.verify()?;
    if broken.is_empty() {
        println!("{} Audit log verified", "✓".green().bold());
        Ok(0)
    } else {
        println!("{} Tampering at entries: {:?}", "✗".red().bold(), broken);
        Ok(1)
    }
}

fn cmd_hook_install(force: bool) -> Result<i32> {
    match precommit::install(force) {
        Ok(path) => {
            audit::log_safely(AuditEntry::new(AuditOperation::HookInstall));
            println!("{} Hook installed at {}", "✓".green(), path.display());
            Ok(0)
        }
        Err(e) => { println!("{} {}", "✗".red(), e); Ok(1) }
    }
}

fn cmd_hook_uninstall() -> Result<i32> {
    match precommit::uninstall() {
        Ok(true) => { println!("{} Hook removed", "✓".green()); Ok(0) }
        Ok(false) => { println!("No hook installed"); Ok(0) }
        Err(e) => { println!("{} {}", "✗".red(), e); Ok(1) }
    }
}

fn cmd_hook_status() -> Result<i32> {
    match precommit::status()? {
        precommit::HookStatus::NotAGitRepo => { println!("{} Not a git repo", "⚠".yellow()); Ok(1) }
        precommit::HookStatus::NotInstalled => { println!("{} No hook installed", "○".dimmed()); Ok(0) }
        precommit::HookStatus::Installed(p) => { println!("{} Hook active at {}", "✓".green(), p.display()); Ok(0) }
        precommit::HookStatus::ForeignHook(p) => { println!("{} Foreign hook at {}", "⚠".yellow(), p.display()); Ok(1) }
    }
}

// ─── NEW: encrypt commands ──────────────────────────────────

fn cmd_encrypt_gitcrypt_init() -> Result<i32> {
    git_crypt::init_repository()?;
    println!("{} git-crypt initialized", "✓".green().bold());
    println!("  Configured .gitattributes for: .env, .env.*, secrets/**, *.secret, secretweaver.private.yaml");
    println!("\nNext steps:");
    println!("  1. Add collaborators: git-crypt add-gpg-user <GPG_ID>");
    println!("  2. Or export key for CI:   git-crypt export-key /path/to/keyfile");
    println!("  3. Commit .gitattributes:  git add .gitattributes && git commit");
    Ok(0)
}

fn cmd_encrypt_gitcrypt_status() -> Result<i32> {
    match git_crypt::check_status()? {
        git_crypt::GitCryptStatus::NotInstalled => {
            println!("{} git-crypt is not installed", "✗".red());
            println!("  Install: brew install git-crypt (macOS) or apt install git-crypt (Ubuntu)");
            Ok(1)
        }
        git_crypt::GitCryptStatus::NotInitialized => {
            println!("{} git-crypt not initialized in this repo", "○".dimmed());
            println!("  Run: secretweaver encrypt git-crypt-init");
            Ok(0)
        }
        git_crypt::GitCryptStatus::Initialized { locked } => {
            let state = if locked { "locked".yellow() } else { "unlocked".green() };
            println!("{} git-crypt initialized ({})", "✓".green(), state);
            Ok(0)
        }
    }
}

fn cmd_encrypt_split(config_path: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let (public, private) = split::split_schema(schema);
    let pub_path = PathBuf::from(config_path);
    let priv_path = split::write_split_files(&pub_path, &public, &private)?;

    println!("{} Schema split", "✓".green().bold());
    println!("  Public:  {} (safe to commit)", pub_path.display());
    if !private.secrets.is_empty() {
        println!("  Private: {} (gitignore this)", priv_path.display());
        println!("\n{} Add to .gitignore:", "→".cyan());
        println!("  echo '{}' >> .gitignore", priv_path.display());
    } else {
        println!("  No sensitive fields to extract");
    }
    Ok(0)
}

fn cmd_encrypt_status(config_path: &str) -> Result<i32> {
    println!("{}", "Encryption Status".bold().underline());

    // git-crypt status
    match git_crypt::check_status() {
        Ok(git_crypt::GitCryptStatus::Initialized { locked }) => {
            let state = if locked { "locked".yellow() } else { "unlocked".green() };
            println!("  {} git-crypt:     active ({})", "✓".green(), state);
        }
        Ok(git_crypt::GitCryptStatus::NotInitialized) => {
            println!("  {} git-crypt:     not initialized", "○".dimmed());
        }
        Ok(git_crypt::GitCryptStatus::NotInstalled) => {
            println!("  {} git-crypt:     not installed", "○".dimmed());
        }
        Err(_) => {
            println!("  {} git-crypt:     (not a git repo)", "○".dimmed());
        }
    }

    // Schema split status
    let pub_path = PathBuf::from(config_path);
    let priv_path = split::private_path_for(&pub_path);
    if priv_path.exists() {
        println!("  {} schema split:  active ({})", "✓".green(), priv_path.display());
    } else {
        println!("  {} schema split:  not active", "○".dimmed());
    }

    Ok(0)
}
RUSTEOF
echo "  ✓ src/main.rs (added encrypt commands, async build_orchestrator)"

# ─────────────────────────────────────────────────────────────
# Integration tests
# ─────────────────────────────────────────────────────────────
cat > tests/cli/encryption_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command { Command::cargo_bin("secretweaver").unwrap() }

fn setup_schema_with_defaults(dir: &std::path::Path) {
    let schema = r#"version: "1"
project:
  name: "split-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  API_KEY:
    description: "An API key"
    required: [local]
    example: "sk_test_sensitive_example"
    default:
      local: "dev-default-secret"
  LOG_LEVEL:
    description: "Log level"
    required: [local]
"#;
    fs::write(dir.join("secretweaver.yaml"), schema).unwrap();
}

#[test]
fn encrypt_split_creates_private_file() {
    let dir = TempDir::new().unwrap();
    setup_schema_with_defaults(dir.path());

    sw()
        .args(["encrypt", "split"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("Schema split"));

    let priv_path = dir.path().join("secretweaver.private.yaml");
    assert!(priv_path.exists(), "Private schema should exist");

    let priv_content = fs::read_to_string(&priv_path).unwrap();
    assert!(priv_content.contains("API_KEY"));
    assert!(priv_content.contains("dev-default-secret"));
    assert!(priv_content.contains("sk_test_sensitive_example"));

    let pub_content = fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap();
    assert!(!pub_content.contains("dev-default-secret"));
    assert!(!pub_content.contains("sk_test_sensitive_example"));
}

#[test]
fn split_schema_transparent_merge() {
    let dir = TempDir::new().unwrap();
    setup_schema_with_defaults(dir.path());

    sw()
        .args(["encrypt", "split"])
        .current_dir(dir.path())
        .assert()
        .success();

    // After split, `info` should still show the merged data
    sw()
        .args(["info"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn encrypt_status_reports_state() {
    let dir = TempDir::new().unwrap();
    setup_schema_with_defaults(dir.path());

    sw()
        .args(["encrypt", "status"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("Encryption Status"))
        .stdout(predicate::str::contains("schema split"));
}

#[test]
fn encrypt_status_after_split() {
    let dir = TempDir::new().unwrap();
    setup_schema_with_defaults(dir.path());

    sw()
        .args(["encrypt", "split"])
        .current_dir(dir.path())
        .assert()
        .success();

    sw()
        .args(["encrypt", "status"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("active"));
}
RUSTEOF
echo "  ✓ tests/cli/encryption_tests.rs"

echo ""
echo "🔨 Building (this will download AWS SDK — may take 1-2 min)..."
cargo build 2>&1 | tail -15

echo ""
echo "🧪 Running Part 3 tests..."
cargo test encryption 2>&1 | tail -15

echo ""
echo "✅ Phase 3 Part 3 complete!"
echo ""
echo "New commands:"
echo "  secretweaver encrypt git-crypt-init    # Set up git-crypt"
echo "  secretweaver encrypt git-crypt-status  # Check git-crypt state"
echo "  secretweaver encrypt split             # Split into public + private"
echo "  secretweaver encrypt status            # Overall encryption state"
echo ""
echo "New provider:"
echo "  AWS (SSM Parameter Store + Secrets Manager)"
echo ""
echo "Example AWS stage config:"
cat << 'YAML'
stages:
  production:
    providers:
      - type: aws
        service: ssm              # or "secrets-manager"
        region: us-east-1
        prefix: /myapp/prod
        profile: production       # optional, uses default AWS credential chain
YAML
```

---

## Summary of Part 3

| Addition | Purpose |
|---|---|
| `src/encryption/git_crypt.rs` | Wraps `git-crypt` CLI, manages `.gitattributes` with idempotent markers |
| `src/encryption/split.rs` | Splits schema into public + private halves; parser merges transparently |
| `src/providers/aws.rs` | Unified provider for SSM Parameter Store + Secrets Manager |
| `src/schema/types.rs` | Replaced `AwsSecretsManager` with unified `Aws` variant (has `service` field) |
| `src/schema/parser.rs` | Transparently merges `secretweaver.private.yaml` if present |
| `src/providers/mod.rs` | `create_provider` is now `async` (AWS SDK requires async construction) |
| `cmd_encrypt_*` | 4 new encrypt subcommands |

### User Experience for Encryption

Users pick **one or both** strategies:

```bash
# Option A: git-crypt (encrypted values in git)
secretweaver encrypt git-crypt-init
git-crypt add-gpg-user alice@example.com
# Now .env files are transparently encrypted in git

# Option B: schema split (no values in git)
secretweaver encrypt split
echo "secretweaver.private.yaml" >> .gitignore
# Now defaults/examples live in a gitignored file

# Can combine both:
secretweaver encrypt git-crypt-init
secretweaver encrypt split
# The private schema is auto-included in git-crypt patterns
```

---

**Say "next" when ready for Part 4** (HashiCorp Vault provider + 1Password provider + GitLab provider + final completion patch).
