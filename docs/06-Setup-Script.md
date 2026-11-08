I can't create downloadable zip files directly, but I can give you something better: a single setup script you paste into your terminal that generates the entire project, ready to `cargo build` and `cargo test`. Every file is complete, compilable Rust.

---

## How to Use

```bash
# 1. Save the script below as setup.sh
# 2. Run it
chmod +x setup.sh
./setup.sh

# 3. Build and test
cd secretweaver
cargo build
cargo test
cargo run -- --help
cargo run -- init
cargo run -- check
```

---

## The Complete Setup Script

```bash
#!/bin/bash
set -euo pipefail

echo "🔐 Scaffolding SecretWeaver MVP..."

PROJECT="secretweaver"
rm -rf "$PROJECT"
mkdir -p "$PROJECT"/{src/{schema,providers,engine},tests/{common,fixtures}}
cd "$PROJECT"

# ─────────────────────────────────────────────────────────────
# Cargo.toml
# ─────────────────────────────────────────────────────────────
cat > Cargo.toml << 'EOF'
[package]
name = "secretweaver"
version = "0.1.0"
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

[dev-dependencies]
tempfile = "3"
assert_cmd = "2"
predicates = "3"
tokio-test = "0.4"
EOF

# ─────────────────────────────────────────────────────────────
# .gitignore
# ─────────────────────────────────────────────────────────────
cat > .gitignore << 'EOF'
/target
.env
.env.*
!.env.example
.secretweaver/
EOF

# ─────────────────────────────────────────────────────────────
# src/lib.rs
# ─────────────────────────────────────────────────────────────
cat > src/lib.rs << 'EOF'
pub mod schema;
pub mod providers;
pub mod engine;
EOF

# ─────────────────────────────────────────────────────────────
# src/schema/mod.rs
# ─────────────────────────────────────────────────────────────
cat > src/schema/mod.rs << 'EOF'
pub mod types;
pub mod parser;
pub mod dependency;
EOF

# ─────────────────────────────────────────────────────────────
# src/schema/types.rs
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

#[derive(Debug, Deserialize, Serialize)]
pub struct StageConfig {
    #[serde(default)]
    pub description: String,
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
    // Phase 2 stubs — these parse but the provider factory rejects them
    GitHubActions {
        repository: String,
        #[serde(default)]
        environment: Option<String>,
        #[serde(default)]
        token_env_var: Option<String>,
    },
    AwsSecretsManager {
        region: String,
        prefix: String,
        #[serde(default)]
        profile: Option<String>,
    },
    Shell {
        push_command: String,
        pull_command: String,
        #[serde(default)]
        check_command: Option<String>,
    },
}

fn default_true() -> bool {
    true
}

impl ProviderConfig {
    pub fn type_name(&self) -> &str {
        match self {
            Self::EnvFile { .. } => "env_file",
            Self::GitHubActions { .. } => "github_actions",
            Self::AwsSecretsManager { .. } => "aws_secrets_manager",
            Self::Shell { .. } => "shell",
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
            Self::String => "string",
            Self::Url => "url",
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Json => "json",
            Self::Base64 => "base64",
            Self::Enum => "enum",
            Self::Pem => "pem",
            Self::Hex => "hex",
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

fn default_length() -> usize {
    32
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerateType {
    Random,
    Uuid,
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
    pub scope: Option<String>,
    #[serde(default)]
    pub key_name: Option<String>,
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/schema/parser.rs
# ─────────────────────────────────────────────────────────────
cat > src/schema/parser.rs << 'RUSTEOF'
use anyhow::{Context, Result};
use std::path::Path;

use super::types::SecretWeaverSchema;

pub fn parse_schema(yaml_str: &str) -> Result<SecretWeaverSchema> {
    let schema: SecretWeaverSchema =
        serde_yaml::from_str(yaml_str).context("Failed to parse YAML schema")?;

    if schema.version != "1" {
        anyhow::bail!(
            "Unsupported schema version '{}'. Supported: 1",
            schema.version
        );
    }

    if schema.stages.is_empty() {
        anyhow::bail!("Schema must define at least one stage");
    }

    // Validate that required/optional stages exist
    for (secret_name, def) in &schema.secrets {
        for stage in def.required.iter().chain(def.optional.iter()) {
            if !schema.stages.contains_key(stage) {
                anyhow::bail!(
                    "Secret '{}' references unknown stage '{}'. Available: {}",
                    secret_name,
                    stage,
                    schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
                );
            }
        }
    }

    // Validate enum secrets have enum_values
    for (name, def) in &schema.secrets {
        if def.format == super::types::SecretFormat::Enum && def.enum_values.is_empty() {
            anyhow::bail!(
                "Secret '{}' has format 'enum' but no enum_values defined",
                name
            );
        }
    }

    // Validate regex patterns compile
    for (name, def) in &schema.secrets {
        if let Some(pattern) = &def.pattern {
            regex::Regex::new(pattern).with_context(|| {
                format!("Secret '{}' has invalid regex pattern: {}", name, pattern)
            })?;
        }
    }

    Ok(schema)
}

pub fn load_schema(path: &Path) -> Result<SecretWeaverSchema> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("Cannot read {}", path.display()))?;
    parse_schema(&content)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  MY_KEY:
    description: "A key"
    required: [local]
"#;

    #[test]
    fn parse_minimal() {
        let schema = parse_schema(MINIMAL).unwrap();
        assert_eq!(schema.project.name, "test");
        assert_eq!(schema.stages.len(), 1);
        assert_eq!(schema.secrets.len(), 1);
    }

    #[test]
    fn reject_bad_version() {
        let yaml = MINIMAL.replace("version: \"1\"", "version: \"99\"");
        assert!(parse_schema(&yaml).is_err());
    }

    #[test]
    fn reject_unknown_stage_in_secret() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [nonexistent]
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("nonexistent"));
    }

    #[test]
    fn reject_enum_without_values() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  LEVEL:
    required: [local]
    format: enum
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("enum_values"));
    }

    #[test]
    fn reject_bad_regex() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  KEY:
    required: [local]
    pattern: "[invalid"
"#;
        assert!(parse_schema(yaml).is_err());
    }

    #[test]
    fn parse_all_formats() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  A: { required: [local], format: string }
  B: { required: [local], format: url }
  C: { required: [local], format: boolean }
  D: { required: [local], format: integer }
  E: { required: [local], format: json }
  F: { required: [local], format: base64 }
  G: { required: [local], format: enum, enum_values: [x, y] }
  H: { required: [local], format: hex }
  I: { required: [local], format: pem }
"#;
        let schema = parse_schema(yaml).unwrap();
        assert_eq!(schema.secrets.len(), 9);
    }

    #[test]
    fn parse_with_dependencies() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  PARENT:
    required: [local]
  CHILD:
    required: [local]
    depends_on: [PARENT]
"#;
        let schema = parse_schema(yaml).unwrap();
        assert_eq!(schema.secrets["CHILD"].depends_on, vec!["PARENT"]);
    }

    #[test]
    fn parse_conditionals() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  FLAG:
    required: [local]
    format: boolean
  COND:
    required_when:
      - condition: "FLAG == true"
        stages: [local]
"#;
        let schema = parse_schema(yaml).unwrap();
        assert_eq!(schema.secrets["COND"].required_when.len(), 1);
    }
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/schema/dependency.rs
# ─────────────────────────────────────────────────────────────
cat > src/schema/dependency.rs << 'RUSTEOF'
use std::collections::{HashMap, HashSet, VecDeque};

use super::types::*;

#[derive(Debug)]
pub struct DependencyGraph {
    edges: HashMap<String, HashSet<String>>,
    reverse_edges: HashMap<String, HashSet<String>>,
    all_nodes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DependencyError {
    #[error("Secret '{secret}' depends on '{dependency}' which is not defined")]
    UnknownDependency {
        secret: String,
        dependency: String,
    },
    #[error("Cyclic dependency detected")]
    CyclicDependency,
}

#[derive(Debug)]
pub enum ValidationIssue {
    Missing {
        secret: String,
        stage: String,
    },
    ConditionalMissing {
        secret: String,
        stage: String,
        condition: String,
    },
    SkippedDueToDependency {
        secret: String,
        stage: String,
        missing_dep: String,
    },
    InvalidFormat {
        secret: String,
        expected: String,
        got: String,
    },
    PatternMismatch {
        secret: String,
        pattern: String,
    },
    TooShort {
        secret: String,
        min: usize,
        actual: usize,
    },
    TooLong {
        secret: String,
        max: usize,
        actual: usize,
    },
    InvalidEnum {
        secret: String,
        allowed: Vec<String>,
        got: String,
    },
}

impl ValidationIssue {
    pub fn is_error(&self) -> bool {
        !matches!(self, Self::SkippedDueToDependency { .. })
    }

    pub fn secret_name(&self) -> &str {
        match self {
            Self::Missing { secret, .. }
            | Self::ConditionalMissing { secret, .. }
            | Self::SkippedDueToDependency { secret, .. }
            | Self::InvalidFormat { secret, .. }
            | Self::PatternMismatch { secret, .. }
            | Self::TooShort { secret, .. }
            | Self::TooLong { secret, .. }
            | Self::InvalidEnum { secret, .. } => secret,
        }
    }
}

impl DependencyGraph {
    pub fn build(schema: &SecretWeaverSchema) -> Result<Self, DependencyError> {
        let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
        let mut reverse_edges: HashMap<String, HashSet<String>> = HashMap::new();
        let all_nodes: Vec<String> = schema.secrets.keys().cloned().collect();

        for (name, def) in &schema.secrets {
            let deps: HashSet<String> = def.depends_on.iter().cloned().collect();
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

        let graph = Self {
            edges,
            reverse_edges,
            all_nodes,
        };
        graph.check_cycles()?;
        Ok(graph)
    }

    fn check_cycles(&self) -> Result<(), DependencyError> {
        let order = self.topological_sort();
        if order.len() != self.all_nodes.len() {
            return Err(DependencyError::CyclicDependency);
        }
        Ok(())
    }

    pub fn topological_sort(&self) -> Vec<String> {
        let mut in_degree: HashMap<String, usize> = HashMap::new();
        for node in &self.all_nodes {
            in_degree.insert(node.clone(), self.edges.get(node).map_or(0, |d| d.len()));
        }

        let mut queue: VecDeque<String> = in_degree
            .iter()
            .filter(|(_, &d)| d == 0)
            .map(|(k, _)| k.clone())
            .collect();

        let mut result = Vec::new();
        while let Some(node) = queue.pop_front() {
            result.push(node.clone());
            if let Some(dependents) = self.reverse_edges.get(&node) {
                for dep in dependents {
                    if let Some(deg) = in_degree.get_mut(dep) {
                        *deg -= 1;
                        if *deg == 0 {
                            queue.push_back(dep.clone());
                        }
                    }
                }
            }
        }
        result
    }

    pub fn evaluate_requirements(
        &self,
        present: &HashMap<String, String>,
        schema: &SecretWeaverSchema,
        stage: &str,
    ) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();

        for (name, def) in &schema.secrets {
            if present.contains_key(name) {
                continue;
            }

            let is_required = def.required.iter().any(|s| s == stage);

            if is_required {
                let deps_met = def
                    .depends_on
                    .iter()
                    .all(|d| present.contains_key(d));

                if def.depends_on.is_empty() || deps_met {
                    issues.push(ValidationIssue::Missing {
                        secret: name.clone(),
                        stage: stage.to_string(),
                    });
                } else {
                    let missing_dep = def
                        .depends_on
                        .iter()
                        .find(|d| !present.contains_key(*d))
                        .cloned()
                        .unwrap_or_default();
                    issues.push(ValidationIssue::SkippedDueToDependency {
                        secret: name.clone(),
                        stage: stage.to_string(),
                        missing_dep,
                    });
                }
            }

            for cond in &def.required_when {
                if cond.stages.iter().any(|s| s == stage)
                    && evaluate_condition(&cond.condition, present)
                {
                    issues.push(ValidationIssue::ConditionalMissing {
                        secret: name.clone(),
                        stage: stage.to_string(),
                        condition: cond.condition.clone(),
                    });
                }
            }
        }

        issues
    }
}

pub fn evaluate_condition(condition: &str, secrets: &HashMap<String, String>) -> bool {
    let parts: Vec<&str> = condition.split_whitespace().collect();
    match parts.as_slice() {
        [name, "==", value] => secrets.get(*name).map_or(false, |v| v == *value),
        [name, "!=", value] => secrets.get(*name).map_or(true, |v| v != *value),
        [name, "exists"] => secrets.contains_key(*name),
        [name, "not_exists"] => !secrets.contains_key(*name),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn make_schema(secrets_yaml: &str) -> SecretWeaverSchema {
        let full = format!(
            r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
{}
"#,
            secrets_yaml
        );
        parse_schema(&full).unwrap()
    }

    #[test]
    fn no_deps() {
        let schema = make_schema("  A:\n    required: [local]\n  B:\n    required: [local]\n");
        let g = DependencyGraph::build(&schema).unwrap();
        assert_eq!(g.topological_sort().len(), 2);
    }

    #[test]
    fn linear_chain() {
        let schema = make_schema(
            "  A:\n    required: [local]\n  B:\n    required: [local]\n    depends_on: [A]\n  C:\n    required: [local]\n    depends_on: [B]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let order = g.topological_sort();
        assert!(order.iter().position(|x| x == "A").unwrap() < order.iter().position(|x| x == "B").unwrap());
        assert!(order.iter().position(|x| x == "B").unwrap() < order.iter().position(|x| x == "C").unwrap());
    }

    #[test]
    fn detect_cycle() {
        let schema = make_schema(
            "  A:\n    required: [local]\n    depends_on: [B]\n  B:\n    required: [local]\n    depends_on: [A]\n",
        );
        assert!(DependencyGraph::build(&schema).is_err());
    }

    #[test]
    fn detect_unknown_dep() {
        let schema = make_schema("  A:\n    required: [local]\n    depends_on: [GHOST]\n");
        let err = DependencyGraph::build(&schema).unwrap_err();
        assert!(matches!(err, DependencyError::UnknownDependency { .. }));
    }

    #[test]
    fn missing_required_reported() {
        let schema = make_schema("  A:\n    required: [local]\n  B:\n    required: [local]\n");
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::from([("A".into(), "v".into())]);
        let issues = g.evaluate_requirements(&present, &schema, "local");
        assert!(issues.iter().any(|i| matches!(i, ValidationIssue::Missing { secret, .. } if secret == "B")));
    }

    #[test]
    fn skipped_when_dep_missing() {
        let schema = make_schema(
            "  P:\n    required: [local]\n  C:\n    required: [local]\n    depends_on: [P]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::new();
        let issues = g.evaluate_requirements(&present, &schema, "local");
        assert!(issues.iter().any(|i| matches!(i, ValidationIssue::Missing { secret, .. } if secret == "P")));
        assert!(issues.iter().any(|i| matches!(i, ValidationIssue::SkippedDueToDependency { secret, .. } if secret == "C")));
    }

    #[test]
    fn condition_evaluation() {
        let secrets = HashMap::from([("FLAG".into(), "true".into())]);
        assert!(evaluate_condition("FLAG == true", &secrets));
        assert!(!evaluate_condition("FLAG == false", &secrets));
        assert!(evaluate_condition("FLAG != false", &secrets));
        assert!(evaluate_condition("FLAG exists", &secrets));
        assert!(evaluate_condition("OTHER not_exists", &secrets));
    }
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/providers/mod.rs
# ─────────────────────────────────────────────────────────────
cat > src/providers/mod.rs << 'EOF'
pub mod traits;
pub mod env_file;
pub mod conformance;

use crate::schema::types::ProviderConfig;
use self::traits::{ProviderError, SecretProvider};

pub fn create_provider(config: &ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile { path, create_if_missing } => {
            Ok(Box::new(env_file::EnvFileProvider::new(path.clone(), *create_if_missing)))
        }
        other => Err(ProviderError::Unsupported(format!(
            "Provider '{}' is not available in MVP. Coming in Phase 2.",
            other.type_name()
        ))),
    }
}
EOF

# ─────────────────────────────────────────────────────────────
# src/providers/traits.rs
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
pub enum WriteResult {
    Created,
    Updated,
    Unchanged,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DeleteResult {
    Deleted,
    NotFound,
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
            let r = self.set(k, v).await?;
            results.push((k.to_string(), r));
        }
        Ok(results)
    }
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/providers/env_file.rs
# ─────────────────────────────────────────────────────────────
cat > src/providers/env_file.rs << 'RUSTEOF'
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::PathBuf;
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

    async fn read_entries(&self) -> Result<Vec<(String, String)>, ProviderError> {
        if !self.path.exists() {
            if self.create_if_missing {
                return Ok(Vec::new());
            }
            return Err(ProviderError::NotFound(format!(
                "File not found: {}",
                self.path.display()
            )));
        }

        let content = fs::read_to_string(&self.path).await?;
        let mut entries = Vec::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(eq) = trimmed.find('=') {
                let key = trimmed[..eq].trim().to_string();
                let raw_val = trimmed[eq + 1..].trim();
                let value = raw_val
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .or_else(|| raw_val.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                    .unwrap_or(raw_val)
                    .to_string();
                entries.push((key, value));
            }
        }
        Ok(entries)
    }

    async fn write_entries(&self, entries: &[(String, String)]) -> Result<(), ProviderError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).await?;
            }
        }

        let mut content = String::from("# Managed by SecretWeaver\n\n");
        for (k, v) in entries {
            if v.contains(' ') || v.contains('#') || v.contains('=') || v.is_empty() {
                content.push_str(&format!("{}=\"{}\"\n", k, v));
            } else {
                content.push_str(&format!("{}={}\n", k, v));
            }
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
            Err(ProviderError::NotFound(format!(
                "{}",
                self.path.display()
            )))
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.into_iter().find(|(k, _)| k == key).map(|(k, v)| SecretValue {
            key: k,
            value: v,
            metadata: HashMap::new(),
        }))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let entries = self.read_entries().await?;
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
        let mut entries = self.read_entries().await?;
        let mut found = false;
        for entry in &mut entries {
            if entry.0 == key {
                entry.1 = value.to_string();
                found = true;
                break;
            }
        }
        if !found {
            entries.push((key.to_string(), value.to_string()));
        }
        self.write_entries(&entries).await?;
        Ok(if found {
            WriteResult::Updated
        } else {
            WriteResult::Created
        })
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let mut entries = self.read_entries().await?;
        let before = entries.len();
        entries.retain(|(k, _)| k != key);
        if entries.len() < before {
            self.write_entries(&entries).await?;
            Ok(DeleteResult::Deleted)
        } else {
            Ok(DeleteResult::NotFound)
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.iter().any(|(k, _)| k == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.into_iter().map(|(k, _)| k).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup(content: &str) -> (TempDir, EnvFileProvider) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.test");
        std::fs::write(&path, content).unwrap();
        (
            dir,
            EnvFileProvider::new(path.to_str().unwrap().to_string(), false),
        )
    }

    #[tokio::test]
    async fn read_simple() {
        let (_d, p) = setup("KEY=value\n");
        let v = p.get("KEY").await.unwrap().unwrap();
        assert_eq!(v.value, "value");
    }

    #[tokio::test]
    async fn read_quoted() {
        let (_d, p) = setup("A=\"hello world\"\nB='single'\nC=plain\n");
        assert_eq!(p.get("A").await.unwrap().unwrap().value, "hello world");
        assert_eq!(p.get("B").await.unwrap().unwrap().value, "single");
        assert_eq!(p.get("C").await.unwrap().unwrap().value, "plain");
    }

    #[tokio::test]
    async fn skip_comments_and_blanks() {
        let (_d, p) = setup("# comment\n\nKEY=val\n# another\n");
        assert_eq!(p.list_keys().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn set_new_and_update() {
        let (_d, p) = setup("A=1\n");
        assert_eq!(p.set("B", "2").await.unwrap(), WriteResult::Created);
        assert_eq!(p.set("A", "9").await.unwrap(), WriteResult::Updated);
        assert_eq!(p.get("A").await.unwrap().unwrap().value, "9");
        assert_eq!(p.get("B").await.unwrap().unwrap().value, "2");
    }

    #[tokio::test]
    async fn delete_key() {
        let (_d, p) = setup("A=1\nB=2\n");
        assert_eq!(p.delete("A").await.unwrap(), DeleteResult::Deleted);
        assert_eq!(p.delete("Z").await.unwrap(), DeleteResult::NotFound);
        assert_eq!(p.list_keys().await.unwrap(), vec!["B"]);
    }

    #[tokio::test]
    async fn exists_check() {
        let (_d, p) = setup("X=yes\n");
        assert!(p.exists("X").await.unwrap());
        assert!(!p.exists("Y").await.unwrap());
    }

    #[tokio::test]
    async fn empty_values() {
        let (_d, p) = setup("EMPTY=\nQUOTED=\"\"\n");
        assert_eq!(p.get("EMPTY").await.unwrap().unwrap().value, "");
        assert_eq!(p.get("QUOTED").await.unwrap().unwrap().value, "");
    }

    #[tokio::test]
    async fn value_with_equals() {
        let (_d, p) = setup("URL=\"postgres://u:p@h/d?opt=1\"\n");
        assert_eq!(
            p.get("URL").await.unwrap().unwrap().value,
            "postgres://u:p@h/d?opt=1"
        );
    }

    #[tokio::test]
    async fn create_if_missing() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("new.env");
        let p = EnvFileProvider::new(path.to_str().unwrap().to_string(), true);
        p.set("KEY", "val").await.unwrap();
        assert!(path.exists());
    }

    #[tokio::test]
    async fn conformance() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.conf");
        std::fs::write(&path, "").unwrap();
        let p = EnvFileProvider::new(path.to_str().unwrap().to_string(), true);
        crate::providers::conformance::run_suite(&p).await;
    }
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/providers/conformance.rs
# ─────────────────────────────────────────────────────────────
cat > src/providers/conformance.rs << 'RUSTEOF'
use super::traits::*;

pub async fn run_suite(p: &dyn SecretProvider) {
    p.health_check().await.expect("health_check");

    let k = format!("CONF_{}", uuid::Uuid::new_v4().to_string().replace('-', "_").to_uppercase());

    // set + get
    p.set(&k, "hello").await.expect("set");
    let v = p.get(&k).await.expect("get").expect("should exist");
    assert_eq!(v.value, "hello", "get after set");

    // update
    let r = p.set(&k, "world").await.expect("update");
    assert_eq!(r, WriteResult::Updated);
    let v = p.get(&k).await.unwrap().unwrap();
    assert_eq!(v.value, "world");

    // exists
    assert!(p.exists(&k).await.unwrap());
    assert!(!p.exists("NONEXISTENT_KEY_XYZ").await.unwrap());

    // list
    let keys = p.list_keys().await.unwrap();
    assert!(keys.contains(&k));

    // delete
    assert_eq!(p.delete(&k).await.unwrap(), DeleteResult::Deleted);
    assert!(!p.exists(&k).await.unwrap());
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/engine/mod.rs
# ─────────────────────────────────────────────────────────────
cat > src/engine/mod.rs << 'EOF'
pub mod checker;
EOF

# ─────────────────────────────────────────────────────────────
# src/engine/checker.rs
# ─────────────────────────────────────────────────────────────
cat > src/engine/checker.rs << 'RUSTEOF'
use std::collections::HashMap;

use crate::providers::traits::SecretProvider;
use crate::schema::dependency::{DependencyGraph, ValidationIssue};
use crate::schema::types::*;

#[derive(Debug)]
pub struct ValidationReport {
    pub stage: String,
    pub issues: Vec<ValidationIssue>,
    pub total_secrets: usize,
    pub present_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub passed: bool,
}

pub async fn validate_stage(
    schema: &SecretWeaverSchema,
    stage: &str,
    provider: &dyn SecretProvider,
) -> anyhow::Result<ValidationReport> {
    if !schema.stages.contains_key(stage) {
        anyhow::bail!("Unknown stage '{}'. Available: {}", stage,
            schema.stages.keys().cloned().collect::<Vec<_>>().join(", "));
    }

    let all_secrets = provider.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let present: HashMap<String, String> = all_secrets
        .into_iter()
        .map(|s| (s.key, s.value))
        .collect();

    let dep_graph = DependencyGraph::build(schema)
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    let mut issues = dep_graph.evaluate_requirements(&present, schema, stage);

    // Validate format/pattern/length for present secrets
    for (name, def) in &schema.secrets {
        let value = match present.get(name) {
            Some(v) => v,
            None => continue,
        };

        // Format
        if let Some(issue) = check_format(name, value, &def.format) {
            issues.push(issue);
        }

        // Pattern
        if let Some(pat) = &def.pattern {
            if let Ok(re) = regex::Regex::new(pat) {
                if !re.is_match(value) {
                    issues.push(ValidationIssue::PatternMismatch {
                        secret: name.clone(),
                        pattern: pat.clone(),
                    });
                }
            }
        }

        // Min length
        if let Some(min) = def.min_length {
            if value.len() < min {
                issues.push(ValidationIssue::TooShort {
                    secret: name.clone(),
                    min,
                    actual: value.len(),
                });
            }
        }

        // Max length
        if let Some(max) = def.max_length {
            if value.len() > max {
                issues.push(ValidationIssue::TooLong {
                    secret: name.clone(),
                    max,
                    actual: value.len(),
                });
            }
        }

        // Enum
        if def.format == SecretFormat::Enum && !def.enum_values.is_empty() {
            if !def.enum_values.contains(value) {
                issues.push(ValidationIssue::InvalidEnum {
                    secret: name.clone(),
                    allowed: def.enum_values.clone(),
                    got: value.clone(),
                });
            }
        }
    }

    let error_count = issues.iter().filter(|i| i.is_error()).count();
    let warning_count = issues.iter().filter(|i| !i.is_error()).count();

    Ok(ValidationReport {
        stage: stage.to_string(),
        total_secrets: schema.secrets.len(),
        present_count: present.len(),
        error_count,
        warning_count,
        passed: error_count == 0,
        issues,
    })
}

fn check_format(name: &str, value: &str, format: &SecretFormat) -> Option<ValidationIssue> {
    let bad = |expected: &str| {
        Some(ValidationIssue::InvalidFormat {
            secret: name.to_string(),
            expected: expected.to_string(),
            got: value.to_string(),
        })
    };

    match format {
        SecretFormat::Url => {
            if url::Url::parse(value).is_err() {
                bad("valid URL")
            } else {
                None
            }
        }
        SecretFormat::Boolean => match value.to_lowercase().as_str() {
            "true" | "false" | "1" | "0" | "yes" | "no" => None,
            _ => bad("boolean (true/false/1/0/yes/no)"),
        },
        SecretFormat::Integer => {
            if value.parse::<i64>().is_err() {
                bad("integer")
            } else {
                None
            }
        }
        SecretFormat::Json => {
            if serde_json::from_str::<serde_json::Value>(value).is_err() {
                bad("valid JSON")
            } else {
                None
            }
        }
        SecretFormat::Base64 => {
            use base64::Engine;
            if base64::engine::general_purpose::STANDARD
                .decode(value)
                .is_err()
            {
                bad("valid base64")
            } else {
                None
            }
        }
        SecretFormat::Hex => {
            if !value.chars().all(|c| c.is_ascii_hexdigit()) || value.is_empty() {
                bad("hex string")
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_format() {
        assert!(check_format("X", "https://example.com", &SecretFormat::Url).is_none());
        assert!(check_format("X", "postgresql://u:p@h/d", &SecretFormat::Url).is_none());
        assert!(check_format("X", "not-a-url", &SecretFormat::Url).is_some());
    }

    #[test]
    fn boolean_format() {
        for v in ["true", "false", "1", "0", "yes", "no", "True", "FALSE"] {
            assert!(check_format("X", v, &SecretFormat::Boolean).is_none(), "should accept {}", v);
        }
        for v in ["maybe", "2", "tru", ""] {
            assert!(check_format("X", v, &SecretFormat::Boolean).is_some(), "should reject {}", v);
        }
    }

    #[test]
    fn integer_format() {
        assert!(check_format("X", "42", &SecretFormat::Integer).is_none());
        assert!(check_format("X", "-1", &SecretFormat::Integer).is_none());
        assert!(check_format("X", "3.14", &SecretFormat::Integer).is_some());
    }

    #[test]
    fn json_format() {
        assert!(check_format("X", r#"{"a":1}"#, &SecretFormat::Json).is_none());
        assert!(check_format("X", "[1,2]", &SecretFormat::Json).is_none());
        assert!(check_format("X", "{bad}", &SecretFormat::Json).is_some());
    }

    #[test]
    fn hex_format() {
        assert!(check_format("X", "deadbeef", &SecretFormat::Hex).is_none());
        assert!(check_format("X", "xyz", &SecretFormat::Hex).is_some());
    }

    #[test]
    fn string_accepts_all() {
        for v in ["", "hello", "123!@#"] {
            assert!(check_format("X", v, &SecretFormat::String).is_none());
        }
    }
}
RUSTEOF

# ─────────────────────────────────────────────────────────────
# src/main.rs — CLI with all commands
# ─────────────────────────────────────────────────────────────
cat > src/main.rs << 'RUSTEOF'
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::*;
use std::collections::HashMap;
use std::path::PathBuf;

use secretweaver::engine::checker;
use secretweaver::providers;
use secretweaver::schema::parser;

// ─── CLI Definition ──────────────────────────────────────────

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
enum OutputFormat {
    Human,
    Json,
    GithubActions,
}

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
    /// Push secrets to a stage provider
    Push {
        #[arg(short, long)]
        stage: String,
        #[arg(short = 'f', long)]
        from: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Pull secrets from a stage provider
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
    /// Show diff between schema and provider
    Diff {
        #[arg(short, long)]
        stage: String,
    },
    /// Show schema info
    Info,
}

// ─── Main ────────────────────────────────────────────────────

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
        Commands::Pull { stage, output } => {
            cmd_pull(&cli.config, &stage, output).await
        }
        Commands::List { stage, show_values } => {
            cmd_list(&cli.config, &stage, show_values).await
        }
        Commands::Generate { key, stdout } => {
            cmd_generate(&cli.config, &key, stdout)
        }
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
    }
}

// ─── Helpers ─────────────────────────────────────────────────

fn load_schema(path: &str) -> Result<secretweaver::schema::types::SecretWeaverSchema> {
    parser::load_schema(&PathBuf::from(path))
}

fn get_provider_for_stage(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Box<dyn providers::traits::SecretProvider>> {
    let stage_cfg = schema
        .stages
        .get(stage)
        .ok_or_else(|| anyhow::anyhow!("Unknown stage '{}'", stage))?;
    let provider_cfg = stage_cfg
        .providers
        .first()
        .ok_or_else(|| anyhow::anyhow!("Stage '{}' has no providers", stage))?;
    providers::create_provider(provider_cfg).map_err(|e| anyhow::anyhow!("{}", e))
}

// ─── Commands ────────────────────────────────────────────────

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
    println!();
    println!("Next steps:");
    println!("  1. Edit {} to define your secrets", config_path);
    println!("  2. Run: secretweaver validate --stage local");
    Ok(0)
}

fn cmd_check(config_path: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config_path) {
        Ok(schema) => {
            match format {
                OutputFormat::Json => {
                    let info = serde_json::json!({
                        "valid": true,
                        "project": schema.project.name,
                        "stages": schema.stages.keys().collect::<Vec<_>>(),
                        "secrets_count": schema.secrets.len(),
                        "groups_count": schema.groups.len(),
                    });
                    println!("{}", serde_json::to_string_pretty(&info)?);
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

                    match secretweaver::schema::dependency::DependencyGraph::build(&schema) {
                        Ok(g) => {
                            let order = g.topological_sort();
                            println!("  Deps:     {} edges, no cycles", order.len());
                        }
                        Err(e) => {
                            println!("  Deps:     {} {}", "⚠".yellow(), e);
                        }
                    }
                }
            }
            Ok(0)
        }
        Err(e) => {
            match format {
                OutputFormat::Json => {
                    let info = serde_json::json!({ "valid": false, "error": e.to_string() });
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
                _ => {
                    println!("{} Schema validation failed", "✗".red().bold());
                    println!("  {}", e);
                }
            }
            Ok(1)
        }
    }
}

async fn cmd_validate(
    config_path: &str,
    stage: &str,
    strict: bool,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let report = checker::validate_stage(&schema, stage, provider.as_ref()).await?;

    match format {
        OutputFormat::Json => {
            let issues_json: Vec<serde_json::Value> = report
                .issues
                .iter()
                .map(|i| {
                    serde_json::json!({
                        "type": format!("{:?}", std::mem::discriminant(i)),
                        "secret": i.secret_name(),
                        "is_error": i.is_error(),
                    })
                })
                .collect();
            let out = serde_json::json!({
                "stage": report.stage,
                "passed": report.passed,
                "errors": report.error_count,
                "warnings": report.warning_count,
                "total_secrets": report.total_secrets,
                "present_secrets": report.present_count,
                "issues": issues_json,
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        OutputFormat::GithubActions => {
            for issue in &report.issues {
                if issue.is_error() {
                    println!(
                        "::error title=SecretWeaver::{}: {}",
                        issue.secret_name(),
                        format_issue(issue)
                    );
                } else {
                    println!(
                        "::warning title=SecretWeaver::{}: {}",
                        issue.secret_name(),
                        format_issue(issue)
                    );
                }
            }
        }
        OutputFormat::Human => {
            println!(
                "{}",
                format!("Validation Report: {}", stage).bold().underline()
            );
            println!();

            // Show per-secret status
            for (name, def) in &schema.secrets {
                let is_required = def.required.iter().any(|s| s == stage);
                let is_optional = def.optional.iter().any(|s| s == stage);

                if !is_required && !is_optional {
                    continue;
                }

                let issue = report.issues.iter().find(|i| i.secret_name() == name);
                match issue {
                    Some(i) if i.is_error() => {
                        println!("  {} {:<25} {}", "✗".red(), name, format_issue(i));
                    }
                    Some(i) => {
                        println!("  {} {:<25} {}", "○".yellow(), name, format_issue(i));
                    }
                    None => {
                        let tag = if is_required { "required" } else { "optional" };
                        println!(
                            "  {} {:<25} present ({})",
                            "✓".green(),
                            name,
                            tag
                        );
                    }
                }
            }

            println!();
            let status = if report.passed {
                "PASS".green().bold()
            } else {
                "FAIL".red().bold()
            };
            println!(
                "Result: {}  ({} errors, {} warnings)",
                status, report.error_count, report.warning_count
            );
        }
    }

    let fail = report.error_count > 0 || (strict && report.warning_count > 0);
    Ok(if fail { 1 } else { 0 })
}

fn format_issue(issue: &secretweaver::schema::dependency::ValidationIssue) -> String {
    use secretweaver::schema::dependency::ValidationIssue::*;
    match issue {
        Missing { .. } => "MISSING (required)".to_string(),
        ConditionalMissing { condition, .. } => format!("MISSING (condition: {})", condition),
        SkippedDueToDependency { missing_dep, .. } => {
            format!("skipped ({} not set)", missing_dep)
        }
        InvalidFormat { expected, got, .. } => {
            format!("invalid format: expected {}, got '{}'", expected, got)
        }
        PatternMismatch { pattern, .. } => format!("pattern mismatch: {}", pattern),
        TooShort { min, actual, .. } => format!("too short: {} < {}", actual, min),
        TooLong { max, actual, .. } => format!("too long: {} > {}", actual, max),
        InvalidEnum { allowed, got, .. } => {
            format!("invalid enum: '{}' not in [{}]", got, allowed.join(", "))
        }
    }
}

async fn cmd_push(
    config_path: &str,
    stage: &str,
    from: Option<String>,
    dry_run: bool,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;

    let source_path = from.unwrap_or_else(|| {
        let stage_cfg = &schema.stages[stage];
        match &stage_cfg.providers[0] {
            secretweaver::schema::types::ProviderConfig::EnvFile { path, .. } => path.clone(),
            _ => ".env".to_string(),
        }
    });

    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    if secrets.is_empty() {
        println!("No secrets found in {}", source_path);
        return Ok(0);
    }

    println!(
        "{} {} secrets to {} ({})...",
        if dry_run { "[DRY RUN] Would push" } else { "Pushing" },
        secrets.len(),
        provider.name(),
        stage
    );

    for s in &secrets {
        if dry_run {
            println!("  {} {} [{}]", "→".cyan(), s.key, "dry run".dimmed());
        } else {
            let result = provider
                .set(&s.key, &s.value)
                .await
                .map_err(|e| anyhow::anyhow!("{}", e))?;
            let tag = match result {
                providers::traits::WriteResult::Created => "created".green(),
                providers::traits::WriteResult::Updated => "updated".yellow(),
                providers::traits::WriteResult::Unchanged => "unchanged".dimmed(),
            };
            println!("  {} {} [{}]", "✓".green(), s.key, tag);
        }
    }

    if !dry_run {
        println!("Done! {} secrets pushed.", secrets.len());
    }
    Ok(0)
}

async fn cmd_pull(
    config_path: &str,
    stage: &str,
    output: Option<String>,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let secrets = provider.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    let out_path = output.unwrap_or_else(|| format!(".env.{}", stage));
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);

    for s in &secrets {
        target
            .set(&s.key, &s.value)
            .await
            .map_err(|e| anyhow::anyhow!("{}", e))?;
    }

    println!("{} Pulled {} secrets → {}", "✓".green(), secrets.len(), out_path);
    Ok(0)
}

async fn cmd_list(
    config_path: &str,
    stage: &str,
    show_values: bool,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let secrets = provider.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let secret_map: HashMap<String, String> = secrets
        .into_iter()
        .map(|s| (s.key, s.value))
        .collect();

    if show_values {
        println!(
            "{}",
            "⚠  WARNING: Displaying secret values. Do not share this output."
                .yellow()
                .bold()
        );
    }

    println!("{}", format!("Secrets for stage: {}", stage).bold());
    println!(
        "{:<25} {:<10} {:<12} {}",
        "Key".bold(),
        "Status".bold(),
        "Sensitive".bold(),
        "Value".bold()
    );
    println!("{}", "─".repeat(70));

    for (name, def) in &schema.secrets {
        let is_relevant =
            def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if !is_relevant {
            continue;
        }

        let (status, display_val) = if let Some(val) = secret_map.get(name) {
            let shown = if show_values {
                val.clone()
            } else if def.sensitive {
                "****".to_string()
            } else {
                val.clone()
            };
            ("✓ set".green().to_string(), shown)
        } else if let Some(default) = def.default.get(stage) {
            ("○ default".dimmed().to_string(), format!("({})", default))
        } else {
            ("○ unset".dimmed().to_string(), "—".to_string())
        };

        let sens = if def.sensitive {
            "yes".red().to_string()
        } else {
            "no".to_string()
        };

        println!("{:<25} {:<18} {:<12} {}", name, status, sens, display_val);
    }

    Ok(0)
}

fn cmd_generate(config_path: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let def = schema
        .secrets
        .get(key)
        .ok_or_else(|| anyhow::anyhow!("Secret '{}' not found in schema", key))?;

    let value = if let Some(gen) = &def.generate {
        match gen.gen_type {
            secretweaver::schema::types::GenerateType::Uuid => uuid::Uuid::new_v4().to_string(),
            secretweaver::schema::types::GenerateType::Hex => {
                generate_random(gen.length, "0123456789abcdef")
            }
            secretweaver::schema::types::GenerateType::Random => {
                let charset = gen
                    .charset
                    .as_deref()
                    .unwrap_or("alphanumeric");
                let chars = match charset {
                    "hex" => "0123456789abcdef",
                    "base64" => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/",
                    _ => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
                };
                generate_random(gen.length, chars)
            }
        }
    } else {
        generate_random(32, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
    };

    if stdout {
        print!("{}", value);
    } else {
        println!("{} Generated value for {} ({} chars)", "✓".green(), key, value.len());
        println!("  {}", value);
    }
    Ok(0)
}

fn generate_random(length: usize, charset: &str) -> String {
    use rand::Rng;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    (0..length)
        .map(|_| chars[rng.gen_range(0..chars.len())])
        .collect()
}

async fn cmd_diff(config_path: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let provider = get_provider_for_stage(&schema, stage)?;
    let keys = provider
        .list_keys()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    let mut missing = Vec::new();
    let mut extras = Vec::new();

    for (name, def) in &schema.secrets {
        let relevant =
            def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if relevant && !keys.contains(name) {
            let tag = if def.required.iter().any(|s| s == stage) {
                "required"
            } else {
                "optional"
            };
            missing.push(format!("  + {} [MISSING ({})]", name, tag));
        }
    }

    for key in &keys {
        if !schema.secrets.contains_key(key) {
            extras.push(format!("  - {} [NOT IN SCHEMA]", key));
        }
    }

    println!("{}", format!("Diff for stage '{}'", stage).bold());
    println!();

    if !missing.is_empty() {
        println!("{}", "Missing from provider:".yellow().bold());
        for line in &missing {
            println!("{}", line);
        }
    }

    if !extras.is_empty() {
        println!("{}", "Not in schema:".cyan().bold());
        for line in &extras {
            println!("{}", line);
        }
    }

    if missing.is_empty() && extras.is_empty() {
        println!("{} Everything is in sync!", "✓".green().bold());
    }

    Ok(0)
}

fn cmd_info(config_path: &str
