

# SecretWeaver - Development Secrets Management Solution

## Executive Summary

I'll design **SecretWeaver**, a Rust-based CLI tool with a clear schema-driven approach to managing development secrets across stages, platforms, and environments. Rust gives us speed, safety, a single binary distribution, and easy cross-platform CI/CD integration.

---

## Architecture Overview

```
┌─────────────────────────────────────────────────────────────────────┐
│                        SecretWeaver CLI                             │
├─────────────────────────────────────────────────────────────────────┤
│  Commands: init | validate | push | pull | check | diff | rotate   │
├──────────┬──────────┬───────────┬───────────┬───────────────────────┤
│  Schema  │  Stage   │  Provider │ Dependency│  Security Engine      │
│  Engine  │  Resolver│  Layer    │  Graph    │  (Phase 3)            │
├──────────┴──────────┴───────────┴───────────┴───────────────────────┤
│                      Provider Adapters                              │
│  ┌────────┐ ┌────────┐ ┌─────┐ ┌──────┐ ┌───────┐ ┌────────────┐  │
│  │ .env   │ │ GitHub │ │ AWS │ │Vault │ │Vercel │ │ Custom/CLI │  │
│  │ files  │ │Actions │ │  SM │ │      │ │       │ │  (generic) │  │
│  └────────┘ └────────┘ └─────┘ └──────┘ └───────┘ └────────────┘  │
└─────────────────────────────────────────────────────────────────────┘
```

---

## Phase 1: Minimum Viable Product (MVP)

### What's Included
- Schema definition & validation
- Stage support (local, staging, production, custom)
- `.env` file provider (read/write)
- Dependency checking between secrets
- CLI commands: `init`, `validate`, `push`, `pull`, `check`
- CI/CD-friendly (exit codes, JSON output, non-interactive mode)

---

### 1.1 Secret Definition Schema (`secretweaver.yaml`)

This is the heart of the system. Every project has one schema file that declares what secrets exist, where they go, and how they relate.

```yaml
# secretweaver.yaml
version: "1"

# Project metadata
project:
  name: "my-saas-app"
  description: "Main SaaS application secrets"

# Define stages and their properties
stages:
  local:
    description: "Local development"
    # Stages can inherit from other stages (later phase enhancement)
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

# Secret definitions
secrets:
  DATABASE_URL:
    description: "PostgreSQL connection string"
    required:
      - local
      - staging
      - production
    format: "url"                    # Built-in format validators
    pattern: "^postgres(ql)?://"     # Regex validation
    example: "postgresql://user:pass@localhost:5432/mydb"
    tags: ["database", "core"]

  REDIS_URL:
    description: "Redis connection string"
    required:
      - staging
      - production
    optional:
      - local
    format: "url"
    pattern: "^redis(s)?://"
    default:
      local: "redis://localhost:6379"
    depends_on: []                   # No dependencies

  API_SECRET_KEY:
    description: "Secret key for API authentication"
    required:
      - local
      - staging
      - production
    format: "string"
    min_length: 32
    sensitive: true                  # Marks for extra protection in Phase 3
    generate:                        # Auto-generation hints
      type: "random"
      length: 64
      charset: "alphanumeric"

  STRIPE_SECRET_KEY:
    description: "Stripe API secret key"
    required:
      - staging
      - production
    optional:
      - local
    pattern: "^sk_(test|live)_"
    sensitive: true
    tags: ["billing", "third-party"]

  STRIPE_WEBHOOK_SECRET:
    description: "Stripe webhook signing secret"
    required:
      - staging
      - production
    optional:
      - local
    pattern: "^whsec_"
    sensitive: true
    depends_on:
      - STRIPE_SECRET_KEY            # Only required/checked if STRIPE_SECRET_KEY is set
    tags: ["billing", "third-party"]

  ENABLE_BILLING:
    description: "Feature flag to enable billing"
    required:
      - local
      - staging
      - production
    format: "boolean"
    default:
      local: "false"
      staging: "true"
      production: "true"
    tags: ["feature-flag"]

  STRIPE_PUBLISHABLE_KEY:
    description: "Stripe publishable key"
    required_when:
      - condition: "ENABLE_BILLING == true"
        stages: [staging, production]
    optional:
      - local
    pattern: "^pk_(test|live)_"
    tags: ["billing", "third-party"]

  SENTRY_DSN:
    description: "Sentry error tracking DSN"
    required:
      - production
    optional:
      - local
      - staging
    format: "url"
    tags: ["monitoring"]

  LOG_LEVEL:
    description: "Application log level"
    required:
      - local
      - staging
      - production
    format: "enum"
    enum_values: ["debug", "info", "warn", "error"]
    default:
      local: "debug"
      staging: "info"
      production: "warn"
    sensitive: false
    tags: ["config"]

# Groups allow bulk operations and logical organization
groups:
  billing:
    description: "All billing-related secrets"
    secrets:
      - STRIPE_SECRET_KEY
      - STRIPE_WEBHOOK_SECRET
      - STRIPE_PUBLISHABLE_KEY
      - ENABLE_BILLING

  core:
    description: "Core infrastructure secrets"
    secrets:
      - DATABASE_URL
      - REDIS_URL
      - API_SECRET_KEY

  monitoring:
    description: "Monitoring and observability"
    secrets:
      - SENTRY_DSN
      - LOG_LEVEL
```

### 1.2 Project Structure (Rust)

```
secretweaver/
├── Cargo.toml
├── Cargo.lock
├── src/
│   ├── main.rs                    # CLI entry point
│   ├── lib.rs                     # Library root
│   ├── cli/
│   │   ├── mod.rs
│   │   ├── commands/
│   │   │   ├── mod.rs
│   │   │   ├── init.rs
│   │   │   ├── validate.rs
│   │   │   ├── push.rs
│   │   │   ├── pull.rs
│   │   │   ├── check.rs
│   │   │   ├── diff.rs            # Phase 2
│   │   │   └── rotate.rs          # Phase 3
│   │   └── output.rs             # Human/JSON/CI output formatting
│   ├── schema/
│   │   ├── mod.rs
│   │   ├── parser.rs             # YAML/TOML schema parsing
│   │   ├── types.rs              # Schema type definitions
│   │   ├── validator.rs          # Schema self-validation
│   │   └── dependency.rs         # Dependency graph resolution
│   ├── stage/
│   │   ├── mod.rs
│   │   └── resolver.rs           # Stage resolution & inheritance
│   ├── providers/
│   │   ├── mod.rs
│   │   ├── traits.rs             # Provider trait definitions
│   │   ├── env_file.rs           # .env file provider
│   │   ├── github.rs             # Phase 2
│   │   ├── aws_sm.rs             # Phase 2
│   │   ├── vault.rs              # Phase 2
│   │   ├── vercel.rs             # Phase 2
│   │   └── generic_cli.rs        # Phase 2
│   ├── engine/
│   │   ├── mod.rs
│   │   ├── checker.rs            # Validation engine
│   │   ├── pusher.rs             # Push orchestration
│   │   └── puller.rs             # Pull orchestration
│   ├── security/                  # Phase 3
│   │   ├── mod.rs
│   │   ├── scanner.rs
│   │   ├── rotation.rs
│   │   └── audit.rs
│   └── ai/                        # Phase 3 (optional)
│       ├── mod.rs
│       └── assistant.rs
├── tests/
│   ├── integration/
│   │   ├── cli_tests.rs
│   │   ├── schema_tests.rs
│   │   └── provider_tests.rs
│   └── fixtures/
│       ├── valid_schema.yaml
│       ├── invalid_schema.yaml
│       └── sample.env
└── docs/
    ├── schema-reference.md
    ├── providers.md
    └── ci-cd-guide.md
```

### 1.3 Core Type Definitions

