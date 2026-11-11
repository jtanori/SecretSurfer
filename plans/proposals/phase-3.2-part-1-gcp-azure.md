# Phase 3.2 — Part 1: GCP Secret Manager + Azure Key Vault

Phase 3.2 adds the remaining Tier 3 providers. I'm splitting into 2 parts to avoid cutoff (same pattern as Phase 3).

- **Part 1** (this): GCP Secret Manager + Azure Key Vault + schema types + registry
- **Part 2** (next): Netlify + Kubernetes Secrets + tests + final verification

---

## Build Script — Part 1

Save as `phase3.2_part1.sh`, run `bash phase3.2_part1.sh` from project root.

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

echo "=== Phase 3.2 Part 1: GCP Secret Manager + Azure Key Vault ==="

# ──────────────────────────────────────────────
# 1. GCP Secret Manager provider
# ──────────────────────────────────────────────
cat > src/providers/gcp.rs << 'GCP_EOF'
//! Google Cloud Secret Manager provider.
//!
//! Auth strategy (simplest, no extra crates):
//!   1. `GCP_ACCESS_TOKEN` env var (from `gcloud auth print-access-token`)
//!   2. GCE/GKE metadata server (automatic in Google Cloud)
//!
//! For production, rotate the token or run inside GCP where the
//! metadata server handles it transparently.

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::Value;

use crate::providers::traits::{ProviderCapabilities, ProviderError, SecretProvider};

const API: &str = "https://secretmanager.googleapis.com/v1";
const META: &str = "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";

#[derive(Debug, Clone)]
pub struct GcpProvider {
    project: String,
    token: String,
    client: reqwest::Client,
}

impl GcpProvider {
    pub async fn new(
        project: String,
        token_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        let token = Self::resolve_token(token_env_var, &client).await?;

        Ok(Self { project, token, client })
    }

    async fn resolve_token(
        env_var: Option<String>,
        client: &reqwest::Client,
    ) -> Result<String, ProviderError> {
        // 1. Explicit env var
        let ev = env_var.unwrap_or_else(|| "GCP_ACCESS_TOKEN".into());
        if let Ok(t) = std::env::var(&ev) {
            if !t.is_empty() {
                return Ok(t);
            }
        }

        // 2. GCE/GKE metadata server
        let resp = client
            .get(META)
            .header("Metadata-Flavor", "Google")
            .send()
            .await;

        if let Ok(r) = resp {
            if r.status().is_success() {
                if let Ok(body) = r.json::<Value>().await {
                    if let Some(t) = body["access_token"].as_str() {
                        return Ok(t.to_string());
                    }
                }
            }
        }

        Err(ProviderError::Authentication(
            "Set GCP_ACCESS_TOKEN or run inside GCP (metadata server unavailable)".into(),
        ))
    }

    fn secret_name(&self, key: &str) -> String {
        format!("projects/{}/secrets/{}", self.project, key)
    }
}

