# SecretWeaver — Provider Plugin System, Distribution & Usage Guide

---

## Part 1: Provider Plugin System (Deep Dive)

### 1.1 Architecture Overview

The provider system is the backbone of SecretWeaver's agnosticism (requirement #6). It's designed in three layers so that you never hit a wall where "SecretWeaver doesn't support my tool."

```
┌─────────────────────────────────────────────────────────────────────┐
│                        SecretWeaver Engine                          │
│  (schema parser, validator, dependency graph, push/pull orchestrator)│
├─────────────────────────────────────────────────────────────────────┤
│                      Provider Registry                              │
│  ┌──────────────────────────────────────────────────────────────┐   │
│  │  resolve(config: &ProviderConfig) → Box<dyn SecretProvider>  │   │
│  └──────────────────────────────────────────────────────────────┘   │
├──────────────┬──────────────────┬───────────────────────────────────┤
│   Layer 1    │    Layer 2       │          Layer 3                  │
│  Built-in    │   Shell/CLI      │        WASM Plugins               │
│  (compiled)  │   (config-driven)│        (runtime-loaded)           │
├──────────────┼──────────────────┼───────────────────────────────────┤
│ • env_file   │ • 1Password CLI  │ • Custom Rust/Wasm plugins        │
│ • github     │ • Doppler        │ • Community-contributed           │
│ • aws_sm     │ • Infisical      │ • Enterprise-specific backends    │
│ • vault      │ • `gcloud`       │                                   │
│ • vercel     │ • `az` (Azure)   │                                   │
│ • gitlab     │ • Any CLI tool   │                                   │
└──────────────┴──────────────────┴───────────────────────────────────┘
```

**Key insight**: Layer 2 (Shell/CLI) is the most important layer for your agnosticism requirement. It means SecretWeaver can work with *any* secret management tool that has a CLI, without us writing a single line of integration code.

---

### 1.2 The Provider Trait (Refined)

```rust
// src/providers/traits.rs

use async_trait::async_trait;
use std::collections::HashMap;

// ─── Core Types ────────────────────────────────────────────────────

/// A secret value with metadata
#[derive(Debug, Clone)]
pub struct SecretValue {
    pub key: String,
    pub value: String,
    pub metadata: HashMap<String, String>,
}

/// Result of a write operation
#[derive(Debug, Clone, PartialEq)]
pub enum WriteResult {
    Created,
    Updated,
    Unchanged,
    Skipped { reason: String },
}

/// Result of a delete operation
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteResult {
    Deleted,
    NotFound,
}

/// What a provider can and cannot do
#[derive(Debug, Clone)]
pub struct ProviderCapabilities {
    /// Can this provider read secret values back?
    /// (GitHub Actions cannot — it's write-only)
    pub can_read_values: bool,

    /// Can this provider list existing keys?
    pub can_list_keys: bool,

    /// Can this provider delete secrets?
    pub can_delete: bool,

    /// Does this provider support scoping?
    /// (e.g., GitHub: repo vs environment; Vercel: production vs preview)
    pub supports_scoping: bool,

    /// Available scopes (if supports_scoping is true)
    pub available_scopes: Vec<String>,

    /// Does this provider support batch writes natively?
    pub supports_batch_write: bool,

    /// Maximum secret value length (if any)
    pub max_value_length: Option<usize>,

    /// Maximum key length (if any)
    pub max_key_length: Option<usize>,

    /// Allowed characters in key names
    pub key_name_pattern: Option<String>,
}

impl Default for ProviderCapabilities {
    fn default() -> Self {
        Self {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: false,
            available_scopes: vec![],
            supports_batch_write: false,
            max_value_length: None,
            max_key_length: None,
            key_name_pattern: None,
        }
    }
}

/// Health status of a provider
#[derive(Debug, Clone)]
pub struct HealthStatus {
    pub healthy: bool,
    pub message: String,
    pub details: HashMap<String, String>,
}

// ─── The Core Trait ────────────────────────────────────────────────

#[async_trait]
pub trait SecretProvider: Send + Sync {
    /// Human-readable provider name (e.g., "GitHub Actions", ".env file")
    fn name(&self) -> &str;

    /// Machine-readable provider type (e.g., "github_actions", "env_file")
    fn provider_type(&self) -> &str;

    /// What can this provider do?
    fn capabilities(&self) -> ProviderCapabilities;

    /// Check if the provider is reachable and authenticated.
    /// Should be fast (< 2 seconds).
    async fn health_check(&self) -> Result<HealthStatus, ProviderError>;

    /// Read a single secret's value.
    /// Returns Ok(None) if the key doesn't exist.
    /// Returns Err if the provider can't read values (e.g., GitHub).
    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError>;

    /// Read all secrets.
    /// If can_read_values is false, values will be "***" placeholders.
    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError>;

    /// Write a single secret.
    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError>;

    /// Write multiple secrets. Providers can override for batch optimization.
    async fn set_many(
        &self,
        secrets: &[(&str, &str)],
    ) -> Result<Vec<(String, WriteResult)>, ProviderError> {
        // Default: sequential writes
        let mut results = Vec::with_capacity(secrets.len());
        for (key, value) in secrets {
            let result = self.set(key, value).await?;
            results.push((key.to_string(), result));
        }
        Ok(results)
    }

    /// Delete a secret.
    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError>;

    /// Check if a key exists (without reading the value).
    async fn exists(&self, key: &str) -> Result<bool, ProviderError>;

    /// List all key names (without values).
    async fn list_keys(&self) -> Result<Vec<String>, ProviderError>;

    /// Apply a scope to this provider, returning a scoped version.
    /// Used for providers like GitHub that support environment-level secrets.
    /// Default implementation returns an error if scoping isn't supported.
    fn with_scope(&self, _scope: &str) -> Result<Box<dyn SecretProvider>, ProviderError> {
        Err(ProviderError::Unsupported(
            "This provider does not support scoping".into(),
        ))
    }
}

// ─── Error Type ────────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("Authentication failed: {0}")]
    Auth(String),

    #[error("Permission denied: {0}")]
    Permission(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Rate limited (retry after {retry_after}s): {message}")]
    RateLimited { retry_after: u64, message: String },

    #[error("Operation not supported: {0}")]
    Unsupported(String),

    #[error("Validation failed: {0}")]
    Validation(String),

    #[error("Timeout after {0}s")]
    Timeout(u64),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Provider error: {0}")]
    Other(String),
}
```