```rust
// src/schema/types.rs

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use indexmap::IndexMap;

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

#[derive(Debug, Deserialize, Serialize)]
pub struct StageConfig {
    #[serde(default)]
    pub description: String,
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub inherits_from: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ProviderConfig {
    #[serde(rename = "env_file")]
    EnvFile {
        path: String,
        #[serde(default = "default_true")]
        create_if_missing: bool,
    },
    #[serde(rename = "github_actions")]
    GitHubActions {
        repository: String,
        #[serde(default)]
        environment: Option<String>,  // None = repo-level
        #[serde(default)]
        token_env_var: Option<String>, // defaults to GITHUB_TOKEN
    },
    #[serde(rename = "aws_secrets_manager")]
    AwsSecretsManager {
        region: String,
        prefix: String,
        #[serde(default)]
        profile: Option<String>,
    },
    #[serde(rename = "hashicorp_vault")]
    HashiCorpVault {
        address: String,
        path: String,
        #[serde(default)]
        auth_method: VaultAuthMethod,
    },
    #[serde(rename = "vercel")]
    Vercel {
        project_id: String,
        #[serde(default)]
        team_id: Option<String>,
        #[serde(default)]
        target: Vec<String>, // "production", "preview", "development"
    },
    #[serde(rename = "shell")]
    Shell {
        push_command: String,
        pull_command: String,
        #[serde(default)]
        check_command: Option<String>,
    },
}

fn default_true() -> bool { true }

#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum VaultAuthMethod {
    #[serde(rename = "token")]
    Token,
    #[serde(rename = "approle")]
    AppRole,
    #[serde(rename = "kubernetes")]
    Kubernetes,
}

impl Default for VaultAuthMethod {
    fn default() -> Self { Self::Token }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SecretDefinition {
    #[serde(default)]
    pub description: String,

    #[serde(default)]
    pub required: Vec<String>,       // Stage names where this is required

    #[serde(default)]
    pub optional: Vec<String>,       // Stage names where this is optional

    #[serde(default)]
    pub required_when: Vec<ConditionalRequirement>,

    #[serde(default)]
    pub format: SecretFormat,

    #[serde(default)]
    pub pattern: Option<String>,     // Regex pattern for validation

    #[serde(default)]
    pub example: Option<String>,

    #[serde(default)]
    pub default: HashMap<String, String>, // Per-stage defaults

    #[serde(default)]
    pub min_length: Option<usize>,

    #[serde(default)]
    pub max_length: Option<usize>,

    #[serde(default)]
    pub enum_values: Vec<String>,

    #[serde(default = "default_true")]
    pub sensitive: bool,

    #[serde(default)]
    pub depends_on: Vec<String>,     // Other secret names

    #[serde(default)]
    pub generate: Option<GenerateConfig>,

    #[serde(default)]
    pub tags: Vec<String>,

    // Phase 2: Provider-specific overrides
    #[serde(default)]
    pub provider_options: HashMap<String, ProviderSecretOptions>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub enum SecretFormat {
    #[default]
    #[serde(rename = "string")]
    String,
    #[serde(rename = "url")]
    Url,
    #[serde(rename = "boolean")]
    Boolean,
    #[serde(rename = "integer")]
    Integer,
    #[serde(rename = "json")]
    Json,
    #[serde(rename = "base64")]
    Base64,
    #[serde(rename = "enum")]
    Enum,
    #[serde(rename = "pem")]
    Pem,
    #[serde(rename = "hex")]
    Hex,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ConditionalRequirement {
    pub condition: String,           // "SECRET_NAME == value" or "SECRET_NAME exists"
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
pub enum GenerateType {
    #[serde(rename = "random")]
    Random,
    #[serde(rename = "uuid")]
    Uuid,
    #[serde(rename = "hex")]
    Hex,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GroupDefinition {
    #[serde(default)]
    pub description: String,
    pub secrets: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ProviderSecretOptions {
    #[serde(default)]
    pub scope: Option<String>,       // e.g., "environment" vs "repository" for GitHub
    #[serde(default)]
    pub key_name: Option<String>,    // Override the key name in the provider
}
```

### 1.4 Provider Trait

```rust
// src/providers/traits.rs

use async_trait::async_trait;
use std::collections::HashMap;
use crate::schema::types::ProviderConfig;

/// Represents the outcome of a single secret operation
#[derive(Debug, Clone)]
pub enum SecretOperationResult {
    Success,
    Created,
    Updated,
    Skipped { reason: String },
    Error { message: String },
}

/// A secret value with optional metadata
#[derive(Debug, Clone)]
pub struct SecretValue {
    pub key: String,
    pub value: String,
    pub metadata: HashMap<String, String>,
}

/// Core provider trait - every backend implements this
#[async_trait]
pub trait SecretProvider: Send + Sync {
    /// Display name for this provider
    fn name(&self) -> &str;

    /// Check if the provider is available and authenticated
    async fn health_check(&self) -> Result<(), ProviderError>;

    /// Retrieve a single secret
    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError>;

    /// Retrieve all secrets managed by this provider
    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError>;

    /// Set a single secret
    async fn set(&self, key: &str, value: &str) -> Result<SecretOperationResult, ProviderError>;

    /// Set multiple secrets at once (providers can optimize batch operations)
    async fn set_many(&self, secrets: &[(&str, &str)]) -> Result<Vec<(String, SecretOperationResult)>, ProviderError> {
        let mut results = Vec::new();
        for (key, value) in secrets {
            let result = self.set(key, value).await?;
            results.push((key.to_string(), result));
        }
        Ok(results)
    }

    /// Delete a secret
    async fn delete(&self, key: &str) -> Result<SecretOperationResult, ProviderError>;

    /// Check if a secret exists (without retrieving the value)
    async fn exists(&self, key: &str) -> Result<bool, ProviderError>;

    /// List all secret keys (without values, for security)
    async fn list_keys(&self) -> Result<Vec<String>, ProviderError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("Authentication failed: {0}")]
    AuthenticationError(String),

    #[error("Secret not found: {0}")]
    NotFound(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("Provider not available: {0}")]
    Unavailable(String),

    #[error("Rate limited: retry after {0} seconds")]
    RateLimited(u64),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("Provider error: {0}")]
    Other(String),
}

/// Factory function to create providers from config
pub fn create_provider(config: &ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile { path, create_if_missing } => {
            Ok(Box::new(super::env_file::EnvFileProvider::new(
                path.clone(),
                *create_if_missing,
            )))
        }
        // Phase 2 providers return an error in Phase 1
        _ => Err(ProviderError::Unavailable(
            "This provider is not yet implemented. Coming in Phase 2.".into()
        )),
    }
}
```

### 1.5 `.env` File Provider (MVP)