#[async_trait]
impl SecretProvider for GcpProvider {
    fn name(&self) -> &str {
        "gcp-secret-manager"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
            supports_encryption: true,
        }
    }

    async fn push_secret(&self, key: &str, value: &str) -> Result<(), ProviderError> {
        let encoded = B64.encode(value.as_bytes());

        // Ensure the secret resource exists (idempotent)
        let create_url = format!("{}/projects/{}/secrets?secretId={}", API, self.project, key);
        let create_body = serde_json::json!({
            "replication": { "automatic": {} }
        });
        let r = self
            .client
            .post(&create_url)
            .bearer_auth(&self.token)
            .json(&create_body)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        // 409 = already exists, which is fine
        if !r.status().is_success() && r.status() != 409 {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            return Err(ProviderError::Api(format!("GCP create {}: {}", s, t)));
        }

        // Add a new version
        let ver_url = format!("{}/{}:addVersion", API, self.secret_name(key));
        let ver_body = serde_json::json!({
            "payload": { "data": encoded }
        });
        let r = self
            .client
            .post(&ver_url)
            .bearer_auth(&self.token)
            .json(&ver_body)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status().is_success() {
            Ok(())
        } else {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            Err(ProviderError::Api(format!("GCP addVersion {}: {}", s, t)))
        }
    }

    async fn pull_secret(&self, key: &str) -> Result<Option<String>, ProviderError> {
        let url = format!("{}/{}:access", API, self.secret_name(key));
        let r = self
            .client
            .get(&format!("{}?filter=versions/latest", url))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            return Err(ProviderError::Api(format!("GCP access {}: {}", s, t)));
        }

        let body: Value = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        let b64_data = body["payload"]["data"].as_str().unwrap_or("");
        let bytes = B64
            .decode(b64_data)
            .map_err(|e| ProviderError::Api(format!("base64 decode: {}", e)))?;
        Ok(Some(
            String::from_utf8(bytes)
                .map_err(|e| ProviderError::Api(format!("utf8: {}", e)))?,
        ))
    }

    async fn delete_secret(&self, key: &str) -> Result<(), ProviderError> {
        let url = format!("{}/{}", API, self.secret_name(key));
        let r = self
            .client
            .delete(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status().is_success() || r.status() == 404 {
            Ok(())
        } else {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            Err(ProviderError::Api(format!("GCP delete {}: {}", s, t)))
        }
    }

    async fn list_secrets(&self, prefix: &str) -> Result<Vec<String>, ProviderError> {
        let url = format!("{}/projects/{}/secrets", API, self.project);
        let r = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if !r.status().is_success() {
            return Ok(vec![]);
        }

        let body: Value = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        let names: Vec<String> = body["secrets"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s["name"].as_str().map(String::from))
                    .filter_map(|full| full.rsplit('/').next().map(String::from))
                    .filter(|n| n.starts_with(prefix))
                    .collect()
            })
            .unwrap_or_default();

        Ok(names)
    }

    async fn secret_exists(&self, key: &str) -> Result<bool, ProviderError> {
        let url = format!("{}/{}", API, self.secret_name(key));
        let r = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;
        Ok(r.status().is_success())
    }
}
GCP_EOF

# ──────────────────────────────────────────────
# 2. Azure Key Vault provider
# ──────────────────────────────────────────────
cat > src/providers/azure.rs << 'AZURE_EOF'
//! Azure Key Vault provider.
//!
//! Auth: OAuth2 client-credentials flow using a service principal.
//!   - AZURE_CLIENT_ID
//!   - AZURE_CLIENT_SECRET (or custom env var)
//!   - AZURE_TENANT_ID
//!
//! API version 7.4.

use async_trait::async_trait;
use serde_json::Value;

use crate::providers::traits::{ProviderCapabilities, ProviderError, SecretProvider};

const API_VERSION: &str = "7.4";

#[derive(Debug, Clone)]
pub struct AzureProvider {
    vault_url: String,
    token: String,
    client: reqwest::Client,
}

impl AzureProvider {
    pub async fn new(
        vault_name: String,
        tenant_id: String,
        client_id: String,
        client_secret_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        let ev = client_secret_env_var.unwrap_or_else(|| "AZURE_CLIENT_SECRET".into());
        let client_secret = std::env::var(&ev)
            .map_err(|_| ProviderError::Authentication(format!("{} not set", ev)))?;

        // OAuth2 client-credentials token
        let token_url = format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
            tenant_id
        );
        let params = [
            ("grant_type", "client_credentials"),
            ("client_id", &client_id),
            ("client_secret", &client_secret),
            ("scope", "https://vault.azure.net/.default"),
        ];

        let resp = client
            .post(&token_url)
            .form(&params)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if !resp.status().is_success() {
            let s = resp.status();
            let t = resp.text().await.unwrap_or_default();
            return Err(ProviderError::Authentication(format!(
                "Azure token {}: {}", s, t
            )));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;
        let token = body["access_token"]
            .as_str()
            .ok_or_else(|| ProviderError::Authentication("no access_token in response".into()))?
            .to_string();

        let vault_url = format!("https://{}.vault.azure.net", vault_name);

        Ok(Self { vault_url, token, client })
    }