---

### 1.3 Provider Registry

The registry maps provider type strings (from the YAML config) to factory functions.

```rust
// src/providers/registry.rs

use std::collections::HashMap;
use std::sync::Arc;
use crate::schema::types::ProviderConfig;
use super::traits::*;

/// Type alias for provider factory functions
type ProviderFactory = Box<
    dyn Fn(&ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError> + Send + Sync
>;

/// The registry holds all known provider types and their factories
pub struct ProviderRegistry {
    factories: HashMap<String, ProviderFactory>,
}

impl ProviderRegistry {
    /// Create a registry with all built-in providers
    pub fn with_builtins() -> Self {
        let mut registry = Self {
            factories: HashMap::new(),
        };

        // Layer 1: Built-in providers
        registry.register("env_file", |config| {
            match config {
                ProviderConfig::EnvFile { path, create_if_missing } => {
                    Ok(Box::new(super::env_file::EnvFileProvider::new(
                        path.clone(),
                        *create_if_missing,
                    )))
                }
                _ => Err(ProviderError::Validation("Wrong config type for env_file".into())),
            }
        });

        registry.register("github_actions", |config| {
            match config {
                ProviderConfig::GitHubActions {
                    repository,
                    environment,
                    token_env_var,
                } => Ok(Box::new(super::github::GitHubActionsProvider::new(
                    repository.clone(),
                    environment.clone(),
                    token_env_var.clone(),
                )?)),
                _ => Err(ProviderError::Validation("Wrong config type".into())),
            }
        });

        registry.register("aws_secrets_manager", |config| {
            match config {
                ProviderConfig::AwsSecretsManager { region, prefix, profile } => {
                    Ok(Box::new(super::aws_sm::AwsSecretsManagerProvider::new(
                        region.clone(),
                        prefix.clone(),
                        profile.clone(),
                    )?))
                }
                _ => Err(ProviderError::Validation("Wrong config type".into())),
            }
        });

        registry.register("hashicorp_vault", |config| {
            match config {
                ProviderConfig::HashiCorpVault { address, path, auth_method } => {
                    Ok(Box::new(super::vault::VaultProvider::new(
                        address.clone(),
                        path.clone(),
                        auth_method.clone(),
                    )?))
                }
                _ => Err(ProviderError::Validation("Wrong config type".into())),
            }
        });

        registry.register("vercel", |config| {
            match config {
                ProviderConfig::Vercel { project_id, team_id, target } => {
                    Ok(Box::new(super::vercel::VercelProvider::new(
                        project_id.clone(),
                        team_id.clone(),
                        target.clone(),
                    )?))
                }
                _ => Err(ProviderError::Validation("Wrong config type".into())),
            }
        });

        // Layer 2: Shell provider (always available)
        registry.register("shell", |config| {
            match config {
                ProviderConfig::Shell {
                    push_command,
                    pull_command,
                    check_command,
                } => Ok(Box::new(super::shell::ShellProvider::new(
                    push_command.clone(),
                    pull_command.clone(),
                    check_command.clone(),
                ))),
                _ => Err(ProviderError::Validation("Wrong config type".into())),
            }
        });

        registry
    }

    /// Register a custom provider factory
    pub fn register<F>(&mut self, type_name: &str, factory: F)
    where
        F: Fn(&ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError>
            + Send
            + Sync
            + 'static,
    {
        self.factories
            .insert(type_name.to_string(), Box::new(factory));
    }

    /// Resolve a provider from its configuration
    pub fn resolve(
        &self,
        config: &ProviderConfig,
    ) -> Result<Box<dyn SecretProvider>, ProviderError> {
        let type_name = config.type_name();

        match self.factories.get(type_name) {
            Some(factory) => factory(config),
            None => Err(ProviderError::Unsupported(format!(
                "Unknown provider type '{}'. Available: {}",
                type_name,
                self.available_types().join(", ")
            ))),
        }
    }

    /// List all registered provider types
    pub fn available_types(&self) -> Vec<String> {
        let mut types: Vec<String> = self.factories.keys().cloned().collect();
        types.sort();
        types
    }
}

// Helper to extract type name from the enum
impl ProviderConfig {
    pub fn type_name(&self) -> &str {
        match self {
            ProviderConfig::EnvFile { .. } => "env_file",
            ProviderConfig::GitHubActions { .. } => "github_actions",
            ProviderConfig::AwsSecretsManager { .. } => "aws_secrets_manager",
            ProviderConfig::HashiCorpVault { .. } => "hashicorp_vault",
            ProviderConfig::Vercel { .. } => "vercel",
            ProviderConfig::Shell { .. } => "shell",
        }
    }
}
```

---

### 1.4 The Shell Provider — The Key to Agnosticism

This is the most important provider for your requirement #6 ("should not care if you want to use .env files or other secret handling mechanisms"). The shell provider lets users wrap **any** CLI tool.

#### 1.4.1 Schema Configuration

```yaml
# secretweaver.yaml — Using the shell provider with 1Password CLI
stages:
  production:
    providers:
      - type: shell
        name: "1password"
        # Commands use template variables:
        #   {{key}}     — the secret key name
        #   {{value}}   — the secret value (for push)
        #   {{stage}}   — the current stage name
        #   {{scope}}   — the scope (if any)
        push_command: >
          op item edit "secretweaver/{{stage}}/{{key}}"
          value="{{value}}"
          --vault "Production"
        pull_command: >
          op read "op://Production/secretweaver/{{stage}}/{{key}}"
        check_command: >
          op item get "secretweaver/{{stage}}/{{key}}"
          --vault "Production" --format json
        list_command: >
          op item list --vault "Production"
          --tags "secretweaver/{{stage}}"
          --format json | jq -r '.[].title'
        exists_command: >
          op item get "secretweaver/{{stage}}/{{key}}"
          --vault "Production" 2>/dev/null && echo "true" || echo "false"

# Using the shell provider with Doppler
  staging:
    providers:
      - type: shell
        name: "doppler"
        push_command: "doppler secrets set {{key}}='{{value}}' --config {{stage}}"
        pull_command: "doppler secrets get {{key}} --plain --config {{stage}}"
        list_command: "doppler secrets --config {{stage}} --json | jq -r 'keys[]'"
        exists_command: "doppler secrets get {{key}} --config {{stage}} >/dev/null 2>&1 && echo true || echo false"

# Using the shell provider with a custom script
  local:
    providers:
      - type: shell
        name: "custom-vault"
        push_command: "./scripts/vault-set.sh {{key}} {{value}} {{stage}}"
        pull_command: "./scripts/vault-get.sh {{key}} {{stage}}"
        list_command: "./scripts/vault-list.sh {{stage}}"
```

