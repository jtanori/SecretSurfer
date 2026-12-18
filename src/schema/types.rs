//! Type definitions for `secretweaver.yaml`.
//!
//! The schema is the contract of the whole system: it declares which
//! secrets exist, where they live (per stage provider), and how they
//! relate (dependencies and conditional requirements).

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Root document of a `secretweaver.yaml` file.
#[derive(Debug, Deserialize, Serialize)]
pub struct SecretWeaverSchema {
    pub version: String,
    pub project: ProjectConfig,
    pub stages: IndexMap<String, StageConfig>,
    #[serde(default)]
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
    /// The stage's own providers. May be omitted when the stage inherits
    /// (`inherits_from`): the effective providers are then those of the
    /// whole chain (FR-SCH-7). A chain without any provider is an error
    /// that names the stage — at parse time and at resolution time.
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    /// Optional parent stage whose secrets are inherited (Phase 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherits_from: Option<String>,
}

/// Provider configuration.
///
/// Only `env_file` is wired up in MVP; the other variants parse so that
/// forward-compatible schema files can be validated by `secretweaver check`,
/// but the provider factory refuses to construct them until Phase 2.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ProviderConfig {
    #[serde(rename = "env_file")]
    EnvFile {
        /// Stable provider-instance identity, required when routing is enabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        path: String,
        #[serde(default = "default_true")]
        create_if_missing: bool,
    },
    #[serde(rename = "github_actions")]
    GitHubActions {
        /// Stable provider-instance identity, required when routing is enabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        repository: String,
        #[serde(default)]
        environment: Option<String>,
        #[serde(default)]
        token_env_var: Option<String>,
    },
    #[serde(rename = "aws_secrets_manager")]
    AwsSecretsManager {
        /// Stable provider-instance identity, required when routing is enabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        region: String,
        prefix: String,
        #[serde(default)]
        profile: Option<String>,
    },
    #[serde(rename = "hashicorp_vault")]
    HashiCorpVault {
        /// Stable provider-instance identity, required when routing is enabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        address: String,
        path: String,
        #[serde(default)]
        auth_method: VaultAuthMethod,
    },
    #[serde(rename = "vercel")]
    Vercel {
        /// Stable provider-instance identity, required when routing is enabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        project_id: String,
        #[serde(default)]
        team_id: Option<String>,
        /// Deployment targets: "production", "preview", "development".
        #[serde(default)]
        target: Vec<String>,
        /// Environment variable that holds the Vercel token (never the
        /// token itself — ADR-0012).
        #[serde(default = "default_vercel_token_env_var")]
        token_env_var: String,
    },
    #[serde(rename = "shell")]
    Shell {
        /// Stable provider-instance identity, required when routing is enabled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default = "default_shell_name")]
        name: String,
        push_command: String,
        pull_command: String,
        #[serde(default)]
        check_command: Option<String>,
        /// Required: every read command lists keys before reading values.
        list_command: String,
        #[serde(default)]
        exists_command: Option<String>,
    },
}

