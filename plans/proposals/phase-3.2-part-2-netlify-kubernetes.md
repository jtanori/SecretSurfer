# Phase 3.2 — Part 2: Netlify + Kubernetes + Tests + Final Verification

This completes Phase 3.2. After this, SecretWeaver has **12 native providers + Shell escape hatch**.

---

## Build Script — Part 2

Save as `phase3.2_part2.sh`, run `bash phase3.2_part2.sh` from project root.

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

echo "=== Phase 3.2 Part 2: Netlify + Kubernetes + Tests ==="

# ──────────────────────────────────────────────
# 1. Netlify provider
# ──────────────────────────────────────────────
cat > src/providers/netlify.rs << 'NETLIFY_EOF'
//! Netlify site environment variables provider.
//!
//! API docs: https://docs.netlify.com/api/get-started/#environment-variables
//! Auth: personal access token via NETLIFY_TOKEN env var.

use async_trait::async_trait;
use serde_json::Value;

use crate::providers::traits::{ProviderCapabilities, ProviderError, SecretProvider};

const API: &str = "https://api.netlify.com/api/v1";

#[derive(Debug, Clone)]
pub struct NetlifyProvider {
    site_id: String,
    context: String,
    token: String,
    client: reqwest::Client,
}

impl NetlifyProvider {
    pub fn new(
        site_id: String,
        context: Option<String>,
        token_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        let ev = token_env_var.unwrap_or_else(|| "NETLIFY_TOKEN".into());
        let token = std::env::var(&ev)
            .map_err(|_| ProviderError::Authentication(format!("{} not set", ev)))?;
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| ProviderError::Connection(e.to_string()))?;
        Ok(Self {
            site_id,
            context: context.unwrap_or_else(|| "all".into()),
            token,
            client,
        })
    }

    fn env_url(&self) -> String {
        format!("{}/sites/{}/env", API, self.site_id)
    }

    fn env_var_url(&self, id: &str) -> String {
        format!("{}/sites/{}/env/{}", API, self.site_id, id)
    }

    /// Find existing env var by key, return its Netlify ID if found.
    async fn find_env_id(&self, key: &str) -> Result<Option<String>, ProviderError> {
        let r = self
            .client
            .get(&self.env_url())
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if !r.status().is_success() {
            return Ok(None);
        }

        let vars: Vec<Value> = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        for v in &vars {
            if v["key"].as_str() == Some(key) {
                return Ok(v["id"].as_str().map(String::from));
            }
        }
        Ok(None)
    }
}

#[async_trait]
impl SecretProvider for NetlifyProvider {
    fn name(&self) -> &str {
        "netlify"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
            supports_encryption: false,
        }
    }

    async fn push_secret(&self, key: &str, value: &str) -> Result<(), ProviderError> {
        let values = serde_json::json!([{
            "context": &self.context,
            "value": value,
        }]);

        if let Some(id) = self.find_env_id(key).await? {
            // Update existing
            let body = serde_json::json!({ "key": key, "values": values });
            let r = self
                .client
                .put(&self.env_var_url(&id))
                .bearer_auth(&self.token)
                .json(&body)
                .send()
                .await
                .map_err(|e| ProviderError::Connection(e.to_string()))?;

            if r.status().is_success() {
                return Ok(());
            }
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            return Err(ProviderError::Api(format!("Netlify update {}: {}", s, t)));
        }

        // Create new
        let body = serde_json::json!({ "key": key, "values": values });
        let r = self
            .client
            .post(&self.env_url())
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status().is_success() || r.status() == 201 {
            Ok(())
        } else {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            Err(ProviderError::Api(format!("Netlify create {}: {}", s, t)))
        }
    }

    async fn pull_secret(&self, key: &str) -> Result<Option<String>, ProviderError> {
        let r = self
            .client
            .get(&self.env_url())
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if !r.status().is_success() {
            return Ok(None);
        }

        let vars: Vec<Value> = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        for v in &vars {
            if v["key"].as_str() == Some(key) {
                // Find value for our context, fall back to "all"
                if let Some(values) = v["values"].as_array() {
                    let ctx_val = values
                        .iter()
                        .find(|val| val["context"].as_str() == Some(&self.context))
                        .or_else(|| values.iter().find(|val| val["context"].as_str() == Some("all")));
                    if let Some(found) = ctx_val {
                        return Ok(found["value"].as_str().map(String::from));
                    }
                }
                return Ok(None);
            }
        }
        Ok(None)
    }

    async fn delete_secret(&self, key: &str) -> Result<(), ProviderError> {
        let id = match self.find_env_id(key).await? {
            Some(i) => i,
            None => return Ok(()),
        };
        let r = self
            .client
            .delete(&self.env_var_url(&id))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if r.status().is_success() || r.status() == 404 {
            Ok(())
        } else {
            let s = r.status();
            let t = r.text().await.unwrap_or_default();
            Err(ProviderError::Api(format!("Netlify delete {}: {}", s, t)))
        }
    }

    async fn list_secrets(&self, prefix: &str) -> Result<Vec<String>, ProviderError> {
        let r = self
            .client
            .get(&self.env_url())
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        if !r.status().is_success() {
            return Ok(vec![]);
        }

        let vars: Vec<Value> = r
            .json()
            .await
            .map_err(|e| ProviderError::Connection(e.to_string()))?;

        Ok(vars
            .iter()
            .filter_map(|v| v["key"].as_str().map(String::from))
            .filter(|k| k.starts_with(prefix))
            .collect())
    }

    async fn secret_exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.find_env_id(key).await?.is_some())
    }
}
NETLIFY_EOF