#### 1.4.2 Implementation

```rust
// src/providers/shell.rs

use async_trait::async_trait;
use std::collections::HashMap;
use tokio::process::Command;

use super::traits::*;

pub struct ShellProvider {
    name: String,
    push_command: String,
    pull_command: String,
    check_command: Option<String>,
    list_command: Option<String>,
    exists_command: Option<String>,
}

impl ShellProvider {
    pub fn new(
        push_command: String,
        pull_command: String,
        check_command: Option<String>,
    ) -> Self {
        Self {
            name: "shell".to_string(),
            push_command,
            pull_command,
            check_command,
            list_command: None,
            exists_command: None,
        }
    }

    pub fn with_all_commands(
        name: String,
        push_command: String,
        pull_command: String,
        check_command: Option<String>,
        list_command: Option<String>,
        exists_command: Option<String>,
    ) -> Self {
        Self {
            name,
            push_command,
            pull_command,
            check_command,
            list_command,
            exists_command,
        }
    }

    /// Replace template variables in a command string
    fn render_command(
        &self,
        template: &str,
        key: Option<&str>,
        value: Option<&str>,
        stage: Option<&str>,
        scope: Option<&str>,
    ) -> String {
        let mut cmd = template.to_string();

        if let Some(k) = key {
            cmd = cmd.replace("{{key}}", k);
        }
        if let Some(v) = value {
            // Escape single quotes in values to prevent shell injection
            let escaped = v.replace('\'', "'\\''");
            cmd = cmd.replace("{{value}}", &escaped);
        }
        if let Some(s) = stage {
            cmd = cmd.replace("{{stage}}", s);
        }
        if let Some(s) = scope {
            cmd = cmd.replace("{{scope}}", s);
        }

        cmd
    }

    /// Execute a shell command and return stdout
    async fn exec(&self, command: &str) -> Result<String, ProviderError> {
        let output = Command::new("sh")
            .arg("-c")
            .arg(command)
            .output()
            .await
            .map_err(|e| ProviderError::Other(format!("Failed to execute command: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProviderError::Other(format!(
                "Command failed (exit {}): {}",
                output.status.code().unwrap_or(-1),
                stderr.trim()
            )));
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

#[async_trait]
impl SecretProvider for ShellProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn provider_type(&self) -> &str {
        "shell"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: self.list_command.is_some(),
            can_delete: false, // Shell providers don't have a standard delete
            supports_scoping: false,
            available_scopes: vec![],
            supports_batch_write: false,
            max_value_length: None,
            max_key_length: None,
            key_name_pattern: None,
        }
    }

    async fn health_check(&self) -> Result<HealthStatus, ProviderError> {
        match &self.check_command {
            Some(cmd) => {
                // Run check with a dummy key to see if the tool is available
                let rendered = self.render_command(cmd, Some("__health_check__"), None, None, None);
                match self.exec(&rendered).await {
                    Ok(_) => Ok(HealthStatus {
                        healthy: true,
                        message: "Shell provider is reachable".into(),
                        details: HashMap::new(),
                    }),
                    Err(e) => Ok(HealthStatus {
                        healthy: false,
                        message: format!("Health check failed: {}", e),
                        details: HashMap::new(),
                    }),
                }
            }
            None => Ok(HealthStatus {
                healthy: true,
                message: "No health check configured; assuming healthy".into(),
                details: HashMap::new(),
            }),
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let cmd = self.render_command(&self.pull_command, Some(key), None, None, None);
        match self.exec(&cmd).await {
            Ok(value) => {
                if value.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(SecretValue {
                        key: key.to_string(),
                        value,
                        metadata: HashMap::new(),
                    }))
                }
            }
            Err(_) => Ok(None), // Treat command failure as "not found"
        }
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.list_keys().await?;
        let mut secrets = Vec::new();
        for key in keys {
            if let Some(secret) = self.get(&key).await? {
                secrets.push(secret);
            }
        }
        Ok(secrets)
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let cmd = self.render_command(&self.push_command, Some(key), Some(value), None, None);
        self.exec(&cmd).await?;
        Ok(WriteResult::Created) // Shell providers can't distinguish create vs update
    }

    async fn delete(&self, _key: &str) -> Result<DeleteResult, ProviderError> {
        Err(ProviderError::Unsupported(
            "Shell provider does not support delete. \
             Add a delete_command to your schema if your tool supports it."
                .into(),
        ))
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        match &self.exists_command {
            Some(cmd) => {
                let rendered = self.render_command(cmd, Some(key), None, None, None);
                let output = self.exec(&rendered).await?;
                Ok(output == "true" || output == "1" || output == "yes")
            }
            None => {
                // Fallback: try to get the value
                Ok(self.get(key).await?.is_some())
            }
        }
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        match &self.list_command {
            Some(cmd) => {
                let rendered = self.render_command(cmd, None, None, None, None);
                let output = self.exec(&rendered).await?;
                Ok(output
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect())
            }
            None => Err(ProviderError::Unsupported(
                "No list_command configured for this shell provider".into(),
            )),
        }
    }
}
```

#### 1.4.3 Security Considerations for Shell Provider

```rust
// src/providers/shell/security.rs

/// Validate that a shell command template doesn't contain dangerous patterns
pub fn validate_shell_template(template: &str) -> Result<(), String> {
    let dangerous_patterns = [
        "rm -rf",
        "curl | sh",
        "wget | sh",
        "eval ",
        "$(curl",
        "`curl",
        "nc -e",
        "bash -i",
    ];

    for pattern in &dangerous_patterns {
        if template.to_lowercase().contains(pattern) {
            return Err(format!(
                "Shell command contains potentially dangerous pattern: '{}'. \
                 If this is intentional, use --allow-unsafe-shell-commands.",
                pattern
            ));
        }
    }

    Ok(())
}

/// Sanitize a value before inserting it into a shell command
pub fn sanitize_for_shell(value: &str) -> String {
    // Remove null bytes and control characters
    value
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}
```

---

### 1.5 Built-in Provider Implementation Pattern

Every built-in provider follows the same structure. Here's the pattern using GitHub Actions as the example:

```rust
// src/providers/github.rs

use async_trait::async_trait;
use reqwest::Client;
use std::collections::HashMap;