```rust
// src/providers/env_file.rs

use async_trait::async_trait;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::fs;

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

    async fn read_env_file(&self) -> Result<Vec<(String, String, Option<String>)>, ProviderError> {
        // Returns (key, value, comment_above) to preserve file structure
        if !self.path.exists() {
            if self.create_if_missing {
                return Ok(Vec::new());
            }
            return Err(ProviderError::Unavailable(
                format!("File not found: {}", self.path.display())
            ));
        }

        let content = fs::read_to_string(&self.path).await?;
        let mut entries = Vec::new();
        let mut pending_comment: Option<String> = None;

        for line in content.lines() {
            let trimmed = line.trim();

            if trimmed.is_empty() {
                pending_comment = None;
                continue;
            }

            if trimmed.starts_with('#') {
                pending_comment = Some(trimmed.to_string());
                continue;
            }

            if let Some(eq_pos) = trimmed.find('=') {
                let key = trimmed[..eq_pos].trim().to_string();
                let value = trimmed[eq_pos + 1..].trim().to_string();
                // Strip surrounding quotes
                let value = value
                    .strip_prefix('"').and_then(|v| v.strip_suffix('"'))
                    .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                    .unwrap_or(&value)
                    .to_string();

                entries.push((key, value, pending_comment.take()));
            }
        }

        Ok(entries)
    }

    async fn write_env_file(&self, entries: &[(String, String, Option<String>)]) -> Result<(), ProviderError> {
        let mut content = String::new();

        // Add header
        content.push_str("# Managed by SecretWeaver - Do not edit directly\n");
        content.push_str(&format!("# Last updated: {}\n\n", chrono::Utc::now().to_rfc3339()));

        for (key, value, comment) in entries {
            if let Some(comment) = comment {
                content.push_str(comment);
                content.push('\n');
            }

            // Quote values that contain spaces, #, or special chars
            if value.contains(' ') || value.contains('#') || value.contains('=') || value.is_empty() {
                content.push_str(&format!("{}=\"{}\"\n", key, value));
            } else {
                content.push_str(&format!("{}={}\n", key, value));
            }
        }

        // Ensure parent directory exists
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).await?;
        }

        fs::write(&self.path, content).await?;
        Ok(())
    }
}

#[async_trait]
impl SecretProvider for EnvFileProvider {
    fn name(&self) -> &str {
        "env_file"
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        if self.path.exists() || self.create_if_missing {
            Ok(())
        } else {
            Err(ProviderError::Unavailable(
                format!("File does not exist: {}", self.path.display())
            ))
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let entries = self.read_env_file().await?;
        Ok(entries.into_iter()
            .find(|(k, _, _)| k == key)
            .map(|(k, v, _)| SecretValue {
                key: k,
                value: v,
                metadata: HashMap::new(),
            }))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let entries = self.read_env_file().await?;
        Ok(entries.into_iter()
            .map(|(k, v, _)| SecretValue {
                key: k,
                value: v,
                metadata: HashMap::new(),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<SecretOperationResult, ProviderError> {
        let mut entries = self.read_env_file().await?;
        let mut found = false;

        for entry in &mut entries {
            if entry.0 == key {
                entry.1 = value.to_string();
                found = true;
                break;
            }
        }

        if !found {
            entries.push((key.to_string(), value.to_string(), None));
        }

        self.write_env_file(&entries).await?;

        if found {
            Ok(SecretOperationResult::Updated)
        } else {
            Ok(SecretOperationResult::Created)
        }
    }

    async fn delete(&self, key: &str) -> Result<SecretOperationResult, ProviderError> {
        let mut entries = self.read_env_file().await?;
        let initial_len = entries.len();
        entries.retain(|(k, _, _)| k != key);

        if entries.len() < initial_len {
            self.write_env_file(&entries).await?;
            Ok(SecretOperationResult::Success)
        } else {
            Ok(SecretOperationResult::Skipped {
                reason: "Key not found".to_string(),
            })
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let entries = self.read_env_file().await?;
        Ok(entries.iter().any(|(k, _, _)| k == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let entries = self.read_env_file().await?;
        Ok(entries.into_iter().map(|(k, _, _)| k).collect())
    }
}
```

### 1.6 Dependency Graph & Validation Engine

```rust
// src/schema/dependency.rs

use std::collections::{HashMap, HashSet, VecDeque};
use crate::schema::types::*;

#[derive(Debug)]
pub struct DependencyGraph {
    /// secret_name -> set of secrets it depends on
    edges: HashMap<String, HashSet<String>>,
    /// Reverse: secret_name -> set of secrets that depend on it
    reverse_edges: HashMap<String, HashSet<String>>,
}

impl DependencyGraph {
    pub fn build(schema: &SecretWeaverSchema) -> Result<Self, DependencyError> {
        let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
        let mut reverse_edges: HashMap<String, HashSet<String>> = HashMap::new();

        for (name, definition) in &schema.secrets {
            let deps: HashSet<String> = definition.depends_on.iter().cloned().collect();

            // Validate that dependencies reference existing secrets
            for dep in &deps {
                if !schema.secrets.contains_key(dep) {
                    return Err(DependencyError::UnknownDependency {
                        secret: name.clone(),
                        dependency: dep.clone(),
                    });
                }
                reverse_edges
                    .entry(dep.clone())
                    .or_default()
                    .insert(name.clone());
            }

            edges.insert(name.clone(), deps);
        }

        let graph = Self { edges, reverse_edges };
        graph.check_cycles()?;
        Ok(graph)
    }

    fn check_cycles(&self) -> Result<(), DependencyError> {
        // Kahn's algorithm for topological sort - if it can't complete, there's a cycle
        let mut in_degree: HashMap<String, usize> = HashMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();

        for key in self.edges.keys() {
            in_degree.entry(key.clone()).or_insert(0);
            for dep in &self.edges[key] {
                *in_degree.entry(dep.clone()).or_insert(0) += 0; // ensure it exists
            }
        }

        // Calculate actual in-degrees from reverse_edges
        for (_, dependents) in &self.reverse_edges {
            for dep in dependents {
                *in_degree.entry(dep.clone()).or_insert(0) += 1;
            }
        }

        for (key, &degree) in &in_degree {
            if degree == 0 {
                queue.push_back(key.clone());
            }
        }

        let mut visited = 0;
        while let Some(node) = queue.pop_front() {
            visited += 1;
            if let Some(dependents) = self.reverse_edges.get(&node) {
                for dependent in dependents {
                    let degree = in_degree.get_mut(dependent).unwrap();
                    *degree -= 1;
                    if *degree == 0 {
                        queue.push_back(dependent.clone());
                    }
                }
            }
        }

        if visited != in_degree.len() {
            return Err(DependencyError::CyclicDependency);
        }

        Ok(())
    }

    /// Get resolution order (topological sort)
    pub fn resolution_order(&self) -> Vec<String> {
        let mut in_degree: HashMap<String, usize> = HashMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        let mut result = Vec::new();

        for key in self.edges.keys() {
            in_degree.insert(key.clone(), self.edges[key].len());
        }

        for (key, &degree) in &in_degree {
            if degree == 0 {
                queue.push_back(key.clone());
            }
        }

        while let Some(node) = queue.pop_front() {
            result.push(node.clone());
            if let Some(dependents) = self.reverse_edges.get(&node) {
                for dependent in dependents {
                    let degree = in_degree.get_mut(dependent).unwrap();
                    *degree -= 1;
                    if *degree == 0 {
                        queue.push_back(dependent.clone());
                    }
                }
            }
        }

        result
    }

    /// Given a set of present secrets, determine which dependent secrets are required
    pub fn evaluate_requirements(
        &self,
        present_secrets: &HashMap<String, String>,
        schema: &SecretWeaverSchema,
        stage: &str,
    ) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();

        for (name, definition) in &schema.secrets {
            // Check direct required
            if definition.required.contains(&stage.to_string()) {
                if !present_secrets.contains_key(name) {
                    // Check if all dependencies are met
                    let deps_met = definition.depends_on.iter()
                        .all(|dep| present_secrets.contains_key(dep));

                    if deps_met || definition.depends_on.is_empty() {
                        issues.push(ValidationIssue::Missing {
                            secret: name.clone(),
                            stage: stage.to_string(),
                            reason: "Required secret is missing".to_string(),
                        });
                    } else {
                        issues.push(ValidationIssue::SkippedDueToDependency {
                            secret: name.clone(),
                            stage: stage.to_string(),
                            missing_dependency: definition.depends_on.iter()
                                .find(|dep| !present_secrets.contains_key(*dep))
                                .cloned()
                                .unwrap_or_default(),
                        });
                    }
                }
            }

            // Check conditional requirements
            for condition in &definition.required_when {
                if condition.stages.contains(&stage.to_string()) {
                    if evaluate_condition(&condition.condition, present_secrets) {
                        if !present_secrets.contains_key(name) {
                            issues.push(ValidationIssue::ConditionalMissing {
                                secret: name.clone(),
                                stage: stage.to_string(),
                                condition: condition.condition.clone(),
                            });
                        }
                    }
                }
            }
        }

        issues
    }
}

fn evaluate_condition(condition: &str, secrets: &HashMap<String, String>) -> bool {
    // Simple condition parser: "SECRET_NAME == value", "SECRET_NAME != value", "SECRET_NAME exists"
    let parts: Vec<&str> = condition.split_whitespace().collect();

    match parts.as_slice() {
        [name, "==", value] => {
            secrets.get(*name).map_or(false, |v| v == value)
        }
        [name, "!=", value] => {
            secrets.get(*name).map_or(true, |v| v != value)
        }
        [name, "exists"] => {
            secrets.contains_key(*name)
        }
        [name, "not_exists"] => {
            !secrets.contains_key(*name)
        }
        _ => {
            eprintln!("Warning: Could not parse condition: {}", condition);
            false
        }
    }
}

#[derive(Debug)]
pub enum ValidationIssue {
    Missing {
        secret: String,
        stage: String,
        reason: String,
    },
    ConditionalMissing {
        secret: String,
        stage: String,
        condition: String,
    },
    SkippedDueToDependency {
        secret: String,
        stage: String,
        missing_dependency: String,
    },
    InvalidFormat {
        secret: String,
        stage: String,
        expected: String,
        got: String,
    },
    PatternMismatch {
        secret: String,
        stage: String,
        pattern: String,
    },
    TooShort {
        secret: String,
        stage: String,
        min: usize,
        actual: usize,
    },
    InvalidEnumValue {
        secret: String,
        stage: String,
        allowed: Vec<String>,
        got: String,
    },
}

impl ValidationIssue {
    pub fn severity(&self) -> Severity {
        match self {
            Self::Missing { .. } | Self::ConditionalMissing { .. } => Severity::Error,
            Self::SkippedDueToDependency { .. } => Severity::Warning,
            Self::InvalidFormat { .. } | Self::PatternMismatch { .. }
            | Self::TooShort { .. } | Self::InvalidEnumValue { .. } => Severity::Error,
        }
    }
}

#[derive(Debug)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, thiserror::Error)]
pub enum DependencyError {
    #[error("Unknown dependency: secret '{secret}' depends on '{dependency}' which is not defined")]
    UnknownDependency { secret: String, dependency: String },

    #[error("Cyclic dependency detected in secret definitions")]
    CyclicDependency,
}
```