    fn secret_url(&self, name: &str) -> String {
        format!(
            "{}/secrets/{}?api-version={}",
            self.vault_url, name, API_VERSION
        )
    }

    fn secrets_url(&self) -> String {
        format!("{}/secrets?api-version={}", self.vault_url, API_VERSION)
    }
}

#[async_trait]
impl SecretProvider for AzureProvider {
    fn name(&self) -> &str {
        "azure-key-vault"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
            supports_encryption: true,
        }
    }

    async fn push_secret(&self, key: &str, value: &str) -> Result<(), ProviderError> {
        let body = serde_json::json!({ "value": value });
        let r = self
            .client
            .put(&self.secret_url(key))
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status().is_success() {
            Ok(())
        } else {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            Err(ProviderError::Api(format!("Azure set {}: {}", s, t)))
        }
    }

    async fn pull_secret(&self, key: &str) -> Result<Option<String>, ProviderError> {
        let r = self
            .client
            .get(&self.secret_url(key))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            return Err(ProviderError::Api(format!("Azure get {}: {}", s, t)));
        }

        let body: Value = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;
        Ok(body["value"].as_str().map(String::from))
    }

    async fn delete_secret(&self, key: &str) -> Result<(), ProviderError> {
        let r = self
            .client
            .delete(&self.secret_url(key))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        // Azure soft-deletes (200) or already gone (404)
        if r.status().is_success() || r.status() == 404 {
            Ok(())
        } else {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            Err(ProviderError::Api(format!("Azure delete {}: {}", s, t)))
        }
    }

    async fn list_secrets(&self, prefix: &str) -> Result<Vec<String>, ProviderError> {
        let r = self
            .client
            .get(&self.secrets_url())
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if !r.status().is_success() {
            return Ok(vec![]);
        }

        let body: Value = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        let names: Vec<String> = body["value"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s["id"].as_str().map(String::from))
                    .filter_map(|url| url.rsplit('/').next().map(String::from))
                    .filter(|n| n.starts_with(prefix))
                    .collect()
            })
            .unwrap_or_default();

        Ok(names)
    }

    async fn secret_exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.pull_secret(key).await?.is_some())
    }
}
AZURE_EOF

# ──────────────────────────────────────────────
# 3. Update schema types — add Gcp + Azure
# ──────────────────────────────────────────────
cat > src/schema/types.rs << 'TYPES_EOF'
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