use super::traits::*;

pub struct GitHubActionsProvider {
    client: Client,
    owner: String,
    repo: String,
    environment: Option<String>,
    token: String,
}

impl GitHubActionsProvider {
    pub fn new(
        repository: String,
        environment: Option<String>,
        token_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        let env_var = token_env_var.as_deref().unwrap_or("GITHUB_TOKEN");
        let token = std::env::var(env_var).map_err(|_| {
            ProviderError::Auth(format!("{} not set in environment", env_var))
        })?;

        let parts: Vec<&str> = repository.splitn(2, '/').collect();
        if parts.len() != 2 {
            return Err(ProviderError::Validation(
                "Repository must be in 'owner/repo' format".into(),
            ));
        }

        Ok(Self {
            client: Client::builder()
                .user_agent("SecretWeaver/1.0")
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
}

#[async_trait]
impl SecretProvider for GitHubActionsProvider {
    fn name(&self) -> &str {
        "GitHub Actions"
    }

    fn provider_type(&self) -> &str {
        "github_actions"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: false,  // ← GitHub never reveals secret values
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
            available_scopes: vec!["repository".into(), "environment".into()],
            supports_batch_write: false,
            max_value_length: Some(65536),  // GitHub's limit
            max_key_length: Some(64),
            key_name_pattern: Some("^[A-Z][A-Z0-9_]*$".into()),
        }
    }

    async fn health_check(&self) -> Result<HealthStatus, ProviderError> {
        let url = format!("{}/public-key", self.api_base());
        let resp = self.client
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        match resp.status().as_u16() {
            200 => Ok(HealthStatus {
                healthy: true,
                message: format!(
                    "Authenticated to {}/{} ({})",
                    self.owner,
                    self.repo,
                    self.environment.as_deref().unwrap_or("repo-level")
                ),
                details: HashMap::from([
                    ("scope".into(), self.environment.clone().unwrap_or("repository".into())),
                ]),
            }),
            401 | 403 => Err(ProviderError::Auth("Invalid or expired token".into())),
            404 => Err(ProviderError::NotFound(
                "Repository or environment not found".into(),
            )),
            status => Err(ProviderError::Other(format!("HTTP {}", status))),
        }
    }

    async fn get(&self, _key: &str) -> Result<Option<SecretValue>, ProviderError> {
        Err(ProviderError::Unsupported(
            "GitHub Actions secrets are write-only. \
             Use `exists` to check presence or `list_keys` to see what's set."
                .into(),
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
        // 1. Validate key name
        let caps = self.capabilities();
        if let Some(pattern) = &caps.key_name_pattern {
            let re = regex::Regex::new(pattern).unwrap();
            if !re.is_match(key) {
                return Err(ProviderError::Validation(format!(
                    "Key '{}' doesn't match GitHub's naming rules ({})",
                    key, pattern
                )));
            }
        }

        // 2. Validate value length
        if let Some(max) = caps.max_value_length {
            if value.len() > max {
                return Err(ProviderError::Validation(format!(
                    "Value exceeds GitHub's {} byte limit ({} bytes)",
                    max,
                    value.len()
                )));
            }
        }

        // 3. Get public key for encryption
        let pk_url = format!("{}/public-key", self.api_base());
        let pk_resp = self.client
            .get(&pk_url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        #[derive(serde::Deserialize)]
        struct PublicKey { key_id: String, key: String }
        let pk: PublicKey = pk_resp.json().await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        // 4. Encrypt value using libsodium (sealed box)
        let encrypted = encrypt_for_github(value, &pk.key)?;

        // 5. PUT the secret
        let url = format!("{}/{}", self.api_base(), key);
        let body = serde_json::json!({
            "encrypted_value": encrypted,
            "key_id": pk.key_id,
        });

        let resp = self.client
            .put(&url)
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        match resp.status().as_u16() {
            201 => Ok(WriteResult::Created),
            204 => Ok(WriteResult::Updated),
            status => Err(ProviderError::Other(format!("HTTP {}", status))),
        }
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let url = format!("{}/{}", self.api_base(), key);
        let resp = self.client
            .delete(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        match resp.status().as_u16() {
            204 => Ok(DeleteResult::Deleted),
            404 => Ok(DeleteResult::NotFound),
            status => Err(ProviderError::Other(format!("HTTP {}", status))),
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let keys = self.list_keys().await?;
        Ok(keys.iter().any(|k| k == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        #[derive(serde::Deserialize)]
        struct Response { secrets: Vec<SecretEntry> }
        #[derive(serde::Deserialize)]
        struct SecretEntry { name: String }

        let resp = self.client
            .get(&self.api_base())
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        let body: Response = resp.json().await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok(body.secrets.into_iter().map(|s| s.name).collect())
    }

    fn with_scope(&self, scope: &str) -> Result<Box<dyn SecretProvider>, ProviderError> {
        match scope {
            "repository" => Ok(Box::new(GitHubActionsProvider {
                client: self.client.clone(),
                owner: self.owner.clone(),
                repo: self.repo.clone(),
                environment: None,
                token: self.token.clone(),
            })),
            env_name => Ok(Box::new(GitHubActionsProvider {
                client: self.client.clone(),
                owner: self.owner.clone(),
                repo: self.repo.clone(),
                environment: Some(env_name.to_string()),
                token: self.token.clone(),
            })),
        }
    }
}

fn encrypt_for_github(value: &str, public_key_b64: &str) -> Result<String, ProviderError> {
    use base64::Engine;
    use sodiumoxide::crypto::box_;

    let pk_bytes = base64::engine::general_purpose::STANDARD
        .decode(public_key_b64)
        .map_err(|e| ProviderError::Other(format!("Invalid public key: {}", e)))?;

    let pk = box_::PublicKey::from_slice(&pk_bytes)
        .ok_or_else(|| ProviderError::Other("Invalid public key length".into()))?;

    let (ephemeral_pk, ephemeral_sk) = box_::gen_keypair();
    let nonce = box_::gen_nonce();
    let encrypted = box_::seal(value.as_bytes(), &nonce, &pk, &ephemeral_sk);

    // GitHub expects: nonce + ciphertext, all base64
    let mut combined = nonce.0.to_vec();
    combined.extend_from_slice(&encrypted);

    Ok(base64::engine::general_purpose::STANDARD.encode(combined))
}
```

---

### 1.6 Provider Configuration in Schema (Complete Reference)

```yaml
# All supported provider configurations

stages:
  local:
    providers:
      # ─── .env file ───
      - type: env_file
        path: ".env.local"
        create_if_missing: true          # default: true

      # ─── GitHub Actions ───
      - type: github_actions
        repository: "myorg/myrepo"       # required: owner/repo
        environment: "production"        # optional: omit for repo-level
        token_env_var: "GH_TOKEN"        # optional: default GITHUB_TOKEN

      # ─── AWS Secrets Manager ───
      - type: aws_secrets_manager
        region: "us-east-1"              # required
        prefix: "myapp/prod/"            # required: key prefix
        profile: "production"            # optional: AWS CLI profile

      # ─── HashiCorp Vault ───
      - type: hashicorp_vault
        address: "https://vault.example.com"  # required
        path: "secret/data/myapp"             # required
        auth_method: "token"                  # token | approle | kubernetes

      # ─── Vercel ───
      - type: vercel
        project_id: "prj_xxxxx"          # required
        team_id: "team_xxxxx"            # optional
        target:                          # optional: defaults to all
          - "production"
          - "preview"
          - "development"

      # ─── Shell (any CLI tool) ───
      - type: shell
        name: "my-custom-tool"           # optional: display name
        push_command: "my-tool set {{key}} '{{value}}'"
        pull_command: "my-tool get {{key}}"
        check_command: "my-tool ping"    # optional
        list_command: "my-tool list"     # optional
        exists_command: "my-tool exists {{key}}"  # optional

  # ─── Multiple providers per stage ───
  production:
    providers:
      - type: github_actions
        repository: "myorg/myrepo"
        environment: "production"
      - type: aws_secrets_manager
        region: "us-east-1"
        prefix: "myapp/prod/"
      # Secrets are pushed to ALL providers for this stage
      # Pull reads from the FIRST provider that has the value
```

---

### 1.7 Multi-Provider Orchestration

When a stage has multiple providers, the engine orchestrates them:

```rust
// src/engine/orchestrator.rs

pub struct ProviderOrchestrator {
    providers: Vec<Box<dyn SecretProvider>>,
}

impl ProviderOrchestrator {
    /// Push a secret to ALL providers for this stage
    pub async fn push_to_all(
        &self,
        key: &str,
        value: &str,
    ) -> Vec<(String, Result<WriteResult, ProviderError>)> {
        let mut results = Vec::new();

        for provider in &self.providers {
            let result = provider.set(key, value).await;
            results.push((provider.name().to_string(), result));
        }

        results
    }

    /// Pull a secret from the FIRST provider that has it
    pub async fn pull_from_first(
        &self,
        key: &str,
    ) -> Result<Option<SecretValue>, ProviderError> {
        for provider in &self.providers {
            if !provider.capabilities().can_read_values {
                continue;
            }
            if let Some(value) = provider.get(key).await? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// Check existence across ALL providers
    pub async fn exists_in_all(
        &self,
        key: &str,
    ) -> Vec<(String, bool)> {
        let mut results = Vec::new();
        for provider in &self.providers {
            let exists = provider.exists(key).await.unwrap_or(false);
            results.push((provider.name().to_string(), exists));
        }
        results
    }
}
```

---

## Part 2: Distribution & Packaging

### 2.1 Build Targets

SecretWeaver compiles to a single static binary. Here's the target matrix:

| Target | OS | Arch | Use Case |
|---|---|---|---|
| `x86_64-unknown-linux-musl` | Linux | x86_64 | CI/CD runners, Docker, servers |
| `aarch64-unknown-linux-musl` | Linux | ARM64 | ARM servers, Graviton, Raspberry Pi |
| `x86_64-apple-darwin` | macOS | Intel | Older Macs |
| `aarch64-apple-darwin` | macOS | Apple Silicon | M1/M2/M3 Macs |
| `x86_64-pc-windows-msvc` | Windows | x86_64 | Windows developers, GitHub Actions Windows runners |

### 2.2 Using `cargo-dist` (Recommended)

[`cargo-dist`](https://opensource.axo.dev/cargo-dist/) (now called `dist`) automates the entire release pipeline: building binaries, creating installers, publishing to package managers, and generating GitHub Releases.

#### Setup

```bash
# Install cargo-dist
cargo install cargo-dist

# Initialize in your project
cargo dist init
```

This creates `dist-workspace.toml`:

```toml
# dist-workspace.toml
[workspace]
members = ["."]

[dist]
# The version of cargo-dist to use
cargo-dist-version = "0.22.0"

# CI backends
ci = "github"

# Target platforms
targets = [
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
]

# Installers to generate
installers = ["shell", "powershell", "homebrew", "npm"]

# Homebrew tap
[dist.github-custom-runners]
# Use larger runners for faster builds
global = "ubuntu-latest"

[dist.dependencies.homebrew]
"openssl@3" = { stage = ["build", "run"] }
```

#### Release Workflow

When you push a git tag, `cargo-dist` automatically:

1. Builds binaries for all targets in parallel
2. Creates `.tar.gz` / `.zip` archives
3. Generates shell installer script
4. Generates PowerShell installer script
5. Updates the Homebrew formula
6. Publishes to npm
7. Creates a GitHub Release with all artifacts

```bash
# Trigger a release
git tag v0.2.0
git push origin v0.2.0
# → GitHub Actions builds everything and creates the release
```

### 2.3 Installation Methods (What Users See)

#### Method 1: Shell Installer (Linux/macOS)

```bash
curl --proto '=https' --tlsv1.2 -LsSf \
  https://github.com/your-org/secretweaver/releases/latest/download/secretweaver-installer.sh \
  | sh
```

#### Method 2: PowerShell (Windows)

```powershell
irm https://github.com/your-org/secretweaver/releases/latest/download/secretweaver-installer.ps1 | iex
```

#### Method 3: Homebrew (macOS/Linux)

```bash
brew tap your-org/secretweaver
brew install secretweaver
```

#### Method 4: npm (for JS/TS teams)

```bash
npm install -g @your-org/secretweaver
# or
npx @your-org/secretweaver validate --stage local
```

#### Method 5: Docker (for CI/CD)

```bash
docker run --rm -v $(pwd):/app -w /app \
  ghcr.io/your-org/secretweaver:latest \
  validate --stage production --ci
```

#### Method 6: Cargo (for Rust developers)

```bash
cargo install secretweaver
```

#### Method 7: GitHub Action (native CI integration)

```yaml
# .github/workflows/secrets.yml
- uses: your-org/secretweaver-action@v1
  with:
    command: validate
    stage: production
    strict: true
```

### 2.4 npm Wrapper Package

Since you mentioned NPM, here's how the npm package works. It's a thin wrapper that downloads the correct binary for the user's platform.

```
packages/npm/
├── package.json
├── install.js          # Post-install script: downloads the binary
├── bin/
│   └── secretweaver    # Shim that calls the downloaded binary
└── README.md
```

```json
// packages/npm/package.json
{
  "name": "@your-org/secretweaver",
  "version": "0.2.0",
  "description": "Schema-driven development secrets management",
  "bin": {
    "secretweaver": "./bin/secretweaver"
  },
  "scripts": {
    "postinstall": "node install.js"
  },
  "optionalDependencies": {
    "@your-org/secretweaver-linux-x64": "0.2.0",
    "@your-org/secretweaver-linux-arm64": "0.2.0",
    "@your-org/secretweaver-darwin-x64": "0.2.0",
    "@your-org/secretweaver-darwin-arm64": "0.2.0",
    "@your-org/secretweaver-win32-x64": "0.2.0"
  },
  "files": ["bin/", "install.js"],
  "keywords": ["secrets", "env", "dotenv", "devops", "ci-cd"]
}
```

```javascript
// packages/npm/install.js
const { execSync } = require('child_process');
const { platform, arch } = require('os');
const { join } = require('path');
const { existsSync, chmodSync } = require('fs');

const PLATFORM_MAP = {
  'linux-x64': 'x86_64-unknown-linux-musl',
  'linux-arm64': 'aarch64-unknown-linux-musl',
  'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin',
  'win32-x64': 'x86_64-pc-windows-msvc',
};

const key = `${platform()}-${arch()}`;
const target = PLATFORM_MAP[key];

if (!target) {
  console.error(`Unsupported platform: ${key}`);
  process.exit(1);
}

// The binary is provided by the optional dependency package
const binPath = join(__dirname, '..', 'bin', 'secretweaver');
if (!existsSync(binPath)) {
  console.error(`Binary not found at ${binPath}. Install may have failed.`);
  process.exit(1);
}

chmodSync(binPath, 0o755);
console.log(`✓ SecretWeaver installed for ${key}`);
```

### 2.5 Docker Image

```dockerfile
# Dockerfile
FROM rust:1.78-alpine AS builder

RUN apk add --no-cache musl-dev openssl-dev pkgconfig

WORKDIR /build
COPY . .
RUN cargo build --release --target x86_64-unknown-linux-musl

# Minimal runtime image
FROM alpine:3.19

RUN apk add --no-cache ca-certificates git

COPY --from=builder /build/target/x86_64-unknown-linux-musl/release/secretweaver \
  /usr/local/bin/secretweaver

ENTRYPOINT ["secretweaver"]
```

```yaml
# .github/workflows/docker.yml
name: Docker
on:
  push:
    tags: ['v*']

jobs:
  docker:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: docker/setup-buildx-action@v3
      - uses: docker/login-action@v3
        with:
          registry: ghcr.io
          username: ${{ github.actor }}
          password: ${{ secrets.GITHUB_TOKEN }}
      - uses: docker/build-push-action@v5
        with:
          push: true
          tags: |
            ghcr.io/${{ github.repository }}:${{ github.ref_name }}
            ghcr.io/${{ github.repository }}:latest
```

### 2.6 GitHub Action Wrapper

```yaml
# action.yml (in a separate repo: your-org/secretweaver-action)
name: 'SecretWeaver'
description: 'Validate and manage secrets with SecretWeaver'
inputs:
  command:
    description: 'SecretWeaver command (validate, check, push, pull, diff)'
    required: true
    default: 'validate'
  stage:
    description: 'Stage to operate on'
    required: false
  config:
    description: 'Path to secretweaver.yaml'
    required: false
    default: 'secretweaver.yaml'
  strict:
    description: 'Fail on warnings'
    required: false
    default: 'false'
  version:
    description: 'SecretWeaver version to use'
    required: false
    default: 'latest'

runs:
  using: 'composite'
  steps:
    - name: Install SecretWeaver
      shell: bash
      run: |
        if [ "${{ inputs.version }}" = "latest" ]; then
          curl -sSL https://github.com/your-org/secretweaver/releases/latest/download/secretweaver-x86_64-unknown-linux-musl.tar.gz \
            | tar xz -C /usr/local/bin
        else
          curl -sSL https://github.com/your-org/secretweaver/releases/download/${{ inputs.version }}/secretweaver-x86_64-unknown-linux-musl.tar.gz \
            | tar xz -C /usr/local/bin
        fi
        chmod +x /usr/local/bin/secretweaver

    - name: Run SecretWeaver
      shell: bash
      run: |
        ARGS="${{ inputs.command }}"
        if [ -n "${{ inputs.stage }}" ]; then
          ARGS="$ARGS --stage ${{ inputs.stage }}"
        fi
        ARGS="$ARGS -c ${{ inputs.config }}"
        ARGS="$ARGS --ci --format github-actions"
        if [ "${{ inputs.strict }}" = "true" ]; then
          ARGS="$ARGS --strict"
        fi
        secretweaver $ARGS
```

**Usage in a workflow**:

```yaml
steps:
  - uses: actions/checkout@v4

  - name: Validate staging secrets
    uses: your-org/secretweaver-action@v1
    with:
      command: validate
      stage: staging
    env:
      GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

---

## Part 3: Usage Guide — "Is This What You Had in Mind?"

> This section is written from the perspective of **you, the user**, evaluating whether SecretWeaver matches your mental model. I'll walk through concrete scenarios and highlight decision points where you should ask yourself "yes or no?"

---

### Scenario A: Solo Developer, Single Project

**Your situation**: You're building a SaaS app. You have a `.env` file locally, and you deploy to Vercel. You use GitHub Actions for CI.

**Your current pain**: You keep forgetting which env vars your app needs. When you deploy to a new Vercel project, you manually copy-paste 15 secrets and inevitably miss one. Your staging environment has a test Stripe key in production.

#### Day 1: Setup

```bash
# Install
brew install secretweaver

# In your project
cd my-saas-app
secretweaver init
```

You open `secretweaver.yaml` and define what your app needs:

```yaml
version: "1"
project:
  name: "my-saas"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    providers:
      - type: vercel
        project_id: "prj_abc123"
        target: ["preview"]

  production:
    providers:
      - type: vercel
        project_id: "prj_abc123"
        target: ["production"]

secrets:
  DATABASE_URL:
    description: "Supabase connection string"
    required: [local, staging, production]
    format: url
    sensitive: true

  NEXTAUTH_SECRET:
    description: "NextAuth.js signing secret"
    required: [local, staging, production]
    min_length: 32
    sensitive: true
    generate:
      type: random
      length: 64

  STRIPE_SECRET_KEY:
    description: "Stripe API key"
    required: [staging, production]
    optional: [local]
    pattern: "^sk_(test|live)_"
    sensitive: true

  STRIPE_WEBHOOK_SECRET:
    description: "Stripe webhook signing secret"
    required: [staging, production]
    depends_on: [STRIPE_SECRET_KEY]
    sensitive: true

  NEXT_PUBLIC_STRIPE_KEY:
    description: "Stripe publishable key (safe to expose)"
    required: [staging, production]
    optional: [local]
    pattern: "^pk_(test|live)_"
    sensitive: false
```

#### Day 1: Validate

```bash
$ secretweaver validate --stage local

╭────────────────────────────────────────────────────────╮
│ Validation Report: local                               │
├────────────────────────────────────────────────────────┤
│ ✓ DATABASE_URL            present, valid URL           │
│ ✓ NEXTAUTH_SECRET         present, 64 chars            │
│ ○ STRIPE_SECRET_KEY       optional, not set             │
│ ○ STRIPE_WEBHOOK_SECRET   skipped (STRIPE_SECRET_KEY   │
│                           not set)                     │
│ ○ NEXT_PUBLIC_STRIPE_KEY  optional, not set             │
├────────────────────────────────────────────────────────┤
│ Result: PASS  (2/2 required, 0 errors)                 │
╰────────────────────────────────────────────────────────╯
```

**✅ Decision Point 1**: Does this match how you think about "what secrets does my app need?" The schema is the single source of truth. If you add a new service (e.g., Sentry), you add it to the schema, and `validate` immediately tells every developer on the team that they need to set `SENTRY_DSN`.

#### Day 2: Deploy to Staging

You've set up your Vercel project and want to push secrets:

```bash
# First, create a staging secrets file
cat > .env.staging << 'EOF'
DATABASE_URL=postgresql://user:pass@staging-db.supabase.co/staging
NEXTAUTH_SECRET=kX9mQ2vL8nR4wF6jH1pT3yB7cA0eI5sD9gK2mN4qR6tU8xW1zJ3vP7bY5
STRIPE_SECRET_KEY=sk_test_abc123
STRIPE_WEBHOOK_SECRET=whsec_test123
NEXT_PUBLIC_STRIPE_KEY=pk_test_xyz789
EOF

# Push to Vercel
$ secretweaver push --stage staging --from .env.staging

Pushing 5 secrets to vercel (prj_abc123 → preview)...
  ✓ DATABASE_URL            [created]
  ✓ NEXTAUTH_SECRET         [created]
  ✓ STRIPE_SECRET_KEY       [created]
  ✓ STRIPE_WEBHOOK_SECRET   [created]
  ✓ NEXT_PUBLIC_STRIPE_KEY  [created]
Done! 5 secrets pushed.
```

**✅ Decision Point 2**: Is the "push from file to platform" model what you want? Or would you prefer a "sync" model where the tool continuously watches for changes? SecretWeaver is designed as a **push-on-demand** tool (you explicitly push when ready), not a sync daemon.

#### Day 3: Catch a Mistake Before Production

```bash
$ secretweaver validate --stage production

╭────────────────────────────────────────────────────────╮
│ Validation Report: production                          │
├────────────────────────────────────────────────────────┤
│ ✓ DATABASE_URL            present, valid URL           │
│ ✓ NEXTAUTH_SECRET         present, 64 chars            │
│ ✗ STRIPE_SECRET_KEY       INVALID PATTERN              │
│   pattern: ^sk_(test|live)_                            │
│   got: sk_test_abc123                                  │
│   ⚠️  SECURITY: Test key detected in production!       │
│ ✗ STRIPE_WEBHOOK_SECRET   MISSING (required)           │
│ ○ NEXT_PUBLIC_STRIPE_KEY  optional, not set             │
├────────────────────────────────────────────────────────┤
│ Result: FAIL  (2 errors, 1 warning)                    │
╰────────────────────────────────────────────────────────╯
```

**✅ Decision Point 3**: The tool catches that you have a test Stripe key in production and a missing webhook secret. Is this the kind of safety net you're looking for? The security checks are Phase 3, but the basic validation (missing, format, pattern) is Phase 1.

---

### Scenario B: Team of 5, Multiple Services

**Your situation**: Your team has a monorepo with a Next.js frontend, a Python API, and a background worker. Each service has different secrets. You use GitHub Actions with environment-specific secrets.

#### Schema Organization

```yaml
# secretweaver.yaml (at monorepo root)
version: "1"
project:
  name: "acme-platform"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    providers:
      - type: github_actions
        repository: "acme/platform"
        environment: "staging"

  production:
    providers:
      - type: github_actions
        repository: "acme/platform"
        environment: "production"

secrets:
  # ─── Shared across all services ───
  DATABASE_URL:
    description: "Primary PostgreSQL connection"
    required: [local, staging, production]
    format: url
    sensitive: true
    tags: [shared, database]

  REDIS_URL:
    description: "Redis for caching and queues"
    required: [staging, production]
    optional: [local]
    format: url
    tags: [shared, cache]

  # ─── Frontend (Next.js) ───
  NEXTAUTH_SECRET:
    description: "NextAuth signing secret"
    required: [local, staging, production]
    min_length: 32
    sensitive: true
    tags: [frontend, auth]

  NEXT_PUBLIC_API_URL:
    description: "Public API endpoint"
    required: [local, staging, production]
    sensitive: false
    default:
      local: "http://localhost:8000"
      staging: "https://staging-api.acme.com"
      production: "https://api.acme.com"
    tags: [frontend, config]

  # ─── API (Python) ───
  JWT_SIGNING_KEY:
    description: "RSA private key for JWT signing"
    required: [staging, production]
    optional: [local]
    format: pem
    sensitive: true
    tags: [api, auth]

  AWS_ACCESS_KEY_ID:
    description: "AWS credentials for S3"
    required: [staging, production]
    pattern: "^AKIA"
    sensitive: true
    tags: [api, aws]

  AWS_SECRET_ACCESS_KEY:
    description: "AWS secret key"
    required: [staging, production]
    sensitive: true
    depends_on: [AWS_ACCESS_KEY_ID]
    tags: [api, aws]

  # ─── Background Worker ───
  SENDGRID_API_KEY:
    description: "SendGrid email API key"
    required: [staging, production]
    optional: [local]
    pattern: "^SG\."
    sensitive: true
    tags: [worker, email]

  WORKER_CONCURRENCY:
    description: "Number of concurrent workers"
    required: [local, staging, production]
    format: integer
    default:
      local: "2"
      staging: "4"
      production: "16"
    sensitive: false
    tags: [worker, config]

groups:
  shared:
    description: "Shared infrastructure"
    secrets: [DATABASE_URL, REDIS_URL]
  frontend:
    description: "Next.js frontend"
    secrets: [NEXTAUTH_SECRET, NEXT_PUBLIC_API_URL]
  api:
    description: "Python API"
    secrets: [JWT_SIGNING_KEY, AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY]
  worker:
    description: "Background worker"
    secrets: [SENDGRID_API_KEY, WORKER_CONCURRENCY]
```

#### Team Workflow

```bash
# New developer joins the team
$ git clone https://github.com/acme/platform.git
$ cd platform
$ secretweaver validate --stage local

✗ FAIL: 4 required secrets missing
  - DATABASE_URL
  - NEXTAUTH_SECRET
  - WORKER_CONCURRENCY
  - REDIS_URL (has default, but not set)

# They know exactly what to set up!
$ secretweaver generate --key NEXTAUTH_SECRET
✓ Generated 64-char random string → .env.local

# After filling in their .env.local:
$ secretweaver validate --stage local
✓ PASS
```

#### CI/CD Pipeline

```yaml
# .github/workflows/deploy.yml
name: Deploy

on:
  push:
    branches: [main]

jobs:
  validate-secrets:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - uses: your-org/secretweaver-action@v1
        with:
          command: validate
          stage: production
          strict: true
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}

  deploy:
    needs: validate-secrets
    runs-on: ubuntu-latest
    environment: production
    steps:
      - uses: actions/checkout@v4
      - name: Deploy
        run: ./deploy.sh
```

**✅ Decision Point 4**: Does the "schema as documentation + CI gate" model work for your team? The schema file is committed to git, so it's version-controlled, reviewable in PRs, and serves as living documentation of what the app needs.

---

### Scenario C: Using a Tool SecretWeaver Doesn't Natively Support

**Your situation**: Your company uses 1Password for secrets management. There's no built-in 1Password provider in SecretWeaver.

#### Solution: Shell Provider

```yaml
# secretweaver.yaml
stages:
  production:
    providers:
      - type: shell
        name: "1password"
        push_command: >
          op item edit "secretweaver/{{stage}}/{{key}}"
          value="{{value}}" --vault "Engineering"
        pull_command: >
          op read "op://Engineering/secretweaver/{{stage}}/{{key}}"
        list_command: >
          op item list --vault "Engineering"
          --tags "secretweaver" --format json
          | jq -r '.[].title'
```

```bash
# It just works
$ secretweaver validate --stage production
$ secretweaver push --stage production --from .env.production
```

**✅ Decision Point 5**: Is the shell provider escape hatch sufficient for your "agnostic" requirement? You can wrap literally any CLI tool. The trade-off is that you need to write the command templates yourself, but you only do it once per tool.

---

### Scenario D: Environment Scoping on GitHub

**Your situation**: You want some secrets to be repo-level (shared across all environments) and some to be environment-specific.

```yaml
secrets:
  # Repo-level: same value for all environments
  DOCKERHUB_TOKEN:
    description: "Docker Hub push token"
    required: [staging, production]
    sensitive: true
    provider_options:
      github_actions:
        scope: "repository"       # ← Repo-level secret

  # Environment-level: different value per environment
  DATABASE_URL:
    description: "Database connection"
    required: [staging, production]
    sensitive: true
    provider_options:
      github_actions:
        scope: "environment"      # ← Per-environment secret
```

```bash
# Push handles scoping automatically
$ secretweaver push --stage production --from .env.production

Pushing to github_actions (acme/platform):
  → DOCKERHUB_TOKEN    [repository scope] [updated]
  → DATABASE_URL       [production environment] [created]
  → STRIPE_SECRET_KEY  [production environment] [created]
  → NEXTAUTH_SECRET    [production environment] [updated]
Done!
```

**✅ Decision Point 6**: Is this the level of flexibility you want for scoping? The `provider_options` per-secret gives you fine-grained control without mandating a single approach.

---

### Summary: Alignment Checklist

| Your Requirement | How SecretWeaver Addresses It | Phase |
|---|---|---|
| **1. Secret definition schema** | `secretweaver.yaml` with full type system, formats, patterns, conditionals | MVP |
| **2. Different stages** | `stages:` block with inheritance, per-stage providers | MVP + Phase 2 |
| **3. CI/CD friendly** | Exit codes, `--ci` flag, JSON/GitHub Actions output, Docker image, GitHub Action | MVP |
| **4. Dependency checking** | `depends_on`, conditional requirements, cycle detection | MVP |
| **5. Platform environments** | GitHub env/repo scoping, Vercel targets, `provider_options` per secret | Phase 2 |
| **6. Agnostic** | Shell provider wraps any CLI; provider plugin system; multi-provider per stage | MVP (shell) + Phase 2 |
| **7. Not AI dependent** | Core is fully functional without AI; AI assistant is optional Phase 3 add-on | Phase 3 |

**Key architectural decisions to validate with you**:

1. **Push-on-demand vs sync**: SecretWeaver pushes when you tell it to. It doesn't run as a daemon watching for changes. Is that right?

2. **Schema in git**: The schema file is committed to version control. Secret values are never in the schema. Is that the right separation?

3. **Single binary**: Everything ships as one Rust binary with no runtime dependencies (no Node, no Python). Is that what you want, or do you need it as a library in another language?

4. **Provider abstraction**: All providers implement the same interface. GitHub can't read values back, so `get` returns an error for GitHub. The engine handles this gracefully. Is this acceptable?

5. **Shell provider as the escape hatch**: Rather than building 50 native providers, we build 5–6 popular ones and let the shell provider handle everything else. Does this match your "agnostic" vision?

Let me know which of these decision points need adjustment, and we can refine the design before moving to implementation.