### 1.7 Validation Engine

```rust
// src/engine/checker.rs

use regex::Regex;
use std::collections::HashMap;
use url::Url;

use crate::schema::types::*;
use crate::schema::dependency::*;
use crate::providers::traits::*;

pub struct ValidationEngine;

impl ValidationEngine {
    pub async fn validate_stage(
        schema: &SecretWeaverSchema,
        stage: &str,
        provider: &dyn SecretProvider,
    ) -> Result<ValidationReport, Box<dyn std::error::Error>> {
        let stage_config = schema.stages.get(stage)
            .ok_or_else(|| format!("Unknown stage: {}", stage))?;

        // Get all current secrets from provider
        let current_secrets = provider.get_all().await?;
        let secret_map: HashMap<String, String> = current_secrets
            .into_iter()
            .map(|s| (s.key, s.value))
            .collect();

        let mut issues = Vec::new();

        // Build dependency graph
        let dep_graph = DependencyGraph::build(schema)?;

        // Check dependencies and requirements
        let dep_issues = dep_graph.evaluate_requirements(&secret_map, schema, stage);
        issues.extend(dep_issues);

        // Validate format and patterns for present secrets
        for (name, definition) in &schema.secrets {
            if let Some(value) = secret_map.get(name) {
                // Format validation
                if let Some(issue) = validate_format(name, value, &definition.format, stage) {
                    issues.push(issue);
                }

                // Pattern validation
                if let Some(pattern) = &definition.pattern {
                    if let Ok(re) = Regex::new(pattern) {
                        if !re.is_match(value) {
                            issues.push(ValidationIssue::PatternMismatch {
                                secret: name.clone(),
                                stage: stage.to_string(),
                                pattern: pattern.clone(),
                            });
                        }
                    }
                }

                // Length validation
                if let Some(min_len) = definition.min_length {
                    if value.len() < min_len {
                        issues.push(ValidationIssue::TooShort {
                            secret: name.clone(),
                            stage: stage.to_string(),
                            min: min_len,
                            actual: value.len(),
                        });
                    }
                }

                // Enum validation
                if definition.format == SecretFormat::Enum && !definition.enum_values.is_empty() {
                    if !definition.enum_values.contains(&value.to_string()) {
                        issues.push(ValidationIssue::InvalidEnumValue {
                            secret: name.clone(),
                            stage: stage.to_string(),
                            allowed: definition.enum_values.clone(),
                            got: value.clone(),
                        });
                    }
                }
            }
        }

        let errors = issues.iter()
            .filter(|i| matches!(i.severity(), Severity::Error))
            .count();
        let warnings = issues.iter()
            .filter(|i| matches!(i.severity(), Severity::Warning))
            .count();

        Ok(ValidationReport {
            stage: stage.to_string(),
            issues,
            total_secrets: schema.secrets.len(),
            present_secrets: secret_map.len(),
            errors,
            warnings,
            passed: errors == 0,
        })
    }
}

fn validate_format(name: &str, value: &str, format: &SecretFormat, stage: &str) -> Option<ValidationIssue> {
    match format {
        SecretFormat::Url => {
            if Url::parse(value).is_err() {
                Some(ValidationIssue::InvalidFormat {
                    secret: name.to_string(),
                    stage: stage.to_string(),
                    expected: "valid URL".to_string(),
                    got: "invalid URL".to_string(),
                })
            } else {
                None
            }
        }
        SecretFormat::Boolean => {
            match value.to_lowercase().as_str() {
                "true" | "false" | "1" | "0" | "yes" | "no" => None,
                _ => Some(ValidationIssue::InvalidFormat {
                    secret: name.to_string(),
                    stage: stage.to_string(),
                    expected: "boolean (true/false/1/0)".to_string(),
                    got: value.to_string(),
                })
            }
        }
        SecretFormat::Integer => {
            if value.parse::<i64>().is_err() {
                Some(ValidationIssue::InvalidFormat {
                    secret: name.to_string(),
                    stage: stage.to_string(),
                    expected: "integer".to_string(),
                    got: value.to_string(),
                })
            } else {
                None
            }
        }
        SecretFormat::Json => {
            if serde_json::from_str::<serde_json::Value>(value).is_err() {
                Some(ValidationIssue::InvalidFormat {
                    secret: name.to_string(),
                    stage: stage.to_string(),
                    expected: "valid JSON".to_string(),
                    got: "invalid JSON".to_string(),
                })
            } else {
                None
            }
        }
        SecretFormat::Base64 => {
            use base64::Engine;
            if base64::engine::general_purpose::STANDARD.decode(value).is_err() {
                Some(ValidationIssue::InvalidFormat {
                    secret: name.to_string(),
                    stage: stage.to_string(),
                    expected: "valid base64".to_string(),
                    got: "invalid base64".to_string(),
                })
            } else {
                None
            }
        }
        SecretFormat::Hex => {
            if !value.chars().all(|c| c.is_ascii_hexdigit()) {
                Some(ValidationIssue::InvalidFormat {
                    secret: name.to_string(),
                    stage: stage.to_string(),
                    expected: "hex string".to_string(),
                    got: "non-hex characters found".to_string(),
                })
            } else {
                None
            }
        }
        _ => None, // String and Pem - permissive for now
    }
}

#[derive(Debug)]
pub struct ValidationReport {
    pub stage: String,
    pub issues: Vec<ValidationIssue>,
    pub total_secrets: usize,
    pub present_secrets: usize,
    pub errors: usize,
    pub warnings: usize,
    pub passed: bool,
}

// PartialEq for SecretFormat needed for enum validation check
impl PartialEq for SecretFormat {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}
```

### 1.8 CLI Definition