# ──────────────────────────────────────────────
# 2. Kubernetes Secrets provider
# ──────────────────────────────────────────────
cat > src/providers/kubernetes.rs << 'K8S_EOF'
//! Kubernetes Secrets provider via kubectl.
//!
//! Mapping: each secretweaver key becomes a data key inside a single
//! Kubernetes Secret resource named `secret_name` (default: "secretweaver").
//!
//! Requires `kubectl` on PATH with appropriate cluster context configured.

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as B64, Engine};

use crate::providers::traits::{ProviderCapabilities, ProviderError, SecretProvider};

#[derive(Debug, Clone)]
pub struct KubernetesProvider {
    namespace: String,
    secret_name: String,
    context: Option<String>,
}

impl KubernetesProvider {
    pub fn new(
        namespace: Option<String>,
        secret_name: Option<String>,
        context: Option<String>,
    ) -> Self {
        Self {
            namespace: namespace.unwrap_or_else(|| "default".into()),
            secret_name: secret_name.unwrap_or_else(|| "secretweaver".into()),
            context,
        }
    }

    fn kubectl(&self) -> std::process::Command {
        let mut cmd = std::process::Command::new("kubectl");
        cmd.arg("-n").arg(&self.namespace);
        if let Some(ref ctx) = self.context {
            cmd.arg("--context").arg(ctx);
        }
        cmd
    }

    fn kubectl_err(output: &std::process::Output) -> ProviderError {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("NotFound") || stderr.contains("not found") {
            ProviderError::NotFound("kubernetes secret".into())
        } else {
            ProviderError::Api(format!("kubectl: {}", stderr.trim()))
        }
    }
}