impl ProviderConfig {
    /// Stable instance identity, present only for schemas using explicit routing.
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::EnvFile { id, .. }
            | Self::GitHubActions { id, .. }
            | Self::AwsSecretsManager { id, .. }
            | Self::HashiCorpVault { id, .. }
            | Self::Vercel { id, .. }
            | Self::Shell { id, .. } => id.as_deref(),
        }
    }

    pub fn type_name(&self) -> &str {
        match self {
            Self::EnvFile { .. } => "env_file",
            Self::GitHubActions { .. } => "github_actions",
            Self::AwsSecretsManager { .. } => "aws_secrets_manager",
            Self::HashiCorpVault { .. } => "hashicorp_vault",
            Self::Vercel { .. } => "vercel",
            Self::Shell { .. } => "shell",
        }
    }

    /// Human-readable name for display (`info`): the provider type plus the
    /// configuration that distinguishes this instance (FR-SCH-7). The YAML
    /// `type` tag itself is unchanged (ADR-0003).
    pub fn display_name(&self) -> String {
        match self {
            Self::EnvFile { path, .. } => format!("env_file ({path})"),
            Self::GitHubActions {
                repository,
                environment,
                ..
            } => {
                let scope = environment.as_deref().unwrap_or("repository");
                format!("github_actions ({repository}/{scope})")
            }
            Self::Vercel { project_id, .. } => format!("vercel ({project_id})"),
            Self::Shell { name, .. } => format!("shell ({name})"),
            _ => self.type_name().to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultAuthMethod {
    #[default]
    Token,
    AppRole,
    Kubernetes,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SecretDefinition {
    #[serde(default)]
    pub description: String,

    /// Stages where this secret must be present.
    #[serde(default)]
    pub required: Vec<String>,

    /// Stages where this secret may be present.
    #[serde(default)]
    pub optional: Vec<String>,

    /// Requirements that only apply when a condition holds.
    #[serde(default)]
    pub required_when: Vec<ConditionalRequirement>,

    #[serde(default)]
    pub format: SecretFormat,

    /// Regex pattern the value must match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,

    /// Per-stage default values.
    #[serde(default)]
    pub default: HashMap<String, String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<usize>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,

    #[serde(default)]
    pub enum_values: Vec<String>,

    /// Marks the secret as sensitive. Sensitive values are masked in
    /// `list` output and scanned harder by the security engine.
    #[serde(default = "default_true")]
    pub sensitive: bool,

    /// Other secrets that must be present first.
    #[serde(default)]
    pub depends_on: Vec<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate: Option<GenerateConfig>,

    #[serde(default)]
    pub tags: Vec<String>,

    #[serde(default)]
    pub provider_options: HashMap<String, ProviderSecretOptions>,

    /// Explicit single provider instance for each stage where this secret applies.
    /// `None` preserves legacy fan-out; `Some` opts this secret into routing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destinations: Option<IndexMap<String, String>>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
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
    /// Supported forms: `NAME == value`, `NAME != value`, `NAME exists`, `NAME not_exists`.
    pub condition: String,
    pub stages: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GenerateConfig {
    #[serde(rename = "type")]
    pub gen_type: GenerateType,
    #[serde(default = "default_length")]
    pub length: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ProviderSecretOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_name: Option<String>,
}

impl SecretDefinition {
    /// Effective provider options for `provider` (the provider type name,
    /// e.g. `github_actions`), if configured on this secret.
    pub fn options_for(&self, provider: &str) -> Option<&ProviderSecretOptions> {
        self.provider_options.get(provider)
    }

    /// The key name the provider should use for this secret: the configured
    /// `key_name` override, or the schema key unchanged.
    pub fn provider_key_name(&self, provider: &str, schema_key: &str) -> String {
        self.provider_options
            .get(provider)
            .and_then(|o| o.key_name.as_deref())
            .unwrap_or(schema_key)
            .to_string()
    }
}

fn default_true() -> bool {
    true
}

fn default_shell_name() -> String {
    "shell".to_string()
}

fn default_vercel_token_env_var() -> String {
    "VERCEL_TOKEN".to_string()
}

#[cfg(test)]
mod tests {
    use super::ProviderConfig;

    #[test]
    fn display_name_distinguishes_instances() {
        let env = ProviderConfig::EnvFile {
            id: None,
            path: ".env.local".into(),
            create_if_missing: true,
        };
        assert_eq!(env.display_name(), "env_file (.env.local)");

        let gha_env = ProviderConfig::GitHubActions {
            id: None,
            repository: "org/repo".into(),
            environment: Some("prod".into()),
            token_env_var: None,
        };
        assert_eq!(gha_env.display_name(), "github_actions (org/repo/prod)");

        let gha_repo = ProviderConfig::GitHubActions {
            id: None,
            repository: "org/repo".into(),
            environment: None,
            token_env_var: None,
        };
        assert_eq!(
            gha_repo.display_name(),
            "github_actions (org/repo/repository)"
        );

        let vercel = ProviderConfig::Vercel {
            id: None,
            project_id: "prj_x".into(),
            team_id: None,
            target: vec![],
            token_env_var: "VERCEL_TOKEN".into(),
        };
        assert_eq!(vercel.display_name(), "vercel (prj_x)");

        let shell = ProviderConfig::Shell {
            id: None,
            name: "file-store".into(),
            push_command: "true".into(),
            pull_command: "echo".into(),
            check_command: None,
            list_command: "true".into(),
            exists_command: None,
        };
        assert_eq!(shell.display_name(), "shell (file-store)");
    }

    #[test]
    fn display_name_falls_back_to_type_name() {
        // AWS and Vault are Phase 2.1.
        let aws = ProviderConfig::AwsSecretsManager {
            id: None,
            region: "eu-west-1".into(),
            prefix: "sw".into(),
            profile: None,
        };
        assert_eq!(aws.display_name(), "aws_secrets_manager");

        let vault = ProviderConfig::HashiCorpVault {
            id: None,
            address: "https://vault".into(),
            path: "kv".into(),
            auth_method: Default::default(),
        };
        assert_eq!(vault.display_name(), "hashicorp_vault");
    }
}