```rust
// src/main.rs

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(
    name = "secretweaver",
    about = "Schema-driven development secrets management",
    version,
    long_about = "SecretWeaver manages your development secrets across stages, \
                  platforms, and environments using a declarative schema."
)]
struct Cli {
    /// Path to schema file
    #[arg(short = 'c', long, default_value = "secretweaver.yaml")]
    config: String,

    /// Output format
    #[arg(short, long, default_value = "human")]
    format: OutputFormat,

    /// Non-interactive mode (for CI/CD)
    #[arg(long, env = "CI")]
    ci: bool,

    /// Verbose output
    #[arg(short, long)]
    verbose: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new secretweaver.yaml schema file
    Init {
        /// Template to use
        #[arg(short, long, default_value = "default")]
        template: String,
    },

    /// Validate secrets against the schema for a given stage
    Validate {
        /// Stage to validate
        #[arg(short, long)]
        stage: String,

        /// Only check specific groups
        #[arg(short, long)]
        group: Option<Vec<String>>,

        /// Fail on warnings too
        #[arg(long)]
        strict: bool,
    },

    /// Check the schema file itself for correctness
    Check,

    /// Push secrets from a source to the configured providers
    Push {
        /// Stage to push to
        #[arg(short, long)]
        stage: String,

        /// Source .env file or stdin
        #[arg(short = 'f', long)]
        from: Option<String>,

        /// Only push specific secrets
        #[arg(short, long)]
        keys: Option<Vec<String>>,

        /// Only push secrets in specific groups
        #[arg(short, long)]
        group: Option<Vec<String>>,

        /// Don't actually push, just show what would be done
        #[arg(long)]
        dry_run: bool,

        /// Overwrite existing values
        #[arg(long)]
        force: bool,
    },

    /// Pull secrets from configured providers
    Pull {
        /// Stage to pull from
        #[arg(short, long)]
        stage: String,

        /// Output file (defaults to stage provider config)
        #[arg(short, long)]
        output: Option<String>,

        /// Only pull specific secrets
        #[arg(short, long)]
        keys: Option<Vec<String>>,

        /// Include defaults for missing optional secrets
        #[arg(long)]
        with_defaults: bool,
    },

    /// Show differences between current state and schema
    Diff {
        /// Stage to diff
        #[arg(short, long)]
        stage: String,
    },

    /// Generate a secret value
    Generate {
        /// Secret name from schema
        #[arg(short, long)]
        key: String,

        /// Just output the value, don't write
        #[arg(long)]
        stdout: bool,
    },

    /// List secrets for a stage
    List {
        /// Stage to list
        #[arg(short, long)]
        stage: String,

        /// Show values (DANGEROUS)
        #[arg(long)]
        show_values: bool,

        /// Filter by tag
        #[arg(short, long)]
        tag: Option<Vec<String>>,

        /// Filter by group
        #[arg(short, long)]
        group: Option<Vec<String>>,
    },

    /// Show schema information
    Info,
}

#[derive(Clone, ValueEnum)]
enum OutputFormat {
    Human,
    Json,
    Yaml,
    /// GitHub Actions output format (::set-output, ::error, etc.)
    GithubActions,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    // Set up output based on format & CI mode
    let output_config = OutputConfig {
        format: cli.format.clone(),
        ci_mode: cli.ci,
        verbose: cli.verbose,
    };

    let exit_code = match run(cli, output_config).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Error: {}", e);
            1
        }
    };

    std::process::exit(exit_code);
}

async fn run(cli: Cli, output: OutputConfig) -> Result<i32, Box<dyn std::error::Error>> {
    match cli.command {
        Commands::Init { template } => {
            commands::init::run(&cli.config, &template).await
        }
        Commands::Check => {
            commands::check::run(&cli.config, &output).await
        }
        Commands::Validate { stage, group, strict } => {
            commands::validate::run(&cli.config, &stage, group, strict, &output).await
        }
        Commands::Push { stage, from, keys, group, dry_run, force } => {
            commands::push::run(&cli.config, &stage, from, keys, group, dry_run, force, &output).await
        }
        Commands::Pull { stage, output: out_file, keys, with_defaults } => {
            commands::pull::run(&cli.config, &stage, out_file, keys, with_defaults, &output).await
        }
        Commands::List { stage, show_values, tag, group } => {
            commands::list::run(&cli.config, &stage, show_values, tag, group, &output).await
        }
        Commands::Generate { key, stdout } => {
            commands::generate::run(&cli.config, &key, stdout, &output).await
        }
        Commands::Diff { stage } => {
            commands::diff::run(&cli.config, &stage, &output).await
        }
        Commands::Info => {
            commands::info::run(&cli.config, &output).await
        }
    }
}

struct OutputConfig {
    format: OutputFormat,
    ci_mode: bool,
    verbose: bool,
}
```

### 1.9 CI/CD Integration Example

```yaml
# .github/workflows/validate-secrets.yml
name: Validate Secrets

on:
  pull_request:
    paths:
      - 'secretweaver.yaml'
  push:
    branches: [main]

jobs:
  validate-schema:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Install SecretWeaver
        run: |
          curl -sSL https://github.com/secretweaver/secretweaver/releases/latest/download/secretweaver-linux-amd64 -o /usr/local/bin/secretweaver
          chmod +x /usr/local/bin/secretweaver

      - name: Check schema validity
        run: secretweaver check --format github-actions

      - name: Validate staging secrets
        run: secretweaver validate --stage staging --format github-actions
        env:
          # Provider credentials
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}

      - name: Validate production secrets
        run: secretweaver validate --stage production --strict --format github-actions
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

### 1.10 `Cargo.toml` (MVP Dependencies)

```toml
[package]
name = "secretweaver"
version = "0.1.0"
edition = "2021"
description = "Schema-driven development secrets management"
license = "MIT"

[[bin]]
name = "secretweaver"
path = "src/main.rs"

[dependencies]
# CLI
clap = { version = "4", features = ["derive", "env"] }

# Async runtime
tokio = { version = "1", features = ["full"] }
async-trait = "0.1"

# Serialization
serde = { version = "1", features = ["derive"] }
serde_json = "1"
serde_yaml = "0.9"

# Schema ordering preservation
indexmap = { version = "2", features = ["serde"] }

# Validation
regex = "1"
url = "2"
base64 = "0.22"

# Error handling
thiserror = "1"
anyhow = "1"

# Time
chrono = { version = "0.4", features = ["serde"] }

# Terminal output
colored = "2"
indicatif = "0.17"    # Progress bars
dialoguer = "0.11"    # Interactive prompts

# Secret generation
rand = "0.8"
uuid = { version = "1", features = ["v4"] }

[dev-dependencies]
tempfile = "3"
assert_cmd = "2"
predicates = "3"
```

---

## Phase 2: Environment Featured

### Additional Capabilities
- **Platform providers**: GitHub Actions, AWS Secrets Manager, HashiCorp Vault, Vercel, generic shell
- **Stage inheritance**: Stages can inherit from other stages
- **Diff command**: Show what would change before pushing
- **Multi-provider sync**: Push/pull across multiple providers simultaneously
- **Environment scoping**: Fine-grained control over secret placement

### 2.1 GitHub Actions Provider

```rust
// src/providers/github.rs

use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sodiumoxide::crypto::box_::{self, PublicKey};
use base64::Engine;

use super::traits::*;

pub struct GitHubActionsProvider {
    client: Client,
    repository: String,
    environment: Option<String>,
    token: String,
}

#[derive(Deserialize)]
struct GitHubPublicKey {
    key_id: String,
    key: String,
}

impl GitHubActionsProvider {
    pub fn new(
        repository: String,
        environment: Option<String>,
        token_env_var: Option<String>,
    ) -> Result<Self, ProviderError> {
        let env_var = token_env_var.unwrap_or_else(|| "GITHUB_TOKEN".to_string());
        let token = std::env::var(&env_var)
            .map_err(|_| ProviderError::AuthenticationError(
                format!("Environment variable {} not set", env_var)
            ))?;

        Ok(Self {
            client: Client::new(),
            repository,
            environment,
            token,
        })
    }

    fn api_base(&self) -> String {
        match &self.environment {
            Some(env) => format!(
                "https://api.github.com/repos/{}/environments/{}/secrets",
                self.repository, env
            ),
            None => format!(
                "https://api.github.com/repos/{}/actions/secrets",
                self.repository
            ),
        }
    }

    async fn get_public_key(&self) -> Result<GitHubPublicKey, ProviderError> {
        let url = format!("{}/public-key", self.api_base());
        let resp = self.client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SecretWeaver")
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(ProviderError::Other(
                format!("GitHub API error: {}", resp.status())
            ));
        }