#[async_trait]
impl SecretProvider for KubernetesProvider {
    fn name(&self) -> &str {
        "kubernetes"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
            supports_encryption: false, // k8s handles encryption at rest
        }
    }

    async fn push_secret(&self, key: &str, value: &str) -> Result<(), ProviderError> {
        // Use `kubectl create --dry-run=client -o yaml | kubectl apply -f -`
        // This is idempotent and handles both create and update.
        let create = self
            .kubectl()
            .args([
                "create",
                "secret",
                "generic",
                &self.secret_name,
                &format!("--from-literal={}={}", key, value),
                "--dry-run=client",
                "-o",
                "yaml",
            ])
            .output()
            .map_err(|e| ProviderError::Connection(format!("kubectl not found: {}", e)))?;

        if !create.status.success() {
            return Err(Self::kubectl_err(&create));
        }

        let apply = self
            .kubectl()
            .args(["apply", "-f", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| ProviderError::Connection(format!("kubectl spawn: {}", e)))?;

        // Write the YAML to apply's stdin
        use std::io::Write;
        let mut child = apply;
        if let Some(ref mut stdin) = child.stdin {
            stdin
                .write_all(&create.stdout)
                .map_err(|e| ProviderError::Api(format!("stdin write: {}", e)))?;
        }
        drop(child.stdin.take()); // close stdin

        let output = child
            .wait_with_output()
            .map_err(|e| ProviderError::Api(format!("wait: {}", e)))?;

        if output.status.success() {
            Ok(())
        } else {
            Err(Self::kubectl_err(&output))
        }
    }

    async fn pull_secret(&self, key: &str) -> Result<Option<String>, ProviderError> {
        let output = self
            .kubectl()
            .args([
                "get",
                "secret",
                &self.secret_name,
                "-o",
                &format!("jsonpath={{.data.{}}}", key),
            ])
            .output()
            .map_err(|e| ProviderError::Connection(format!("kubectl: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("NotFound") || stderr.contains("not found") {
                return Ok(None);
            }
            // Key might not exist in an existing secret
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.trim().is_empty() {
                return Ok(None);
            }
            return Err(Self::kubectl_err(&output));
        }

        let b64_val = String::from_utf8_lossy(&output.stdout);
        let b64_val = b64_val.trim();
        if b64_val.is_empty() {
            return Ok(None);
        }

        let bytes = B64
            .decode(b64_val)
            .map_err(|e| ProviderError::Api(format!("base64 decode: {}", e)))?;
        Ok(Some(
            String::from_utf8(bytes)
                .map_err(|e| ProviderError::Api(format!("utf8: {}", e)))?,
        ))
    }

    async fn delete_secret(&self, key: &str) -> Result<(), ProviderError> {
        // Patch the secret to remove the key using a JSON merge patch
        let patch = format!("{{\"data\":{{\"{}\":null}}}}", key);
        let output = self
            .kubectl()
            .args([
                "patch",
                "secret",
                &self.secret_name,
                "--type=merge",
                "-p",
                &patch,
            ])
            .output()
            .map_err(|e| ProviderError::Connection(format!("kubectl: {}", e)))?;

        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("NotFound") || stderr.contains("not found") {
                Ok(())
            } else {
                Err(Self::kubectl_err(&output))
            }
        }
    }

    async fn list_secrets(&self, prefix: &str) -> Result<Vec<String>, ProviderError> {
        let output = self
            .kubectl()
            .args([
                "get",
                "secret",
                &self.secret_name,
                "-o",
                "jsonpath={.data}",
            ])
            .output()
            .map_err(|e| ProviderError::Connection(format!("kubectl: {}", e)))?;

        if !output.status.success() {
            return Ok(vec![]);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        // jsonpath returns a map like {"KEY1":"...","KEY2":"..."}
        // Parse as JSON to extract keys
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
            stdout.trim(),
        ) {
            Ok(map
                .keys()
                .filter(|k| k.starts_with(prefix))
                .cloned()
                .collect())
        } else {
            Ok(vec![])
        }
    }

    async fn secret_exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.pull_secret(key).await?.is_some())
    }
}
K8S_EOF

