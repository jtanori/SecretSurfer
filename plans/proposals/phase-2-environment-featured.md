Here is what the phase 2 of the development should comprise, please create a plan to update the issues and milestones as needed in order to get all this in phase two, obviously a lot of work has already been completed but we will have to superseded by what the proposed solution says. Let's evaluate first, then layout a solid plan and then update:



```
# Phase 2: Environment Featured

This script adds the Shell provider, GitHub Actions provider, Vercel provider, stage inheritance, and multi-provider orchestration. Run it from inside your `secretweaver/` directory.

> **New system dependency**: `libsodium` (for GitHub secret encryption)
> - macOS: `brew install libsodium`
> - Ubuntu: `sudo apt install libsodium-dev`
> - Fedora: `sudo dnf install libsodium-devel`

```bash
#!/bin/bash
set -euo pipefail

echo "🔐 SecretWeaver Phase 2: Environment Featured"
echo "   Adding: Shell, GitHub, Vercel providers"
echo "   Adding: Stage inheritance, multi-provider orchestration"
echo ""

# Check libsodium
if ! pkg-config --exists libsodium 2>/dev/null; then
    echo "⚠  libsodium not found. Install it first:"
    echo "   macOS:  brew install libsodium"
    echo "   Ubuntu: sudo apt install libsodium-dev"
    echo ""
    read -p "Continue anyway? (y/N) " -n 1 -r
    echo
    [[ $REPLY =~ ^[Yy]$ ]] || exit 1
fi

mkdir -p src/stage

# ─────────────────────────────────────────────────────────────
# Cargo.toml (replace)
# ─────────────────────────────────────────────────────────────
cat > Cargo.toml << 'EOF'
[package]
name = "secretweaver"
version = "0.2.0"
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

[dev-dependencies]
tempfile = "3"
assert_cmd = "2"
predicates = "3"
tokio-test = "0.4"
EOF
echo "  ✓ Cargo.toml"

# ─────────────────────────────────────────────────────────────
# src/lib.rs
# ─────────────────────────────────────────────────────────────
cat > src/lib.rs << 'EOF'
pub mod schema;
pub mod providers;
pub mod engine;
pub mod stage;
EOF
echo "  ✓ src/lib.rs"