        resp.json().await
            .map_err(|e| ProviderError::Other(e.to_string()))
    }

    fn encrypt_secret(value: &str, public_key_b64: &str) -> Result<String, ProviderError> {
        let pk_bytes = base64::engine::general_purpose::STANDARD
            .decode(public_key_b64)
            .map_err(|e| ProviderError::Other(format!("Invalid public key: {}", e)))?;

        let pk = PublicKey::from_slice(&pk_bytes)
            .ok_or_else(|| ProviderError::Other("Invalid public key length".into()))?;

        let encrypted = box_::seal_precomputed(
            value.as_bytes(),
            &box_::gen_nonce(),
            &box_::precompute(&pk, &box_::gen_keypair().1),
        );

        Ok(base64::engine::general_purpose::STANDARD.encode(encrypted))
    }
}

#[async_trait]
impl SecretProvider for GitHubActionsProvider {
    fn name(&self) -> &str {
        "github_actions"
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        self.get_public_key().await?;
        Ok(())
    }

    async fn get(&self, _key: &str) -> Result<Option<SecretValue>, ProviderError> {
        // GitHub doesn't allow reading secret values, only checking existence
        Err(ProviderError::Other(
            "GitHub Actions secrets are write-only. Use 'exists' to check presence.".into()
        ))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        // Can only list keys, not values
        let keys = self.list_keys().await?;
        Ok(keys.into_iter()
            .map(|k| SecretValue {
                key: k,
                value: "***".to_string(), // GitHub never exposes values
                metadata: HashMap::from([("read_only".to_string(), "true".to_string())]),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<SecretOperationResult, ProviderError> {
        let public_key = self.get_public_key().await?;
        let encrypted = Self::encrypt_secret(value, &public_key.key)?;

        let url = format!("{}/{}", self.api_base(), key);

        let body = serde_json::json!({
            "encrypted_value": encrypted,
            "key_id": public_key.key_id,
        });

        let resp = self.client
            .put(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SecretWeaver")
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        match resp.status().as_u16() {
            201 => Ok(SecretOperationResult::Created),
            204 => Ok(SecretOperationResult::Updated),
            status => Err(ProviderError::Other(
                format!("GitHub API returned status {}", status)
            )),
        }
    }

    async fn delete(&self, key: &str) -> Result<SecretOperationResult, ProviderError> {
        let url = format!("{}/{}", self.api_base(), key);

        let resp = self.client
            .delete(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SecretWeaver")
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        if resp.status().is_success() {
            Ok(SecretOperationResult::Success)
        } else {
            Err(ProviderError::Other(
                format!("GitHub API returned status {}", resp.status())
            ))
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let keys = self.list_keys().await?;
        Ok(keys.contains(&key.to_string()))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        #[derive(Deserialize)]
        struct SecretsResponse {
            secrets: Vec<SecretEntry>,
        }
        #[derive(Deserialize)]
        struct SecretEntry {
            name: String,
        }

        let resp = self.client
            .get(&self.api_base())
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SecretWeaver")
            .send()
            .await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        let body: SecretsResponse = resp.json().await
            .map_err(|e| ProviderError::Other(e.to_string()))?;

        Ok(body.secrets.into_iter().map(|s| s.name).collect())
    }
}
```

### 2.2 Enhanced Schema with Provider-Specific Options

```yaml
# secretweaver.yaml - Phase 2 enhancements

version: "1"

project:
  name: "my-saas-app"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    inherits_from: local            # Inherit missing secrets from local stage
    providers:
      - type: github_actions
        repository: "myorg/myapp"
        environment: "staging"      # GitHub environment scoping
      - type: env_file
        path: ".env.staging"        # Also keep an env file for reference

  production:
    providers:
      - type: github_actions
        repository: "myorg/myapp"
        environment: "production"
      - type: aws_secrets_manager
        region: "us-east-1"
        prefix: "myapp/prod/"

  preview:
    inherits_from: staging
    providers:
      - type: vercel
        project_id: "prj_xxxxx"
        target: ["preview"]
      - type: github_actions
        repository: "myorg/myapp"
        # No environment = repo-level secret (shared across all environments)

secrets:
  GITHUB_CLIENT_ID:
    description: "GitHub OAuth App Client ID"
    required:
      - staging
      - production
    optional:
      - local
      - preview
    # Provider-specific options
    provider_options:
      github_actions:
        scope: "environment"         # Per-environment secret
      vercel:
        target: ["preview", "production"]

  NEXT_PUBLIC_API_URL:
    description: "Public API URL (not sensitive)"
    required:
      - local
      - staging
      - production
      - preview
    sensitive: false
    default:
      local: "http://localhost:3000/api"
      staging: "https://staging-api.myapp.com"
      production: "https://api.myapp.com"
    provider_options:
      github_actions:
        scope: "repository"          # Repo-level, shared by all workflows
      vercel:
        target: ["preview", "production", "development"]
```

### 2.3 Stage Inheritance

```rust
// src/stage/resolver.rs

use std::collections::HashMap;
use crate::schema::types::*;

pub struct StageResolver;

impl StageResolver {
    /// Resolve a stage's effective secrets by following the inheritance chain
    pub fn resolve_inheritance(
        schema: &SecretWeaverSchema,
        stage: &str,
    ) -> Result<Vec<String>, String> {
        let mut chain = Vec::new();
        let mut current = stage.to_string();
        let mut visited = std::collections::HashSet::new();

        loop {
            if visited.contains(&current) {
                return Err(format!("Circular stage inheritance detected: {:?}", chain));
            }
            visited.insert(current.clone());
            chain.push(current.clone());

            let stage_config = schema.stages.get(&current)
                .ok_or_else(|| format!("Unknown stage: {}", current))?;

            match &stage_config.inherits_from {
                Some(parent) => current = parent.clone(),
                None => break,
            }
        }

        chain.reverse(); // Base first, most specific last
        Ok(chain)
    }

    /// Get all secrets applicable to a stage (including inherited)
    pub fn effective_secrets(
        schema: &SecretWeaverSchema,
        stage: &str,
    ) -> Result<HashMap<String, SecretRequirement>, String> {
        let chain = Self::resolve_inheritance(schema, stage)?;
        let mut result = HashMap::new();

        for (name, definition) in &schema.secrets {
            for chain_stage in &chain {
                if definition.required.contains(chain_stage) {
                    result.insert(name.clone(), SecretRequirement::Required);
                } else if definition.optional.contains(chain_stage) {
                    result.entry(name.clone())
                        .or_insert(SecretRequirement::Optional);
                }
            }
        }

        Ok(result)
    }
}

#[derive(Debug, Clone)]
pub enum SecretRequirement {
    Required,
    Optional,
}
```

### 2.4 `diff` Command

```rust
// src/cli/commands/diff.rs

use colored::*;

pub async fn run(
    config_path: &str,
    stage: &str,
    output: &OutputConfig,
) -> Result<i32, Box<dyn std::error::Error>> {
    let schema = load_schema(config_path)?;
    let stage_config = schema.stages.get(stage)
        .ok_or_else(|| format!("Unknown stage: {}", stage))?;

    let provider = create_provider_for_stage(stage_config)?;
    let current_keys = provider.list_keys().await?;
    let effective = StageResolver::effective_secrets(&schema, stage)?;

    println!("{}", format!("=== Diff for stage '{}' ===", stage).bold());
    println!();

    let mut additions = Vec::new();
    let mut extras = Vec::new();

    // Secrets defined in schema but missing from provider
    for (name, requirement) in &effective {
        if !current_keys.contains(name) {
            let status = match requirement {
                SecretRequirement::Required => "MISSING (required)".red(),
                SecretRequirement::Optional => "MISSING (optional)".yellow(),
            };
            additions.push(format!("  + {} [{}]", name, status));
        }
    }

    // Secrets in provider but not in schema
    for key in &current_keys {
        if !effective.contains_key(key) {
            extras.push(format!("  - {} [{}]", key, "NOT IN SCHEMA".cyan()));
        }
    }

    if !additions.is_empty() {
        println!("{}", "Secrets to add:".green().bold());
        for line in &additions {
            println!("{}", line);
        }
    }

    if !extras.is_empty() {
        println!("{}", "\nSecrets not in schema:".yellow().bold());
        for line in &extras {
            println!("{}", line);
        }
    }

    if additions.is_empty() && extras.is_empty() {
        println!("{}", "✓ Everything is in sync!".green().bold());
    }

    Ok(0)
}
```

---

## Phase 3: Fully Featured (Security & Best Practices)

### Additional Capabilities
- **Secret rotation tracking**: Track when secrets were last rotated
- **Security scanning**: Detect weak secrets, leaked patterns
- **Audit logging**: Track who changed what and when
- **Best practices enforcement**: Enforce policies
- **AI assistant** (optional): Natural language interface for secret management
- **Pre-commit hooks**: Prevent secrets from being committed

### 3.1 Security Engine

```rust
// src/security/scanner.rs

use crate::schema::types::*;
use std::collections::HashMap;

pub struct SecurityScanner;

#[derive(Debug)]
pub struct SecurityReport {
    pub findings: Vec<SecurityFinding>,
    pub score: u8,  // 0-100
    pub recommendations: Vec<String>,
}

#[derive(Debug)]
pub struct SecurityFinding {
    pub severity: SecuritySeverity,
    pub category: SecurityCategory,
    pub secret: String,
    pub message: String,
    pub remediation: String,
}

#[derive(Debug)]
pub enum SecuritySeverity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

#[derive(Debug)]
pub enum SecurityCategory {
    WeakSecret,
    DefaultValue,
    ExposedInLogs,
    RotationOverdue,
    InsecurePattern,
    MissingSensitiveFlag,
    HardcodedCredential,
}

impl SecurityScanner {
    pub fn scan(
        schema: &SecretWeaverSchema,
        secrets: &HashMap<String, String>,
        stage: &str,
    ) -> SecurityReport {
        let mut findings = Vec::new();

        for (name, definition) in &schema.secrets {
            if let Some(value) = secrets.get(name) {
                // Check for weak/common secrets
                if definition.sensitive {
                    findings.extend(Self::check_weak_secret(name, value));
                    findings.extend(Self::check_common_patterns(name, value));
                }

                // Check if sensitive values look like they might be defaults/examples
                if definition.sensitive && Self::looks_like_example(value) {
                    findings.push(SecurityFinding {
                        severity: SecuritySeverity::High,
                        category: SecurityCategory::DefaultValue,
                        secret: name.clone(),
                        message: "Value appears to be an example or default".into(),
                        remediation: "Generate a unique secret value".into(),
                    });
                }

                // Check that production doesn't use test keys
                if stage == "production" {
                    findings.extend(Self::check_production_safety(name, value));
                }
            }

            // Check that sensitive secrets have adequate min_length
            if definition.sensitive && definition.min_length.unwrap_or(0) < 16 {
                findings.push(SecurityFinding {
                    severity: SecuritySeverity::Medium,
                    category: SecurityCategory::InsecurePattern,
                    secret: name.clone(),
                    message: "Sensitive secret has no or low minimum length requirement".into(),
                    remediation: "Set min_length to at least 32 for sensitive secrets".into(),
                });
            }
        }

        let score = Self::calculate_score(&findings);
        let recommendations = Self::generate_recommendations(&findings, schema);

        SecurityReport {
            findings,
            score,
            recommendations,
        }
    }

    fn check_weak_secret(name: &str, value: &str) -> Vec<SecurityFinding> {
        let mut findings = Vec::new();

        let weak_patterns = [
            "password", "secret", "123456", "admin", "test",
            "default", "changeme", "example", "placeholder",
        ];

        let value_lower = value.to_lowercase();
        for pattern in &weak_patterns {
            if value_lower.contains(pattern) {
                findings.push(SecurityFinding {
                    severity: SecuritySeverity::Critical,
                    category: SecurityCategory::WeakSecret,
                    secret: name.to_string(),
                    message: format!("Secret value contains weak pattern: '{}'", pattern),
                    remediation: "Use a cryptographically random value. Run `secretweaver generate`".into(),
                });
                break;
            }
        }

        // Entropy check
        if value.len() < 16 {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::High,
                category: SecurityCategory::WeakSecret,
                secret: name.to_string(),
                message: format!("Secret is too short ({} chars)", value.len()),
                remediation: "Use at least 32 characters for sensitive secrets".into(),
            });
        }

        findings
    }

    fn check_production_safety(name: &str, value: &str) -> Vec<SecurityFinding> {
        let mut findings = Vec::new();

        // Stripe test keys in production
        if value.starts_with("sk_test_") || value.starts_with("pk_test_") {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::Critical,
                category: SecurityCategory::InsecurePattern,
                secret: name.to_string(),
                message: "Test API key detected in production".into(),
                remediation: "Use live/production API keys for the production stage".into(),
            });
        }

        // Localhost URLs in production
        if value.contains("localhost") || value.contains("127.0.0.1") {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::High,
                category: SecurityCategory::InsecurePattern,
                secret: name.to_string(),
                message: "Localhost reference detected in production".into(),
                remediation: "Use production hostnames/URLs".into(),
            });
        }

        findings
    }

    fn check_common_patterns(name: &str, value: &str) -> Vec<SecurityFinding> {
        let mut findings = Vec::new();

        // Check for what appears to be a hardcoded JWT
        if value.starts_with("eyJ") && value.contains('.') {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::High,
                category: SecurityCategory::HardcodedCredential,
                secret: name.to_string(),
                message: "Value appears to be a JWT token - these expire".into(),
                remediation: "Use a service account or API key instead of a JWT".into(),
            });
        }