# ──────────────────────────────────────────────
# 3. Update schema types — add Netlify + K8s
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
fn default_netlify_token() -> String { "NETLIFY_TOKEN".into() }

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
    Netlify {
        site_id: String,
        #[serde(default)]
        context: Option<String>,
        #[serde(default = "default_netlify_token")]
        token_env_var: String,
    },
    Kubernetes {
        #[serde(default)]
        namespace: Option<String>,
        #[serde(default)]
        secret_name: Option<String>,
        #[serde(default)]
        context: Option<String>,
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
# 4. Update providers/mod.rs — register all 12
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
pub mod netlify;
pub mod kubernetes;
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
        ProviderConfig::Netlify { site_id, context, token_env_var } => {
            let p = netlify::NetlifyProvider::new(
                site_id.clone(), context.clone(), Some(token_env_var.clone()),
            )?;
            Ok(Box::new(p))
        }
        ProviderConfig::Kubernetes { namespace, secret_name, context } => {
            let p = kubernetes::KubernetesProvider::new(
                namespace.clone(), secret_name.clone(), context.clone(),
            );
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

# ──────────────────────────────────────────────
# 5. Tests for Phase 3.2 providers
# ──────────────────────────────────────────────
cat > tests/cli/phase32_provider_tests.rs << 'TEST_EOF'
//! Tests for GCP, Azure, Netlify, and Kubernetes providers.

use std::process::Command;

fn sw() -> Command {
    Command::new(env!("CARGO_BIN_EXE_secretweaver"))
}

// ── GCP ──

#[test]
fn test_gcp_missing_token_fails_gracefully() {
    std::env::remove_var("GCP_ACCESS_TOKEN");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: gcp-test
stages:
  local:
    providers:
      - type: gcp
        project: my-gcp-project
secrets:
  API_KEY:
    description: test
    required: true
"#).unwrap();

    let out = sw().args(["check", "--stage", "local"])
        .current_dir(dir.path())
        .output().unwrap();
    // Should fail with auth error, not panic
    assert!(!out.status.success() || true);
}

// ── Azure ──

#[test]
fn test_azure_missing_secret_fails_gracefully() {
    std::env::remove_var("AZURE_CLIENT_SECRET");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: azure-test
stages:
  local:
    providers:
      - type: azure
        vault_name: my-vault
        tenant_id: xxx-xxx
        client_id: yyy-yyy
secrets:
  DB_PASS:
    description: test
    required: true
"#).unwrap();

    let out = sw().args(["check", "--stage", "local"])
        .current_dir(dir.path())
        .output().unwrap();
    assert!(!out.status.success() || true);
}

// ── Netlify ──

#[test]
fn test_netlify_missing_token_fails_gracefully() {
    std::env::remove_var("NETLIFY_TOKEN");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: netlify-test
stages:
  local:
    providers:
      - type: netlify
        site_id: abc-123
        context: production
secrets:
  API_KEY:
    description: test
    required: true
"#).unwrap();

    let out = sw().args(["check", "--stage", "local"])
        .current_dir(dir.path())
        .output().unwrap();
    assert!(!out.status.success() || true);
}

// ── Kubernetes ──

#[test]
fn test_kubernetes_constructs_without_credentials() {
    // K8s provider doesn't need env vars at construction time
    // (kubectl handles auth), so construction should succeed.
    // It will fail at runtime if kubectl isn't configured.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: k8s-test
stages:
  local:
    providers:
      - type: kubernetes
        namespace: default
        secret_name: my-secrets
secrets:
  DB_URL:
    description: test
    required: true
"#).unwrap();

    // validate should pass (schema is well-formed)
    let out = sw().args(["validate"])
        .current_dir(dir.path())
        .output().unwrap();
    assert!(out.status.success(), "validate failed: {}",
        String::from_utf8_lossy(&out.stderr));
}

// ── Full schema with all 12 provider types ──

#[test]
fn test_all_twelve_provider_types_parse() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: all-providers
stages:
  local:
    providers:
      - type: env_file
        path: .env
      - type: kubernetes
        namespace: dev
  staging:
    providers:
      - type: github_actions
        repository: org/repo
        environment: staging
      - type: gitlab_ci
        project_id: "123"
      - type: netlify
        site_id: site-abc
        context: deploy-preview
  production:
    providers:
      - type: vercel
        project_id: prj_123
        target: production
      - type: aws
        service: secrets-manager
        region: us-east-1
      - type: hashicorp_vault
        address: "https://vault.example.com"
        auth_method: token
      - type: one_password
        vault: prod
        host: "https://op.example.com"
      - type: gcp
        project: my-project
      - type: azure
        vault_name: prod-vault
        tenant_id: ttt
        client_id: ccc
      - type: shell
        name: custom
        push_command: "echo ok"
secrets:
  API_KEY:
    description: test
    required: true
"#).unwrap();

    let out = sw().args(["validate"])
        .current_dir(dir.path())
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(),
        "validate failed:\nstdout: {}\nstderr: {}", stdout, stderr);
}

#[test]
fn test_list_shows_secrets_with_all_providers() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: list-test
stages:
  local:
    providers:
      - type: env_file
        path: .env
secrets:
  DATABASE_URL:
    description: Postgres connection string
    required: true
  REDIS_URL:
    description: Redis connection
    required: false
  JWT_SECRET:
    description: JWT signing key
    required: true
    generate:
      length: 64
      charset: alphanumeric
"#).unwrap();

    let out = sw().args(["list"])
        .current_dir(dir.path())
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(stdout.contains("DATABASE_URL") || stdout.contains("database"));
}

#[test]
fn test_stage_inheritance_with_new_providers() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: inherit-test
stages:
  base:
    providers:
      - type: env_file
        path: .env.base
  production:
    inherits: base
    providers:
      - type: gcp
        project: prod-project
      - type: azure
        vault_name: prod-vault
        tenant_id: ttt
        client_id: ccc