# ─────────────────────────────────────────────────────────────
# src/schema/types.rs (replace — adds Vercel, Vault, enhanced Shell)
# ─────────────────────────────────────────────────────────────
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
    AwsSecretsManager {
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

impl ProviderConfig {
    pub fn type_name(&self) -> &str {
        match self {
            Self::EnvFile { .. } => "env_file",
            Self::GitHubActions { .. } => "github_actions",
            Self::Vercel { .. } => "vercel",
            Self::AwsSecretsManager { .. } => "aws_secrets_manager",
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
echo "  ✓ src/schema/types.rs"

# ─────────────────────────────────────────────────────────────
# src/providers/traits.rs (replace — adds ProviderCapabilities)
# ─────────────────────────────────────────────────────────────
cat > src/providers/traits.rs << 'RUSTEOF'
use async_trait::async_trait;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct SecretValue {
    pub key: String,
    pub value: String,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WriteResult { Created, Updated, Unchanged }

#[derive(Debug, Clone, PartialEq)]
pub enum DeleteResult { Deleted, NotFound }

#[derive(Debug, Clone)]
pub struct ProviderCapabilities {
    pub can_read_values: bool,
    pub can_list_keys: bool,
    pub can_delete: bool,
    pub supports_scoping: bool,
}

impl Default for ProviderCapabilities {
    fn default() -> Self {
        Self {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("Authentication failed: {0}")]
    Auth(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Operation not supported: {0}")]
    Unsupported(String),
    #[error("Validation failed: {0}")]
    Validation(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

#[async_trait]
pub trait SecretProvider: Send + Sync {
    fn name(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    async fn health_check(&self) -> Result<(), ProviderError>;
    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError>;
    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError>;
    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError>;
    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError>;
    async fn exists(&self, key: &str) -> Result<bool, ProviderError>;
    async fn list_keys(&self) -> Result<Vec<String>, ProviderError>;

    async fn set_many(
        &self,
        secrets: &[(&str, &str)],
    ) -> Result<Vec<(String, WriteResult)>, ProviderError> {
        let mut results = Vec::with_capacity(secrets.len());
        for (k, v) in secrets {
            results.push((k.to_string(), self.set(k, v).await?));
        }
        Ok(results)
    }
}
RUSTEOF
echo "  ✓ src/providers/traits.rs"

# ─────────────────────────────────────────────────────────────
# src/providers/shell.rs (NEW)
# ─────────────────────────────────────────────────────────────
cat > src/providers/shell.rs << 'RUSTEOF'
use async_trait::async_trait;
use std::collections::HashMap;
use tokio::process::Command;

use super::traits::*;

pub struct ShellProvider {
    display_name: String,
    push_command: String,
    pull_command: String,
    check_command: Option<String>,
    list_command: Option<String>,
    exists_command: Option<String>,
}

impl ShellProvider {
    pub fn new(
        name: String,
        push_command: String,
        pull_command: String,
        check_command: Option<String>,
        list_command: Option<String>,
        exists_command: Option<String>,
    ) -> Self {
        Self {
            display_name: name,
            push_command,
            pull_command,
            check_command,
            list_command,
            exists_command,
        }
    }

    fn render(&self, template: &str, key: Option<&str>, value: Option<&str>) -> String {
        let mut cmd = template.to_string();
        if let Some(k) = key {
            cmd = cmd.replace("{{key}}", k);
        }
        if let Some(v) = value {
            let escaped = v.replace('\'', "'\\''");
            cmd = cmd.replace("{{value}}", &escaped);
        }
        cmd
    }

    async fn exec(&self, command: &str) -> Result<String, ProviderError> {
        let output = Command::new("sh")
            .arg("-c")
            .arg(command)
            .output()
            .await
            .map_err(|e| ProviderError::Other(format!("exec failed: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProviderError::Other(format!(
                "exit {}: {}",
                output.status.code().unwrap_or(-1),
                stderr.trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

#[async_trait]
impl SecretProvider for ShellProvider {
    fn name(&self) -> &str { &self.display_name }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: self.list_command.is_some(),
            can_delete: false,
            supports_scoping: false,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        if let Some(cmd) = &self.check_command {
            let rendered = self.render(cmd, Some("__health__"), None);
            self.exec(&rendered).await?;
        }
        Ok(())
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let cmd = self.render(&self.pull_command, Some(key), None);
        match self.exec(&cmd).await {
            Ok(v) if !v.is_empty() => Ok(Some(SecretValue {
                key: key.to_string(),
                value: v,
                metadata: HashMap::new(),
            })),
            Ok(_) => Ok(None),
            Err(_) => Ok(None),
        }
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.list_keys().await?;
        let mut out = Vec::new();
        for k in keys {
            if let Some(v) = self.get(&k).await? {
                out.push(v);
            }
        }
        Ok(out)
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let cmd = self.render(&self.push_command, Some(key), Some(value));
        self.exec(&cmd).await?;
        Ok(WriteResult::Created)
    }

    async fn delete(&self, _key: &str) -> Result<DeleteResult, ProviderError> {
        Err(ProviderError::Unsupported(
            "Shell provider does not support delete".into(),
        ))
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        if let Some(cmd) = &self.exists_command {
            let rendered = self.render(cmd, Some(key), None);
            let out = self.exec(&rendered).await.unwrap_or_default();
            Ok(out == "true" || out == "1" || out == "yes")
        } else {
            Ok(self.get(key).await?.is_some())
        }
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        match &self.list_command {
            Some(cmd) => {
                let rendered = self.render(cmd, None, None);
                let out = self.exec(&rendered).await?;
                Ok(out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
            }
            None => Err(ProviderError::Unsupported(
                "No list_command configured".into(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shell_set_and_get() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("secrets.txt");
        std::fs::write(&file, "").unwrap();
        let path = file.to_str().unwrap();

        let p = ShellProvider::new(
            "test".into(),
            format!("echo '{{{{key}}}}={{{{value}}}}' >> {}", path),
            format!("grep '^{{{{key}}}}=' {} | head -1 | cut -d= -f2-", path),
            None,
            Some(format!("cut -d= -f1 {}", path)),
            Some(format!("grep -q '^{{{{key}}}}=' {} && echo true || echo false", path)),
        );

        p.set("MY_KEY", "my_value").await.unwrap();
        let v = p.get("MY_KEY").await.unwrap().unwrap();
        assert_eq!(v.value, "my_value");
        assert!(p.exists("MY_KEY").await.unwrap());
        assert!(!p.exists("OTHER").await.unwrap());
    }
}
RUSTEOF
echo "  ✓ src/providers/shell.rs"

# ─────────────────────────────────────────────────────────────
# src/providers/github.rs (NEW)
# ─────────────────────────────────────────────────────────────
cat > src/providers/github.rs << 'RUSTEOF'
use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;

use super::traits::*;

pub struct GitHubProvider {
    client: Client,
    owner: String,
    repo: String,
    environment: Option<String>,
    token: String,
}

impl GitHubProvider {
    pub fn new(
        repository: String,
        environment: Option<String>,
        token_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        sodiumoxide::init()
            .map_err(|_| ProviderError::Other("Failed to init libsodium".into()))?;

        let env_var = token_env_var.as_deref().unwrap_or("GITHUB_TOKEN");
        let token = std::env::var(env_var)
            .map_err(|_| ProviderError::Auth(format!("{} not set", env_var)))?;

        let parts: Vec<&str> = repository.splitn(2, '/').collect();
        if parts.len() != 2 {
            return Err(ProviderError::Validation(
                "repository must be 'owner/repo'".into(),
            ));
        }

        Ok(Self {
            client: Client::builder()
                .user_agent("SecretWeaver/0.2")
                .build()
                .unwrap(),
            owner: parts[0].to_string(),
            repo: parts[1].to_string(),
            environment,
            token,
        })
    }

    fn api_base(&self) -> String {
        match &self.environment {
            Some(env) => format!(
                "https://api.github.com/repos/{}/{}/environments/{}/secrets",
                self.owner, self.repo, env
            ),
            None => format!(
                "https://api.github.com/repos/{}/{}/actions/secrets",
                self.owner, self.repo
            ),
        }
    }

    async fn get_public_key(&self) -> Result<(String, String), ProviderError> {
        #[derive(Deserialize)]
        struct Pk { key_id: String, key: String }

        let url = format!("{}/public-key", self.api_base());
        let pk: Pk = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .json()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok((pk.key_id, pk.key))
    }

    fn encrypt(value: &str, pk_b64: &str) -> Result<String, ProviderError> {
        use base64::Engine;
        use sodiumoxide::crypto::box_::PublicKey;
        use sodiumoxide::crypto::sealedbox;

        let pk_bytes = base64::engine::general_purpose::STANDARD
            .decode(pk_b64)
            .map_err(|e| ProviderError::Other(format!("bad public key: {}", e)))?;
        let pk = PublicKey::from_slice(&pk_bytes)
            .ok_or_else(|| ProviderError::Other("invalid key length".into()))?;

        let ct = sealedbox::seal(value.as_bytes(), &pk);
        Ok(base64::engine::general_purpose::STANDARD.encode(ct))
    }
}

#[async_trait]
impl SecretProvider for GitHubProvider {
    fn name(&self) -> &str { "github_actions" }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: false,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        self.get_public_key().await?;
        Ok(())
    }

    async fn get(&self, _key: &str) -> Result<Option<SecretValue>, ProviderError> {
        Err(ProviderError::Unsupported(
            "GitHub secrets are write-only".into(),
        ))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.list_keys().await?;
        Ok(keys
            .into_iter()
            .map(|k| SecretValue {
                key: k,
                value: "***".into(),
                metadata: HashMap::from([("read_only".into(), "true".into())]),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let (key_id, pk_b64) = self.get_public_key().await?;
        let encrypted = Self::encrypt(value, &pk_b64)?;

        let url = format!("{}/{}", self.api_base(), key);
        let body = serde_json::json!({
            "encrypted_value": encrypted,
            "key_id": key_id,
        });

        let status = self
            .client
            .put(&url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .status();

        match status.as_u16() {
            201 => Ok(WriteResult::Created),
            204 => Ok(WriteResult::Updated),
            s => Err(ProviderError::Other(format!("HTTP {}", s))),
        }
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let url = format!("{}/{}", self.api_base(), key);
        let status = self
            .client
            .delete(&url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .status();

        match status.as_u16() {
            204 => Ok(DeleteResult::Deleted),
            404 => Ok(DeleteResult::NotFound),
            s => Err(ProviderError::Other(format!("HTTP {}", s))),
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.list_keys().await?.iter().any(|k| k == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        #[derive(Deserialize)]
        struct Resp { secrets: Vec<Entry> }
        #[derive(Deserialize)]
        struct Entry { name: String }

        let resp: Resp = self
            .client
            .get(&self.api_base())
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .json()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok(resp.secrets.into_iter().map(|e| e.name).collect())
    }
}
RUSTEOF
echo "  ✓ src/providers/github.rs"

# ─────────────────────────────────────────────────────────────
# src/providers/vercel.rs (NEW)
# ─────────────────────────────────────────────────────────────
cat > src/providers/vercel.rs << 'RUSTEOF'
use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;

use super::traits::*;

pub struct VercelProvider {
    client: Client,
    project_id: String,
    team_id: Option<String>,
    target: Vec<String>,
    token: String,
}

impl VercelProvider {
    pub fn new(
        project_id: String,
        team_id: Option<String>,
        target: Vec<String>,
        token_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        let env_var = token_env_var.as_deref().unwrap_or("VERCEL_TOKEN");
        let token = std::env::var(env_var)
            .map_err(|_| ProviderError::Auth(format!("{} not set", env_var)))?;

        let target = if target.is_empty() {
            vec!["production".into(), "preview".into(), "development".into()]
        } else {
            target
        };

        Ok(Self {
            client: Client::builder()
                .user_agent("SecretWeaver/0.2")
                .build()
                .unwrap(),
            project_id,
            team_id,
            target,
            token,
        })
    }

    fn api_base(&self) -> String {
        format!("https://api.vercel.com/v10/projects/{}/env", self.project_id)
    }

    fn team_query(&self) -> String {
        match &self.team_id {
            Some(t) => format!("?teamId={}", t),
            None => String::new(),
        }
    }

    async fn find_env_id(&self, key: &str) -> Result<Option<String>, ProviderError> {
        #[derive(Deserialize)]
        struct Resp { envs: Vec<EnvEntry> }
        #[derive(Deserialize)]
        struct EnvEntry { id: String, key: String }

        let url = format!("{}{}", self.api_base(), self.team_query());
        let resp: Resp = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .json()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok(resp.envs.into_iter().find(|e| e.key == key).map(|e| e.id))
    }
}

#[async_trait]
impl SecretProvider for VercelProvider {
    fn name(&self) -> &str { "vercel" }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        let url = format!(
            "https://api.vercel.com/v9/projects/{}{}",
            self.project_id,
            self.team_query()
        );
        let status = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .status();

        if status.is_success() {
            Ok(())
        } else {
            Err(ProviderError::Auth(format!("HTTP {}", status)))
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        // Vercel's list endpoint returns decrypted values for plain type
        // For encrypted type, values are not readable via API
        #[derive(Deserialize)]
        struct Resp { envs: Vec<EnvEntry> }
        #[derive(Deserialize)]
        struct EnvEntry {
            key: String,
            #[serde(default)]
            value: Option<String>,
            #[serde(rename = "type")]
            env_type: Option<String>,
        }

        let url = format!("{}{}", self.api_base(), self.team_query());
        let resp: Resp = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .json()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok(resp
            .envs
            .into_iter()
            .find(|e| e.key == key)
            .map(|e| SecretValue {
                key: e.key,
                value: e.value.unwrap_or_else(|| "***".into()),
                metadata: HashMap::from([(
                    "type".into(),
                    e.env_type.unwrap_or_else(|| "encrypted".into()),
                )]),
            }))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        #[derive(Deserialize)]
        struct Resp { envs: Vec<EnvEntry> }
        #[derive(Deserialize)]
        struct EnvEntry {
            key: String,
            #[serde(default)]
            value: Option<String>,
        }

        let url = format!("{}{}", self.api_base(), self.team_query());
        let resp: Resp = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .json()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok(resp
            .envs
            .into_iter()
            .map(|e| SecretValue {
                key: e.key,
                value: e.value.unwrap_or_else(|| "***".into()),
                metadata: HashMap::new(),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        // Delete existing if present (Vercel doesn't support in-place update easily)
        let existing = self.find_env_id(key).await?;
        let is_update = existing.is_some();

        if let Some(id) = existing {
            let url = format!(
                "https://api.vercel.com/v9/projects/{}/env/{}{}",
                self.project_id,
                id,
                self.team_query()
            );
            self.client
                .delete(&url)
                .bearer_auth(&self.token)
                .send()
                .await
                .map_err(|e| ProviderError::Other(e.to_string()))?;
        }

        // Create new
        let body = serde_json::json!({
            "key": key,
            "value": value,
            "type": "encrypted",
            "target": self.target,
        });

        let url = format!("{}{}", self.api_base(), self.team_query());
        let status = self
            .client
            .post(&url)
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?
            .status();

        if status.is_success() || status.as_u16() == 201 {
            Ok(if is_update {
                WriteResult::Updated
            } else {
                WriteResult::Created
            })
        } else {
            Err(ProviderError::Other(format!("HTTP {}", status)))
        }
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        match self.find_env_id(key).await? {
            Some(id) => {
                let url = format!(
                    "https://api.vercel.com/v9/projects/{}/env/{}{}",
                    self.project_id,
                    id,
                    self.team_query()
                );
                self.client
                    .delete(&url)
                    .bearer_auth(&self.token)
                    .send()
                    .await
                    .map_err(|e| ProviderError::Other(e.to_string()))?;
                Ok(DeleteResult::Deleted)
            }
            None => Ok(DeleteResult::NotFound),
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.find_env_id(key).await?.is_some())
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let all = self.get_all().await?;
        Ok(all.into_iter().map(|s| s.key).collect())
    }
}
RUSTEOF
echo "  ✓ src/providers/vercel.rs"

# ─────────────────────────────────────────────────────────────
# src/providers/mod.rs (replace — registry with all providers)
# ─────────────────────────────────────────────────────────────
cat > src/providers/mod.rs << 'RUSTEOF'
pub mod traits;
pub mod env_file;
pub mod shell;
pub mod github;
pub mod vercel;
pub mod conformance;

use crate::schema::types::ProviderConfig;
use self::traits::{ProviderError, SecretProvider};

pub fn create_provider(config: &ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile { path, create_if_missing } => {
            Ok(Box::new(env_file::EnvFileProvider::new(path.clone(), *create_if_missing)))
        }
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
        ProviderConfig::AwsSecretsManager { .. } => Err(ProviderError::Unsupported(
            "AWS Secrets Manager: coming in Phase 2.1".into(),
        )),
        ProviderConfig::HashicorpVault { .. } => Err(ProviderError::Unsupported(
            "HashiCorp Vault: coming in Phase 2.1".into(),
        )),
    }
}
RUSTEOF
echo "  ✓ src/providers/mod.rs"

# ─────────────────────────────────────────────────────────────
# src/stage/mod.rs + resolver.rs (NEW)
# ─────────────────────────────────────────────────────────────
cat > src/stage/mod.rs << 'EOF'
pub mod resolver;
EOF

cat > src/stage/resolver.rs << 'RUSTEOF'
use std::collections::HashSet;
use crate::schema::types::*;

/// Resolve the full inheritance chain for a stage (base → ... → target).
pub fn inheritance_chain(
    schema: &SecretWeaverSchema,
    stage: &str,
) -> anyhow::Result<Vec<String>> {
    let mut chain = Vec::new();
    let mut current = stage.to_string();
    let mut visited = HashSet::new();

    loop {
        if !visited.insert(current.clone()) {
            anyhow::bail!("Circular inheritance: {:?}", chain);
        }
        if !schema.stages.contains_key(&current) {
            anyhow::bail!("Unknown stage '{}' in inheritance chain", current);
        }
        chain.push(current.clone());

        match &schema.stages[&current].inherits_from {
            Some(parent) => current = parent.clone(),
            None => break,
        }
    }

    chain.reverse(); // base first
    Ok(chain)
}

/// Collect all providers for a stage, including inherited ones.
/// Child providers come last (higher priority for pull).
pub fn effective_providers(
    schema: &SecretWeaverSchema,
    stage: &str,
) -> anyhow::Result<Vec<ProviderConfig>> {
    let chain = inheritance_chain(schema, stage)?;
    let mut providers = Vec::new();

    for s in &chain {
        providers.extend(schema.stages[s].providers.clone());
    }

    if providers.is_empty() {
        anyhow::bail!("Stage '{}' has no providers (including inherited)", stage);
    }

    Ok(providers)
}

/// Determine which secrets are required/optional for a stage,
/// including inherited requirements.
pub fn effective_secrets(
    schema: &SecretWeaverSchema,
    stage: &str,
) -> anyhow::Result<Vec<(String, bool)>> {
    let chain = inheritance_chain(schema, stage)?;
    let mut result = Vec::new();
    let mut seen = HashSet::new();

    for (name, def) in &schema.secrets {
        let mut is_required = false;
        let mut is_optional = false;

        for s in &chain {
            if def.required.iter().any(|r| r == s) {
                is_required = true;
            }
            if def.optional.iter().any(|o| o == s) {
                is_optional = true;
            }
        }

        // Also check if the stage name itself matches
        if def.required.iter().any(|r| r == stage) {
            is_required = true;
        }
        if def.optional.iter().any(|o| o == stage) {
            is_optional = true;
        }

        if (is_required || is_optional) && seen.insert(name.clone()) {
            result.push((name.clone(), is_required));
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    #[test]
    fn no_inheritance() {
        let schema = parse_schema(r#"
version: "1"
project: { name: "t" }
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#).unwrap();
        let chain = inheritance_chain(&schema, "local").unwrap();
        assert_eq!(chain, vec!["local"]);
    }

    #[test]
    fn single_inheritance() {
        let schema = parse_schema(r#"
version: "1"
project: { name: "t" }
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  child:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.child"
secrets: {}
"#).unwrap();
        let chain = inheritance_chain(&schema, "child").unwrap();
        assert_eq!(chain, vec!["base", "child"]);

        let providers = effective_providers(&schema, "child").unwrap();
        assert_eq!(providers.len(), 2);
    }

    #[test]
    fn detect_circular() {
        let schema = parse_schema(r#"
version: "1"
project: { name: "t" }
stages:
  a:
    inherits_from: b
    providers:
      - type: env_file
        path: ".env"
  b:
    inherits_from: a
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#).unwrap();
        assert!(inheritance_chain(&schema, "a").is_err());
    }
}
RUSTEOF
echo "  ✓ src/stage/"

# ─────────────────────────────────────────────────────────────
# src/engine/orchestrator.rs (NEW)
# ─────────────────────────────────────────────────────────────
cat > src/engine/orchestrator.rs << 'RUSTEOF'
use crate::providers::traits::*;

/// Orchestrates operations across multiple providers for a single stage.
pub struct Orchestrator {
    providers: Vec<Box<dyn SecretProvider>>,
}

impl Orchestrator {
    pub fn new(providers: Vec<Box<dyn SecretProvider>>) -> Self {
        Self { providers }
    }

    pub fn provider_count(&self) -> usize {
        self.providers.len()
    }

    pub fn provider_names(&self) -> Vec<String> {
        self.providers.iter().map(|p| p.name().to_string()).collect()
    }

    /// Push a secret to ALL providers.
    pub async fn push_all(
        &self,
        key: &str,
        value: &str,
    ) -> Vec<(String, Result<WriteResult, ProviderError>)> {
        let mut results = Vec::new();
        for p in &self.providers {
            results.push((p.name().to_string(), p.set(key, value).await));
        }
        results
    }

    /// Pull a secret from the FIRST provider that has it (and can read).
    pub async fn pull_first(
        &self,
        key: &str,
    ) -> Result<Option<SecretValue>, ProviderError> {
        for p in &self.providers {
            if !p.capabilities().can_read_values {
                continue;
            }
            if let Some(v) = p.get(key).await? {
                return Ok(Some(v));
            }
        }
        Ok(None)
    }

    /// Get all secrets merged from all readable providers.
    /// Later providers override earlier ones.
    pub async fn get_all_merged(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let mut map = indexmap::IndexMap::new();

        for p in &self.providers {
            if !p.capabilities().can_read_values {
                // For write-only providers, just get keys
                if p.capabilities().can_list_keys {
                    for k in p.list_keys().await.unwrap_or_default() {
                        map.entry(k.clone())
                            .or_insert_with(|| SecretValue {
                                key: k,
                                value: "***".into(),
                                metadata: std::collections::HashMap::from([
                                    ("write_only".into(), "true".into()),
                                ]),
                            });
                    }
                }
                continue;
            }

            match p.get_all().await {
                Ok(secrets) => {
                    for s in secrets {
                        map.insert(s.key.clone(), s);
                    }
                }
                Err(_) => continue,
            }
        }

        Ok(map.into_values().collect())
    }

    /// List all unique keys across all providers.
    pub async fn list_all_keys(&self) -> Result<Vec<String>, ProviderError> {
        let mut keys = std::collections::HashSet::new();
        for p in &self.providers {
            if let Ok(k) = p.list_keys().await {
                keys.extend(k);
            }
        }
        let mut sorted: Vec<String> = keys.into_iter().collect();
        sorted.sort();
        Ok(sorted)
    }

    /// Health check all providers.
    pub async fn health_check_all(&self) -> Vec<(String, Result<(), ProviderError>)> {
        let mut results = Vec::new();
        for p in &self.providers {
            results.push((p.name().to_string(), p.health_check().await));
        }
        results
    }

    /// Get the first readable provider (for validation).
    pub fn first_readable(&self) -> Option<&dyn SecretProvider> {
        self.providers
            .iter()
            .find(|p| p.capabilities().can_read_values)
            .map(|p| p.as_ref())
    }

    /// Get the first provider (for validation fallback).
    pub fn first(&self) -> Option<&dyn SecretProvider> {
        self.providers.first().map(|p| p.as_ref())
    }
}
RUSTEOF

cat > src/engine/mod.rs << 'EOF'
pub mod checker;
pub mod orchestrator;
EOF
echo "  ✓ src/engine/orchestrator.rs"

# ─────────────────────────────────────────────────────────────
# src/main.rs (replace — multi-provider, inheritance-aware)
# ─────────────────────────────────────────────────────────────
cat > src/main.rs << 'RUSTEOF'
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::*;
use std::collections::HashMap;
use std::path::PathBuf;

use secretweaver::engine::{checker, orchestrator::Orchestrator};
use secretweaver::providers;
use secretweaver::schema::parser;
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
    /// Initialize a new secretweaver.yaml
    Init,
    /// Validate the schema file itself
    Check,
    /// Validate secrets for a stage
    Validate {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        strict: bool,
    },
    /// Push secrets to a stage's providers
    Push {
        #[arg(short, long)]
        stage: String,
        #[arg(short = 'f', long)]
        from: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Pull secrets from a stage's providers
    Pull {
        #[arg(short, long)]
        stage: String,
        #[arg(short, long)]
        output: Option<String>,
    },
    /// List secrets for a stage
    List {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        show_values: bool,
    },
    /// Generate a secret value
    Generate {
        #[arg(short, long)]
        key: String,
        #[arg(long)]
        stdout: bool,
    },
    /// Show diff between schema and providers
    Diff {
        #[arg(short, long)]
        stage: String,
    },
    /// Show schema info
    Info,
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
        Commands::Validate { stage, strict } => {
            cmd_validate(&cli.config, &stage, strict, &cli.format).await
        }
        Commands::Push { stage, from, dry_run } => {
            cmd_push(&cli.config, &stage, from, dry_run).await
        }
        Commands::Pull { stage, output } => cmd_pull(&cli.config, &stage, output).await,
        Commands::List { stage, show_values } => {
            cmd_list(&cli.config, &stage, show_values).await
        }
        Commands::Generate { key, stdout } => cmd_generate(&cli.config, &key, stdout),
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
    }
}

fn load_schema(path: &str) -> Result<secretweaver::schema::types::SecretWeaverSchema> {
    parser::load_schema(&PathBuf::from(path))
}

fn build_orchestrator(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Orchestrator> {
    let configs = resolver::effective_providers(schema, stage)?;
    let mut provs: Vec<Box<dyn providers::traits::SecretProvider>> = Vec::new();
    for cfg in &configs {
        match providers::create_provider(cfg) {
            Ok(p) => provs.push(p),
            Err(e) => {
                eprintln!(
                    "  {} Provider {} skipped: {}",
                    "⚠".yellow(),
                    cfg.display_name(),
                    e
                );
            }
        }
    }
    if provs.is_empty() {
        anyhow::bail!("No usable providers for stage '{}'", stage);
    }
    Ok(Orchestrator::new(provs))
}

// ─── init ────────────────────────────────────────────────────

fn cmd_init(config_path: &str) -> Result<i32> {
    if std::path::Path::new(config_path).exists() {
        println!("{} {} already exists", "⚠".yellow(), config_path);
        return Ok(1);
    }
    let template = r#"version: "1"

project:
  name: "my-project"
  description: "Managed by SecretWeaver"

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
    description: "Database connection string"
    required: [local, staging, production]
    format: url
    sensitive: true

  API_SECRET_KEY:
    description: "API signing key"
    required: [local, staging, production]
    min_length: 32
    sensitive: true
    generate:
      type: random
      length: 64

  LOG_LEVEL:
    description: "Application log level"
    required: [local, staging, production]
    format: enum
    enum_values: [debug, info, warn, error]
    default:
      local: debug
      staging: info
      production: warn
    sensitive: false
"#;
    std::fs::write(config_path, template)?;
    println!("{} Created {}", "✓".green(), config_path);
    println!("\nNext steps:");
    println!("  1. Edit {} to define your secrets", config_path);
    println!("  2. Run: secretweaver validate --stage local");
    Ok(0)
}

// ─── check ───────────────────────────────────────────────────

fn cmd_check(config_path: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config_path) {
        Ok(schema) => match format {
            OutputFormat::Json => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "valid": true,
                        "project": schema.project.name,
                        "stages": schema.stages.keys().collect::<Vec<_>>(),
                        "secrets_count": schema.secrets.len(),
                    }))?
                );
            }
            _ => {
                println!("{} Schema is valid", "✓".green().bold());
                println!("  Project:  {}", schema.project.name);
                println!(
                    "  Stages:   {}",
                    schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
                );
                println!("  Secrets:  {} defined", schema.secrets.len());
                println!("  Groups:   {} defined", schema.groups.len());
            }
        },
        Err(e) => {
            println!("{} {}", "✗".red().bold(), e);
            return Ok(1);
        }
    }
    Ok(0)
}

// ─── validate ────────────────────────────────────────────────

async fn cmd_validate(
    config_path: &str,
    stage: &str,
    strict: bool,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;

    // Use the first readable provider for validation
    let provider = orch
        .first_readable()
        .or_else(|| orch.first())
        .ok_or_else(|| anyhow::anyhow!("No providers for stage '{}'", stage))?;

    let report = checker::validate_stage(&schema, stage, provider).await?;

    match format {
        OutputFormat::Json => {
            let issues: Vec<_> = report
                .issues
                .iter()
                .map(|i| {
                    serde_json::json!({
                        "secret": i.secret_name(),
                        "is_error": i.is_error(),
                        "detail": format_issue(i),
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "stage": report.stage,
                    "passed": report.passed,
                    "errors": report.error_count,
                    "warnings": report.warning_count,
                    "total_secrets": report.total_secrets,
                    "present_secrets": report.present_count,
                    "issues": issues,
                }))?
            );
        }
        OutputFormat::GithubActions => {
            for i in &report.issues {
                let lvl = if i.is_error() { "error" } else { "warning" };
                println!("::{} title=SecretWeaver::{}: {}", lvl, i.secret_name(), format_issue(i));
            }
        }
        OutputFormat::Human => {
            println!("{}", format!("Validation: {}", stage).bold().underline());
            if orch.provider_count() > 1 {
                println!(
                    "  Providers: {}",
                    orch.provider_names().join(", ").dimmed()
                );
            }
            println!();
            for (name, def) in &schema.secrets {
                let req = def.required.iter().any(|s| s == stage);
                let opt = def.optional.iter().any(|s| s == stage);
                if !req && !opt { continue; }
                match report.issues.iter().find(|i| i.secret_name() == name) {
                    Some(i) if i.is_error() => {
                        println!("  {} {:<25} {}", "✗".red(), name, format_issue(i));
                    }
                    Some(i) => {
                        println!("  {} {:<25} {}", "○".yellow(), name, format_issue(i));
                    }
                    None => {
                        let t = if req { "required" } else { "optional" };
                        println!("  {} {:<25} present ({})", "✓".green(), name, t);
                    }
                }
            }
            println!();
            let st = if report.passed { "PASS".green().bold() } else { "FAIL".red().bold() };
            println!("Result: {}  ({} errors, {} warnings)", st, report.error_count, report.warning_count);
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

// ─── push ────────────────────────────────────────────────────

async fn cmd_push(
    config_path: &str,
    stage: &str,
    from: Option<String>,
    dry_run: bool,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;

    let source_path = from.unwrap_or_else(|| ".env".to_string());
    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    if secrets.is_empty() {
        println!("No secrets in {}", source_path);
        return Ok(0);
    }

    println!(
        "{} {} secrets to {} provider(s) for '{}'...",
        if dry_run { "[DRY RUN]" } else { "Pushing" },
        secrets.len(),
        orch.provider_count(),
        stage,
    );

    for s in &secrets {
        if dry_run {
            println!("  {} {} → {}", "→".cyan(), s.key, orch.provider_names().join(", "));
        } else {
            let results = orch.push_all(&s.key, &s.value).await;
            for (pname, res) in results {
                match res {
                    Ok(wr) => {
                        let tag = match wr {
                            providers::traits::WriteResult::Created => "created".green(),
                            providers::traits::WriteResult::Updated => "updated".yellow(),
                            providers::traits::WriteResult::Unchanged => "unchanged".dimmed(),
                        };
                        println!("  {} {} → {} [{}]", "✓".green(), s.key, pname, tag);
                    }
                    Err(e) => {
                        println!("  {} {} → {} [{}]", "✗".red(), s.key, pname, e);
                    }
                }
            }
        }
    }
    Ok(0)
}

// ─── pull ────────────────────────────────────────────────────

async fn cmd_pull(config_path: &str, stage: &str, output: Option<String>) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    let out_path = output.unwrap_or_else(|| format!(".env.{}", stage));
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);
    for s in &secrets {
        if s.value != "***" {
            target.set(&s.key, &s.value).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
    }
    println!("{} Pulled {} secrets → {}", "✓".green(), secrets.len(), out_path);
    Ok(0)
}

// ─── list ────────────────────────────────────────────────────

async fn cmd_list(config_path: &str, stage: &str, show_values: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let smap: HashMap<String, String> = secrets.into_iter().map(|s| (s.key, s.value)).collect();

    if show_values {
        println!("{}", "⚠  Displaying secret values!".yellow().bold());
    }

    println!("{}", format!("Secrets: {}", stage).bold());
    println!("{:<25} {:<18} {:<10} {}", "Key".bold(), "Status".bold(), "Sens".bold(), "Value".bold());
    println!("{}", "─".repeat(70));

    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if !rel { continue; }

        let (status, val) = if let Some(v) = smap.get(name) {
            let shown = if show_values { v.clone() }
                else if def.sensitive { "****".into() }
                else { v.clone() };
            ("✓ set".green().to_string(), shown)
        } else if let Some(d) = def.default.get(stage) {
            ("○ default".dimmed().to_string(), format!("({})", d))
        } else {
            ("○ unset".dimmed().to_string(), "—".into())
        };

        let sens = if def.sensitive { "yes".red().to_string() } else { "no".into() };
        println!("{:<25} {:<18} {:<10} {}", name, status, sens, val);
    }
    Ok(0)
}

// ─── generate ────────────────────────────────────────────────

fn cmd_generate(config_path: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let def = schema.secrets.get(key)
        .ok_or_else(|| anyhow::anyhow!("Secret '{}' not in schema", key))?;

    let value = if let Some(gen) = &def.generate {
        match gen.gen_type {
            secretweaver::schema::types::GenerateType::Uuid => uuid::Uuid::new_v4().to_string(),
            secretweaver::schema::types::GenerateType::Hex => gen_random(gen.length, "0123456789abcdef"),
            secretweaver::schema::types::GenerateType::Random => {
                let cs = match gen.charset.as_deref().unwrap_or("alphanumeric") {
                    "hex" => "0123456789abcdef",
                    "base64" => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/",
                    _ => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
                };
                gen_random(gen.length, cs)
            }
        }
    } else {
        gen_random(32, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
    };

    if stdout { print!("{}", value); }
    else { println!("{} {} ({} chars)\n  {}", "✓".green(), key, value.len(), value); }
    Ok(0)
}

fn gen_random(len: usize, charset: &str) -> String {
    use rand::Rng;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    (0..len).map(|_| chars[rng.gen_range(0..chars.len())]).collect()
}

// ─── diff ────────────────────────────────────────────────────

async fn cmd_diff(config_path: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let keys = orch.list_all_keys().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    let mut missing = Vec::new();
    let mut extras = Vec::new();

    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if rel && !keys.contains(name) {
            let t = if def.required.iter().any(|s| s == stage) { "required" } else { "optional" };
            missing.push(format!("  + {} [MISSING ({})]", name, t));
        }
    }
    for k in &keys {
        if !schema.secrets.contains_key(k) {
            extras.push(format!("  - {} [NOT IN SCHEMA]", k));
        }
    }

    println!("{}", format!("Diff: {}", stage).bold());
    if !missing.is_empty() {
        println!("\n{}", "Missing:".yellow().bold());
        for l in &missing { println!("{}", l); }
    }
    if !extras.is_empty() {
        println!("\n{}", "Extra:".cyan().bold());
        for l in &extras { println!("{}", l); }
    }
    if missing.is_empty() && extras.is_empty() {
        println!("\n{} In sync!", "✓".green().bold());
    }
    Ok(0)
}

// ─── info ────────────────────────────────────────────────────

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
        let stages: Vec<String> = def.required.iter().cloned()
            .chain(def.optional.iter().map(|s| format!("{}?", s)))
            .collect();
        let lock = if def.sensitive { " 🔒" } else { "" };
        println!("    {} {:<25} {} [{}]{}", "•".cyan(), name, def.format, stages.join(", "), lock);
    }
    Ok(0)
}
RUSTEOF
echo "  ✓ src/main.rs"

# ─────────────────────────────────────────────────────────────
# Phase 2 Tests
# ─────────────────────────────────────────────────────────────
cat > tests/cli/shell_provider_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn shell_provider_push_and_validate() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(r#"
version: "1"
project:
  name: "shell-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "echo '{{{{key}}}}={{{{value}}}}' >> {}"
        pull_command: "grep '^{{{{key}}}}=' {} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {}"
```



Script cutout before completion, here is the second part:



```
#!/bin/bash
set -euo pipefail

echo "🔧 SecretWeaver Phase 2: Completion Patch"
echo "   Fixing: env_file.rs, conformance.rs (capabilities)"
echo "   Completing: shell_provider_tests.rs"
echo "   Adding: multi-provider E2E tests"
echo ""

# ─────────────────────────────────────────────────────────────
# 1. src/providers/env_file.rs (REPLACE — adds capabilities)
# ─────────────────────────────────────────────────────────────
cat > src/providers/env_file.rs << 'RUSTEOF'
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::traits::*;

pub struct EnvFileProvider {
    path: PathBuf,
    create_if_missing: bool,
}

impl EnvFileProvider {
    pub fn new(path: String, create_if_missing: bool) -> Self {
        Self {
            path: PathBuf::from(path),
            create_if_missing,
        }
    }

    fn parse_env_file(&self) -> Result<Vec<(String, String)>, ProviderError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let content = std::fs::read_to_string(&self.path)?;
        let mut entries = Vec::new();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_string();
                let val = v.trim();
                // Strip surrounding quotes
                let val = if (val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\''))
                {
                    &val[1..val.len() - 1]
                } else {
                    val
                };
                entries.push((key, val.to_string()));
            }
        }
        Ok(entries)
    }

    fn write_env_file(&self, entries: &[(String, String)]) -> Result<(), ProviderError> {
        if let Some(parent) = self.path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut lines = Vec::new();
        for (k, v) in entries {
            // Quote values that contain spaces or special chars
            if v.contains(' ') || v.contains('=') || v.contains('#') || v.is_empty() {
                lines.push(format!("{}=\"{}\"", k, v));
            } else {
                lines.push(format!("{}={}", k, v));
            }
        }
        let content = lines.join("\n") + "\n";
        std::fs::write(&self.path, content)?;
        Ok(())
    }
}

#[async_trait]
impl SecretProvider for EnvFileProvider {
    fn name(&self) -> &str {
        "env_file"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: false,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        if self.path.exists() {
            Ok(())
        } else if self.create_if_missing {
            Ok(())
        } else {
            Err(ProviderError::NotFound(format!(
                "File not found: {}",
                self.path.display()
            )))
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let entries = self.parse_env_file()?;
        Ok(entries.into_iter().find(|(k, _)| k == key).map(|(k, v)| {
            SecretValue {
                key: k,
                value: v,
                metadata: HashMap::new(),
            }
        }))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let entries = self.parse_env_file()?;
        Ok(entries
            .into_iter()
            .map(|(k, v)| SecretValue {
                key: k,
                value: v,
                metadata: HashMap::new(),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        if !self.path.exists() && !self.create_if_missing {
            return Err(ProviderError::NotFound(format!(
                "File not found: {}",
                self.path.display()
            )));
        }

        let mut entries = self.parse_env_file()?;
        let mut result = WriteResult::Created;

        if let Some(entry) = entries.iter_mut().find(|(k, _)| k == key) {
            if entry.1 == value {
                return Ok(WriteResult::Unchanged);
            }
            entry.1 = value.to_string();
            result = WriteResult::Updated;
        } else {
            entries.push((key.to_string(), value.to_string()));
        }

        self.write_env_file(&entries)?;
        Ok(result)
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let mut entries = self.parse_env_file()?;
        let original_len = entries.len();
        entries.retain(|(k, _)| k != key);

        if entries.len() == original_len {
            return Ok(DeleteResult::NotFound);
        }

        self.write_env_file(&entries)?;
        Ok(DeleteResult::Deleted)
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let entries = self.parse_env_file()?;
        Ok(entries.iter().any(|(k, _)| k == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let entries = self.parse_env_file()?;
        Ok(entries.into_iter().map(|(k, _)| k).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn env_file_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join(".env.test");
        let p = EnvFileProvider::new(path.to_str().unwrap().into(), true);

        assert_eq!(p.set("FOO", "bar").await.unwrap(), WriteResult::Created);
        assert_eq!(p.set("FOO", "baz").await.unwrap(), WriteResult::Updated);
        assert_eq!(p.set("FOO", "baz").await.unwrap(), WriteResult::Unchanged);

        let v = p.get("FOO").await.unwrap().unwrap();
        assert_eq!(v.value, "baz");

        assert!(p.exists("FOO").await.unwrap());
        assert!(!p.exists("MISSING").await.unwrap());

        let keys = p.list_keys().await.unwrap();
        assert_eq!(keys, vec!["FOO"]);

        assert_eq!(p.delete("FOO").await.unwrap(), DeleteResult::Deleted);
        assert_eq!(p.delete("FOO").await.unwrap(), DeleteResult::NotFound);
    }

    #[tokio::test]
    async fn env_file_quoted_values() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join(".env.quoted");
        std::fs::write(&path, "URL=\"https://example.com?a=1&b=2\"\nPLAIN=hello\n").unwrap();

        let p = EnvFileProvider::new(path.to_str().unwrap().into(), false);
        let url = p.get("URL").await.unwrap().unwrap();
        assert_eq!(url.value, "https://example.com?a=1&b=2");

        let plain = p.get("PLAIN").await.unwrap().unwrap();
        assert_eq!(plain.value, "hello");
    }

    #[tokio::test]
    async fn capabilities_are_correct() {
        let p = EnvFileProvider::new("/tmp/.env".into(), false);
        let caps = p.capabilities();
        assert!(caps.can_read_values);
        assert!(caps.can_list_keys);
        assert!(caps.can_delete);
        assert!(!caps.supports_scoping);
    }
}
RUSTEOF
echo "  ✓ src/providers/env_file.rs (added capabilities)"

# ─────────────────────────────────────────────────────────────
# 2. src/providers/conformance.rs (REPLACE — adds capabilities)
# ─────────────────────────────────────────────────────────────
cat > src/providers/conformance.rs << 'RUSTEOF'
use super::traits::*;

/// Run a conformance test suite against any SecretProvider implementation.
/// Returns a list of failures (empty = all passed).
pub async fn run_suite(provider: &dyn SecretProvider) -> Vec<String> {
    let mut failures = Vec::new();
    let name = provider.name();

    // Test 1: health_check
    if let Err(e) = provider.health_check().await {
        failures.push(format!("[{}] health_check failed: {}", name, e));
    }

    // Test 2: set + get roundtrip (only if readable)
    if provider.capabilities().can_read_values {
        let test_key = "__SW_CONFORMANCE_TEST__";
        let test_val = "conformance_value_42";

        match provider.set(test_key, test_val).await {
            Ok(_) => {
                match provider.get(test_key).await {
                    Ok(Some(v)) if v.value == test_val => {}
                    Ok(Some(v)) => failures.push(format!(
                        "[{}] get returned wrong value: expected '{}', got '{}'",
                        name, test_val, v.value
                    )),
                    Ok(None) => failures.push(format!(
                        "[{}] get returned None after set", name
                    )),
                    Err(e) => failures.push(format!(
                        "[{}] get failed after set: {}", name, e
                    )),
                }

                // Cleanup
                if provider.capabilities().can_delete {
                    let _ = provider.delete(test_key).await;
                }
            }
            Err(e) => failures.push(format!("[{}] set failed: {}", name, e)),
        }
    }

    // Test 3: exists
    match provider.exists("__DEFINITELY_NOT_A_REAL_KEY__").await {
        Ok(false) => {}
        Ok(true) => failures.push(format!(
            "[{}] exists returned true for nonexistent key", name
        )),
        Err(e) => {
            // Some providers may error on missing keys — that's acceptable
            if !e.to_string().contains("not supported") {
                failures.push(format!("[{}] exists errored: {}", name, e));
            }
        }
    }

    // Test 4: list_keys (if supported)
    if provider.capabilities().can_list_keys {
        match provider.list_keys().await {
            Ok(_) => {}
            Err(e) => failures.push(format!("[{}] list_keys failed: {}", name, e)),
        }
    }

    failures
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::env_file::EnvFileProvider;

    #[tokio::test]
    async fn conformance_env_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join(".env.conformance");
        let p = EnvFileProvider::new(path.to_str().unwrap().into(), true);
        let failures = run_suite(&p).await;
        assert!(
            failures.is_empty(),
            "Conformance failures: {:?}",
            failures
        );
    }
}
RUSTEOF
echo "  ✓ src/providers/conformance.rs (added capabilities)"

# ─────────────────────────────────────────────────────────────
# 3. tests/cli/shell_provider_tests.rs (COMPLETE)
# ─────────────────────────────────────────────────────────────
cat > tests/cli/shell_provider_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn shell_provider_push_and_validate() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "shell-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "echo '{{{{key}}}}={{{{value}}}}' >> {file}"
        pull_command: "grep '^{{{{key}}}}=' {file} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {file}"
        exists_command: "grep -q '^{{{{key}}}}=' {file} && echo true || echo false"
secrets:
  MY_SECRET:
    description: "A test secret"
    required: [local]
    sensitive: true
"#,
        file = sf
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    // Push a secret via the shell provider by writing to the file directly
    // (simulating what the push command would do)
    fs::write(&secrets_file, "MY_SECRET=hello_world\n").unwrap();

    // Validate should find MY_SECRET
    sw()
        .args([
            "validate",
            "--stage",
            "local",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("MY_SECRET"));
}

#[test]
fn shell_provider_list_keys() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "KEY_A=val1\nKEY_B=val2\n").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "shell-list-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "echo '{{{{key}}}}={{{{value}}}}' >> {file}"
        pull_command: "grep '^{{{{key}}}}=' {file} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {file}"
secrets:
  KEY_A:
    description: "First key"
    required: [local]
  KEY_B:
    description: "Second key"
    required: [local]
"#,
        file = sf
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    sw()
        .args([
            "list",
            "--stage",
            "local",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("KEY_A"))
        .stdout(predicate::str::contains("KEY_B"));
}

#[test]
fn shell_provider_missing_required() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "shell-missing-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "echo '{{{{key}}}}={{{{value}}}}' >> {file}"
        pull_command: "grep '^{{{{key}}}}=' {file} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {file}"
secrets:
  REQUIRED_KEY:
    description: "Must be present"
    required: [local]
"#,
        file = sf
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    sw()
        .args([
            "validate",
            "--stage",
            "local",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(predicate::str::contains("MISSING"));
}
RUSTEOF
echo "  ✓ tests/cli/shell_provider_tests.rs"

# ─────────────────────────────────────────────────────────────
# 4. tests/cli/multi_provider_tests.rs (NEW — Phase 2 E2E)
# ─────────────────────────────────────────────────────────────
cat > tests/cli/multi_provider_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn multi_provider_inheritance() {
    let dir = TempDir::new().unwrap();
    let base_env = dir.path().join(".env.base");
    let child_env = dir.path().join(".env.child");
    fs::write(&base_env, "SHARED_KEY=from_base\nBASE_ONLY=base_val\n").unwrap();
    fs::write(&child_env, "SHARED_KEY=from_child\nCHILD_ONLY=child_val\n").unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "inheritance-test"
stages:
  base:
    providers:
      - type: env_file
        path: "{base}"
  child:
    inherits_from: base
    providers:
      - type: env_file
        path: "{child}"
secrets:
  SHARED_KEY:
    description: "Present in both"
    required: [base, child]
  BASE_ONLY:
    description: "Only in base"
    required: [base]
    optional: [child]
  CHILD_ONLY:
    description: "Only in child"
    required: [child]
"#,
        base = base_env.to_str().unwrap(),
        child = child_env.to_str().unwrap()
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    // Validate child stage — should find all three keys via inheritance
    sw()
        .args([
            "validate",
            "--stage",
            "child",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("SHARED_KEY"))
        .stdout(predicate::str::contains("CHILD_ONLY"));
}

#[test]
fn multi_provider_diff() {
    let dir = TempDir::new().unwrap();
    let env = dir.path().join(".env.local");
    fs::write(&env, "PRESENT_KEY=value\nEXTRA_KEY=extra\n").unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "diff-test"
stages:
  local:
    providers:
      - type: env_file
        path: "{env}"
secrets:
  PRESENT_KEY:
    description: "In both"
    required: [local]
  MISSING_KEY:
    description: "Not in env"
    required: [local]
"#,
        env = env.to_str().unwrap()
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    sw()
        .args([
            "diff",
            "--stage",
            "local",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("MISSING_KEY"))
        .stdout(predicate::str::contains("EXTRA_KEY"));
}

#[test]
fn info_shows_inheritance() {
    let dir = TempDir::new().unwrap();
    let schema = r#"version: "1"
project:
  name: "info-test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  prod:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.prod"
secrets:
  API_KEY:
    description: "Key"
    required: [base, prod]
    sensitive: true
"#;

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, schema).unwrap();

    sw()
        .args([
            "info",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("base"))
        .stdout(predicate::str::contains("prod"))
        .stdout(predicate::str::contains("← base"))
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn check_json_output() {
    let dir = TempDir::new().unwrap();
    let schema = r#"version: "1"
project:
  name: "json-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [local]
"#;

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, schema).unwrap();

    sw()
        .args([
            "check",
            "--format",
            "json",
            "--config",
            schema_path.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("\"valid\": true"))
        .stdout(predicate::str::contains("\"project\": \"json-test\""));
}
RUSTEOF
echo "  ✓ tests/cli/multi_provider_tests.rs"

# ─────────────────────────────────────────────────────────────
# 5. Build & Test
# ─────────────────────────────────────────────────────────────
echo ""
echo "🔨 Building..."
cargo build 2>&1

echo ""
echo "🧪 Running tests..."
cargo test 2>&1

echo ""
echo "✅ Phase 2 complete!"
```



 

Please proceed with evaluation and planning.