        findings
    }

    fn looks_like_example(value: &str) -> bool {
        let examples = [
            "xxx", "your-", "replace-", "<", "TODO", "CHANGEME",
            "example.com", "sample", "dummy",
        ];
        let lower = value.to_lowercase();
        examples.iter().any(|e| lower.contains(e))
    }

    fn calculate_score(findings: &[SecurityFinding]) -> u8 {
        let mut score: i32 = 100;
        for finding in findings {
            match finding.severity {
                SecuritySeverity::Critical => score -= 25,
                SecuritySeverity::High => score -= 15,
                SecuritySeverity::Medium => score -= 10,
                SecuritySeverity::Low => score -= 5,
                SecuritySeverity::Info => score -= 1,
            }
        }
        score.max(0) as u8
    }

    fn generate_recommendations(
        findings: &[SecurityFinding],
        _schema: &SecretWeaverSchema,
    ) -> Vec<String> {
        let mut recommendations = Vec::new();

        let has_critical = findings.iter()
            .any(|f| matches!(f.severity, SecuritySeverity::Critical));

        if has_critical {
            recommendations.push(
                "🚨 Critical security issues found! Address these before deploying.".into()
            );
        }

        let weak_count = findings.iter()
            .filter(|f| matches!(f.category, SecurityCategory::WeakSecret))
            .count();

        if weak_count > 0 {
            recommendations.push(format!(
                "🔑 {} weak secret(s) detected. Use `secretweaver generate` to create strong values.",
                weak_count
            ));
        }

        recommendations
    }
}
```

### 3.2 Rotation Tracking

```yaml
# .secretweaver/rotation.yaml (auto-managed)
secrets:
  API_SECRET_KEY:
    last_rotated: "2024-01-15T10:30:00Z"
    rotation_policy: "90d"           # Every 90 days
    rotated_by: "user@example.com"
    next_rotation: "2024-04-14T10:30:00Z"

  DATABASE_URL:
    last_rotated: "2024-02-01T08:00:00Z"
    rotation_policy: "180d"
    rotated_by: "ci-pipeline"
    next_rotation: "2024-07-30T08:00:00Z"