fn default_version() -> String { "1".into() }
fn default_create() -> bool { true }
fn default_token_var() -> String { "GITHUB_TOKEN".into() }
fn default_vercel_token() -> String { "VERCEL_TOKEN".into() }
fn default_aws_service() -> String { "ssm".into() }
fn default_vault_path() -> String { "secret".into() }
fn default_auth() -> String { "token".into() }
fn default_op_token() -> String { "OP_CONNECT_TOKEN".into() }
fn default_gl_token() -> String { "GITLAB_TOKEN".into() }
fn default_gcp_token() -> String { "GCP_ACCESS_TOKEN".into() }
fn default_azure_secret() -> String { "AZURE_CLIENT_SECRET".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretWeaverSchema {
    #[serde(default = "default_version")]
    pub version: String,
    pub project: String,
    #[serde(default)]
    pub stages: IndexMap<String, StageConfig>,
    #[serde(default)]
    pub secrets: IndexMap<String, SecretDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageConfig {
    #[serde(default)]
    pub inherits: Option<String>,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub secrets: IndexMap<String, SecretOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProviderConfig {
    EnvFile {
        #[serde(default = "default_env_path")]
        path: String,
        #[serde(default = "default_create")]
        create_if_missing: bool,
    },
    GitHubActions {
        repository: String,
        #[serde(default)]
        environment: Option<String>,
        #[serde(default = "default_token_var")]
        token_env_var: String,
    },
    Vercel {
        project_id: String,
        #[serde(default)]
        team_id: Option<String>,
        #[serde(default = "default_vercel_target")]
        target: String,
        #[serde(default = "default_vercel_token")]
        token_env_var: String,
    },
    Aws {
        #[serde(default = "default_aws_service")]
        service: String,
        #[serde(default)]
        region: Option<String>,
        #[serde(default)]
        prefix: Option<String>,
        #[serde(default)]
        profile: Option<String>,
    },
    HashicorpVault {
        address: String,
        #[serde(default = "default_vault_path")]
        path: String,
        #[serde(default = "default_auth")]
        auth_method: String,
        #[serde(default)]
        token_env_var: Option<String>,
        #[serde(default)]
        role_id_env_var: Option<String>,
        #[serde(default)]
        secret_id_env_var: Option<String>,
    },
    OnePassword {
        vault: String,
        host: String,
        #[serde(default = "default_op_token")]
        token_env_var: String,
    },
    GitlabCi {
        #[serde(default)]
        base_url: Option<String>,
        #[serde(default)]
        project_id: Option<String>,
        #[serde(default)]
        group_id: Option<String>,
        #[serde(default)]
        environment: Option<String>,
        #[serde(default = "default_gl_token")]
        token_env_var: String,
    },
    Gcp {
        project: String,
        #[serde(default = "default_gcp_token")]
        token_env_var: String,
    },
    Azure {
        vault_name: String,
        tenant_id: String,
        client_id: String,
        #[serde(default = "default_azure_secret")]
        client_secret_env_var: String,
    },
    Shell {
        name: String,
        #[serde(default)]
        push_command: Option<String>,
        #[serde(default)]
        pull_command: Option<String>,
        #[serde(default)]
        check_command: Option<String>,
        #[serde(default)]
        list_command: Option<String>,
        #[serde(default)]
        exists_command: Option<String>,
    },
}

fn default_env_path() -> String { ".env".into() }
fn default_vercel_target() -> String { "production".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretDef {
    pub description: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub generate: Option<GenerateConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretOverride {
    #[serde(default)]
    pub required: Option<bool>,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub default: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateConfig {
    #[serde(default = "default_gen_length")]
    pub length: usize,
    #[serde(default = "default_gen_charset")]
    pub charset: String,
}

fn default_gen_length() -> usize { 32 }
fn default_gen_charset() -> String { "alphanumeric".into() }
TYPES_EOF

# ──────────────────────────────────────────────
# 4. Update providers/mod.rs — register GCP + Azure
# ──────────────────────────────────────────────
cat > src/providers/mod.rs << 'MOD_EOF'
pub mod traits;
pub mod env_file;
pub mod shell;
pub mod github;
pub mod vercel;
pub mod aws;
pub mod vault;
pub mod onepassword;
pub mod gitlab;
pub mod gcp;
pub mod azure;
pub mod conformance;

pub use traits::{SecretProvider, ProviderCapabilities, ProviderError};

use crate::schema::types::ProviderConfig;

pub async fn create_provider(config: &ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile { path, create_if_missing } => {
            Ok(Box::new(env_file::EnvFileProvider::new(path.clone(), *create_if_missing)))
        }
        ProviderConfig::GitHubActions { repository, environment, token_env_var } => {
            Ok(Box::new(github::GitHubProvider::new(
                repository.clone(), environment.clone(), token_env_var.clone(),
            )))
        }
        ProviderConfig::Vercel { project_id, team_id, target, token_env_var } => {
            Ok(Box::new(vercel::VercelProvider::new(
                project_id.clone(), team_id.clone(), target.clone(), token_env_var.clone(),
            )))
        }
        ProviderConfig::Aws { service, region, prefix, profile } => {
            let p = aws::AwsProvider::new(
                service.clone(), region.clone(), prefix.clone(), profile.clone(),
            ).await?;
            Ok(Box::new(p))
        }
        ProviderConfig::HashicorpVault { address, path, auth_method, token_env_var, role_id_env_var, secret_id_env_var } => {
            let p = vault::VaultProvider::new(
                address.clone(), path.clone(), auth_method.clone(),
                token_env_var.clone(), role_id_env_var.clone(), secret_id_env_var.clone(),
            ).await?;
            Ok(Box::new(p))
        }
        ProviderConfig::OnePassword { vault, host, token_env_var } => {
            let p = onepassword::OnePasswordProvider::new(
                host.clone(), vault.clone(), Some(token_env_var.clone()),
            )?;
            Ok(Box::new(p))
        }
        ProviderConfig::GitlabCi { base_url, project_id, group_id, environment, token_env_var } => {
            let p = gitlab::GitlabProvider::new(
                base_url.clone(), project_id.clone(), group_id.clone(),
                environment.clone(), Some(token_env_var.clone()),
            )?;
            Ok(Box::new(p))
        }
        ProviderConfig::Gcp { project, token_env_var } => {
            let p = gcp::GcpProvider::new(
                project.clone(), Some(token_env_var.clone()),
            ).await?;
            Ok(Box::new(p))
        }
        ProviderConfig::Azure { vault_name, tenant_id, client_id, client_secret_env_var } => {
            let p = azure::AzureProvider::new(
                vault_name.clone(), tenant_id.clone(), client_id.clone(),
                Some(client_secret_env_var.clone()),
            ).await?;
            Ok(Box::new(p))
        }
        ProviderConfig::Shell { name, push_command, pull_command, check_command, list_command, exists_command } => {
            Ok(Box::new(shell::ShellProvider::new(
                name.clone(),
                push_command.clone(),
                pull_command.clone(),
                check_command.clone(),
                list_command.clone(),
                exists_command.clone(),
            )))
        }
    }
}
MOD_EOF

echo "=== Part 1 files written ==="
echo ""
echo "Building (GCP + Azure registered)..."
cargo build 2>&1 | tail -5

echo ""
echo "=== Phase 3.2 Part 1 complete ==="
echo "Say 'next' for Part 2: Netlify + Kubernetes + tests + verification"
```

---

## Run It

```bash
bash phase3.2_part1.sh
```

Expected: `cargo build` succeeds with GCP and Azure providers compiled in.

---

## What's New in Part 1

### GCP Secret Manager (`src/providers/gcp.rs`)
- **Auth**: Reads `GCP_ACCESS_TOKEN` env var, falls back to GCE/GKE metadata server
- **Push**: Creates secret resource (idempotent, ignores 409), then adds a new version with base64-encoded payload
- **Pull**: Accesses `versions/latest`, decodes base64 payload
- **Delete**: Deletes the entire secret resource
- **List**: Lists secrets in project, filters by prefix
- **Capabilities**: Full (read, list, delete, scope, encryption)

### Azure Key Vault (`src/providers/azure.rs`)
- **Auth**: OAuth2 client-credentials flow (service principal → access token)
- **Push**: PUT secret value (Azure handles versioning automatically)
- **Pull**: GET latest secret version
- **Delete**: Soft-deletes (Azure default behavior)
- **List**: Lists secrets in vault, filters by prefix
- **Capabilities**: Full (read, list, delete, scope, encryption)

### Schema Variants Added
```yaml
# GCP
- type: gcp
  project: my-gcp-project
  token_env_var: GCP_ACCESS_TOKEN  # default

# Azure
- type: azure
  vault_name: my-keyvault
  tenant_id: xxx-xxx-xxx
  client_id: yyy-yyy-yyy
  client_secret_env_var: AZURE_CLIENT_SECRET  # default
```

---

Say **next** for Part 2: Netlify + Kubernetes Secrets + full test suite + final build verification.