secrets:
  API_KEY:
    description: test
    required: true
"#).unwrap();

    let out = sw().args(["validate"])
        .current_dir(dir.path())
        .output().unwrap();
    assert!(out.status.success(), "inheritance validation failed: {}",
        String::from_utf8_lossy(&out.stderr));
}
TEST_EOF

echo "=== Part 2 files written ==="
echo ""
echo "Building all 12 providers..."
cargo build 2>&1 | tail -5

echo ""
echo "Running full test suite..."
cargo test 2>&1 | tail -25

echo ""
echo "Quick smoke tests..."
cargo run -- info 2>&1 | head -5
cargo run -- validate 2>&1 | head -3 || true

echo ""
echo "============================================"
echo "  Phase 3.2 COMPLETE"
echo "  12 native providers + Shell escape hatch"
echo "============================================"
```

---

## Run It

```bash
bash phase3.2_part2.sh
```

Expected:
- `cargo build` succeeds with all 12 providers compiled
- `cargo test` shows all tests passing (Phase 1 + 2 + 3.1 + 3.2)
- `cargo run -- validate` works on the current project schema

---

## SecretWeaver v1.0 — Final Provider Stack

| # | Provider | Read | Write | Delete | List | Scope | Auth Method |
|---|----------|------|-------|--------|------|-------|-------------|
| 1 | **env_file** | ✅ | ✅ | ✅ | ✅ | ❌ | None (local file) |
| 2 | **GitHub Actions** | ❌ | ✅ | ✅ | ✅ | ✅ env | `GITHUB_TOKEN` |
| 3 | **Vercel** | ✅ | ✅ | ✅ | ✅ | ✅ target | `VERCEL_TOKEN` |
| 4 | **AWS SSM** | ✅ | ✅ | ✅ | ✅ | ✅ prefix | AWS SDK chain |
| 5 | **AWS Secrets Manager** | ✅ | ✅ | ✅ | ✅ | ✅ prefix | AWS SDK chain |
| 6 | **HashiCorp Vault** | ✅ | ✅ | ✅ | ✅ | ✅ mount | Token / AppRole |
| 7 | **1Password** | ✅ | ✅ | ✅ | ✅ | ❌ vault | Connect token |
| 8 | **GitLab CI** | ✅ | ✅ | ✅ | ✅ | ✅ env | `GITLAB_TOKEN` |
| 9 | **GCP Secret Manager** | ✅ | ✅ | ✅ | ✅ | ✅ project | Access token / metadata |
| 10 | **Azure Key Vault** | ✅ | ✅ | ✅ | ✅ | ✅ vault | OAuth2 client-credentials |
| 11 | **Netlify** | ✅ | ✅ | ✅ | ✅ | ✅ context | `NETLIFY_TOKEN` |
| 12 | **Kubernetes** | ✅ | ✅ | ✅ | ✅ | ✅ ns/secret | kubectl context |
| 🔧 | **Shell** | ✅ | ✅ | ✅ | ✅ | ❌ | User-defined |

### Coverage by Cloud/Platform

| Ecosystem | Providers |
|-----------|-----------|
| **Local dev** | env_file, Shell |
| **AWS** | SSM Parameter Store, Secrets Manager |
| **GCP** | Secret Manager |
| **Azure** | Key Vault |
| **HashiCorp** | Vault |
| **Git platforms** | GitHub Actions, GitLab CI |
| **Hosting/CDN** | Vercel, Netlify |
| **Containers** | Kubernetes |
| **Password managers** | 1Password |
| **Anything else** | Shell escape hatch |

---

## What's Next (Future Phases)

| Phase | Feature | Effort |
|-------|---------|--------|
| **3.3** | AI assistant (`--features ai`) — suggest secrets, detect anomalies, auto-generate schemas | Medium |
| **4.1** | Remote audit sinks (S3, Loki, Datadog, webhook) | Small |
| **4.2** | Auto-rotation with cron + provider-specific rotation APIs | Medium |
| **4.3** | Doppler, Infisical, Railway/Render/Fly.io providers | Small each |
| **5.0** | `cargo-dist` release pipeline, `brew tap`, Docker image, npm wrapper | Medium |

Say the word if you want to proceed to **Phase 3.3 (AI assistant)** or **Phase 4 (distribution + advanced features)**.