```

### 3.3 Best Practices Enforcement (`.secretweaver/policies.yaml`)

```yaml
# Policies that can be enforced via CI/CD
policies:
  require_sensitive_flag:
    description: "All secrets matching patterns must be marked sensitive"
    patterns:
      - "*_KEY"
      - "*_SECRET"
      - "*_TOKEN"
      - "*_PASSWORD"
      - "*_DSN"
    action: "error"

  minimum_key_length:
    description: "Sensitive secrets must have min_length >= 32"
    min_length: 32
    applies_to: "sensitive"
    action: "warn"

  no_defaults_in_production:
    description: "Production stage must not use default values for sensitive secrets"
    stages: ["production"]
    applies_to: "sensitive"
    action: "error"

  rotation_required:
    description: "Sensitive secrets must be rotated within policy"
    applies_to: "sensitive"
    action: "warn"

  require_description:
    description: "All secrets must have a description"
    action: "warn"
```

### 3.4 Pre-commit Hook

```bash
#!/bin/bash
# .git/hooks/pre-commit (installed via `secretweaver hooks install`)

# Check if any staged files might contain secrets
STAGED_FILES=$(git diff --cached --name-only --diff-filter=ACM)

# Run SecretWeaver's leak detection
secretweaver scan-files $STAGED_FILES --format json --ci

if [ $? -ne 0 ]; then
    echo ""
    echo "⚠️  SecretWeaver detected potential secrets in staged files!"
    echo "   Run 'secretweaver scan-files --show-details' for more info."
    echo "   Use 'git commit --no-verify' to bypass (not recommended)."
    exit 1
fi
```

### 3.5 AI Assistant (Optional Feature, Phase 3)

```rust
// src/ai/assistant.rs

/// The AI assistant wraps an LLM API to provide natural-language
/// interaction with SecretWeaver. It NEVER sends actual secret values
/// to the AI - only schema structure, key names, and metadata.

pub struct SecretWeaverAssistant {
    llm_client: Box<dyn LlmClient>,
    schema: SecretWeaverSchema,
}

/// System prompt that constrains the AI to only use SecretWeaver commands
const SYSTEM_PROMPT: &str = r#"
You are a SecretWeaver assistant. You help users manage their development secrets
using the SecretWeaver CLI. You can:

1. Explain what secrets are needed for a stage
2. Help construct secretweaver.yaml schemas
3. Guide users through setting up providers
4. Recommend security best practices
5. Generate CLI commands the user should run

IMPORTANT:
- NEVER ask the user to share actual secret values
- NEVER output example secret values that look real
- Always use placeholder values like <YOUR_VALUE_HERE>
- Recommend `secretweaver generate` for creating values
- You have access to the schema structure (key names, formats, stages) but NOT values
"#;

impl SecretWeaverAssistant {
    pub async fn chat(&self, user_message: &str) -> Result<String, Box<dyn std::error::Error>> {
        // Prepare context (schema structure only, never values)
        let context = self.build_safe_context();

        let response = self.llm_client.complete(&[
            Message::system(SYSTEM_PROMPT),
            Message::system(&format!("Current schema context:\n{}", context)),
            Message::user(user_message),
        ]).await?;

        Ok(response)
    }

    fn build_safe_context(&self) -> String {
        // Only includes key names, formats, stages, groups - never values
        let mut ctx = String::new();
        ctx.push_str(&format!("Project: {}\n", self.schema.project.name));
        ctx.push_str(&format!("Stages: {:?}\n", self.schema.stages.keys().collect::<Vec<_>>()));
        ctx.push_str("Secrets:\n");
        for (name, def) in &self.schema.secrets {
            ctx.push_str(&format!(
                "  - {} (format: {:?}, required: {:?}, sensitive: {})\n",
                name, def.format, def.required, def.sensitive
            ));
        }
        ctx
    }
}
```

---

## Usage Examples

### Quick Start

```bash
# Initialize a new project
$ secretweaver init
✓ Created secretweaver.yaml with default template

# Validate local development environment
$ secretweaver validate --stage local
╭─────────────────────────────────────────────────────╮
│ Validation Report: local                            │
├─────────────────────────────────────────────────────┤
│ ✓ DATABASE_URL          present, valid              │
│ ✓ REDIS_URL             present, valid              │
│ ✓ API_SECRET_KEY        present, valid              │
│ ○ STRIPE_SECRET_KEY     optional, not set            │
│ ○ STRIPE_WEBHOOK_SECRET skipped (STRIPE_SECRET_KEY  │
│                         not set)                     │
│ ✓ ENABLE_BILLING        present, valid (false)      │
│ ○ SENTRY_DSN            optional, not set            │
│ ✓ LOG_LEVEL             present, valid (debug)       │
├─────────────────────────────────────────────────────┤
│ Result: PASS  (6/6 required, 0 errors, 0 warnings) │
╰─────────────────────────────────────────────────────╯

# Push secrets to GitHub Actions staging environment
$ secretweaver push --stage staging --from .env.staging
Pushing 8 secrets to github_actions (myorg/myapp → staging)...
  ✓ DATABASE_URL          [created]
  ✓ REDIS_URL             [created]
  ✓ API_SECRET_KEY        [created]
  ✓ STRIPE_SECRET_KEY     [created]
  ✓ STRIPE_WEBHOOK_SECRET [created]
  ✓ ENABLE_BILLING        [created]
  ✓ SENTRY_DSN            [created]
  ✓ LOG_LEVEL             [created]
Done! 8 secrets pushed successfully.

# Generate a secure value
$ secretweaver generate --key API_SECRET_KEY --stdout
kX9mQ2vL8nR4wF6jH1pT3yB7cA0eI5sD9gK2mN4qR6tU8xW1zJ3

# Security scan (Phase 3)
$ secretweaver scan --stage production
╭──────────────────────────────────────────────────────╮
│ Security Score: 72/100                               │
├──────────────────────────────────────────────────────┤
│ 🚨 CRITICAL: STRIPE_SECRET_KEY uses test key in     │
│              production (sk_test_...)                │
│ ⚠️  HIGH:    API_SECRET_KEY is only 24 chars        │
│              (minimum recommended: 32)              │
│ ℹ️  INFO:    LOG_LEVEL set to 'debug' in production │
│              (recommended: 'warn' or 'error')       │
├──────────────────────────────────────────────────────┤
│ Recommendations:                                    │
│ 1. Replace test Stripe key with live key            │
│ 2. Regenerate API_SECRET_KEY with longer value      │
│ 3. Set LOG_LEVEL to 'warn' for production           │
╰──────────────────────────────────────────────────────╯
```

---

## Milestone Summary

| Feature | Phase 1 (MVP) | Phase 2 (Environment) | Phase 3 (Full) |
|---------|:---:|:---:|:---:|
| YAML Schema definition | ✅ | ✅ | ✅ |
| .env file provider | ✅ | ✅ | ✅ |
| Format validation | ✅ | ✅ | ✅ |
| Dependency graph | ✅ | ✅ | ✅ |
| CI/CD mode (exit codes, JSON) | ✅ | ✅ | ✅ |
| `init`, `validate`, `check`, `push`, `pull` | ✅ | ✅ | ✅ |
| Secret generation | ✅ | ✅ | ✅ |
| GitHub Actions provider | | ✅ | ✅ |
| AWS Secrets Manager provider | | ✅ | ✅ |
| HashiCorp Vault provider | | ✅ | ✅ |
| Vercel provider | | ✅ | ✅ |
| Generic shell provider | | ✅ | ✅ |
| Stage inheritance | | ✅ | ✅ |
| `diff` command | | ✅ | ✅ |
| Environment scoping (GH, Vercel) | | ✅ | ✅ |
| Security scanning | | | ✅ |
| Rotation tracking | | | ✅ |
| Policy enforcement | | | ✅ |
| Pre-commit hooks | | | ✅ |
| Audit logging | | | ✅ |
| AI assistant (optional) | | | ✅ |

---

This gives you a complete, extensible, production-ready architecture. Want me to dive deeper into any specific part—implementation of a particular command, testing strategy, the provider plugin system, or the distribution/packaging approach?
