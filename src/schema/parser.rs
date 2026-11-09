//! Parsing and self-validation of `secretweaver.yaml`.
//!
//! [`parse_schema`] deserializes the YAML document and then enforces the
//! invariants that serde cannot express by itself:
//!
//! - `version` must be supported (`"1"`),
//! - at least one stage must be defined,
//! - all stage references (`required`, `optional`, `required_when` stages,
//!   per-stage `default` keys, stage inheritance) must exist,
//! - enum secrets must declare `enum_values`,
//! - `pattern` regexes must compile,
//! - group members must reference defined secrets,
//! - stage inheritance must not contain cycles.

use anyhow::{Context, Result};
use std::path::Path;

use super::types::{SecretFormat, SecretWeaverSchema};

pub fn parse_schema(yaml_str: &str) -> Result<SecretWeaverSchema> {
    let schema: SecretWeaverSchema =
        serde_yaml::from_str(yaml_str).context("Failed to parse YAML schema")?;

    validate_schema(&schema)?;
    Ok(schema)
}

pub fn load_schema(path: &Path) -> Result<SecretWeaverSchema> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Cannot read schema file: {}", path.display()))?;
    parse_schema(&content)
}

fn validate_schema(schema: &SecretWeaverSchema) -> Result<()> {
    if schema.version != "1" {
        anyhow::bail!(
            "Unsupported schema version '{}'. Supported: \"1\"",
            schema.version
        );
    }

    if schema.stages.is_empty() {
        anyhow::bail!("Schema must define at least one stage");
    }

    let known_stages =
        || -> String { schema.stages.keys().cloned().collect::<Vec<_>>().join(", ") };

    // Validate stage references on secret definitions.
    for (secret_name, def) in &schema.secrets {
        for stage in def.required.iter().chain(def.optional.iter()) {
            if !schema.stages.contains_key(stage) {
                anyhow::bail!(
                    "Secret '{}' references unknown stage '{}'. Available stages: {}",
                    secret_name,
                    stage,
                    known_stages()
                );
            }
        }

        for cond in &def.required_when {
            for stage in &cond.stages {
                if !schema.stages.contains_key(stage) {
                    anyhow::bail!(
                        "Secret '{}' has required_when condition referencing unknown stage '{}'. Available stages: {}",
                        secret_name,
                        stage,
                        known_stages()
                    );
                }
            }
        }

        for stage in def.default.keys() {
            if !schema.stages.contains_key(stage) {
                anyhow::bail!(
                    "Secret '{}' has a default for unknown stage '{}'. Available stages: {}",
                    secret_name,
                    stage,
                    known_stages()
                );
            }
        }
    }

    // Validate stage inheritance targets exist and contain no cycles.
    for stage_name in schema.stages.keys() {
        let mut chain: Vec<&str> = Vec::new();
        let mut current = stage_name.as_str();
        loop {
            if let Some(pos) = chain.iter().position(|s| *s == current) {
                let cycle = chain[pos..].join(" -> ");
                anyhow::bail!(
                    "Circular stage inheritance detected: {} -> {}",
                    cycle,
                    current
                );
            }
            chain.push(current);
            let cfg = match schema.stages.get(current) {
                Some(cfg) => cfg,
                None => anyhow::bail!(
                    "Stage inheritance chain of '{}' references unknown stage '{}'. Available stages: {}",
                    stage_name,
                    current,
                    known_stages()
                ),
            };
            match &cfg.inherits_from {
                Some(parent) => current = parent.as_str(),
                None => break,
            }
        }
    }

    // Validate enum secrets have enum_values.
    for (name, def) in &schema.secrets {
        if def.format == SecretFormat::Enum && def.enum_values.is_empty() {
            anyhow::bail!(
                "Secret '{}' has format 'enum' but no enum_values defined",
                name
            );
        }
    }

    // Validate regex patterns compile.
    for (name, def) in &schema.secrets {
        if let Some(pattern) = &def.pattern {
            regex::Regex::new(pattern).with_context(|| {
                format!("Secret '{}' has invalid regex pattern: {}", name, pattern)
            })?;
        }
    }

    // Validate min_length <= max_length when both are set.
    for (name, def) in &schema.secrets {
        if let (Some(min), Some(max)) = (def.min_length, def.max_length) {
            if min > max {
                anyhow::bail!(
                    "Secret '{}' has min_length ({}) greater than max_length ({})",
                    name,
                    min,
                    max
                );
            }
        }
    }

    // Validate group members reference defined secrets.
    for (group_name, group) in &schema.groups {
        for member in &group.secrets {
            if !schema.secrets.contains_key(member) {
                anyhow::bail!(
                    "Group '{}' references unknown secret '{}'",
                    group_name,
                    member
                );
            }
        }
    }

    Ok(())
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
    fn reject_missing_project() {
        let yaml = r#"
version: "1"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#;
        assert!(parse_schema(yaml).is_err());
    }

    #[test]
    fn reject_no_stages() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages: {}
secrets: {}
"#;
        assert!(parse_schema(yaml).is_err());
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
    fn reject_unknown_required_when_stage() {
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
        stages: [nowhere]
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("nowhere"));
    }

    #[test]
    fn reject_circular_stage_inheritance() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  a:
    inherits_from: b
    providers:
      - type: env_file
        path: ".env.a"
  b:
    inherits_from: a
    providers:
      - type: env_file
        path: ".env.b"
secrets: {}
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.to_lowercase().contains("circular"));
    }

    #[test]
    fn reject_group_with_unknown_member() {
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
groups:
  broken:
    secrets: [KEY, GHOST]
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("GHOST"));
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

    #[test]
    fn reject_min_greater_than_max() {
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
    min_length: 64
    max_length: 16
"#;
        assert!(parse_schema(yaml).is_err());
    }

    #[test]
    fn parse_phase2_providers() {
        // Non-env providers must at least parse; the provider factory
        // is responsible for rejecting them at runtime.
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
        environment: "staging"
secrets:
  KEY:
    required: [local]
"#;
        let schema = parse_schema(yaml).unwrap();
        assert_eq!(
            schema.stages["local"].providers[0].type_name(),
            "github_actions"
        );
    }
}
