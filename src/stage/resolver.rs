//! Resolve a stage's effective requirement set through its inheritance chain.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};

use crate::schema::types::SecretWeaverSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretRequirement {
    Required,
    Optional,
}

impl SecretRequirement {
    pub fn is_required(self) -> bool {
        matches!(self, Self::Required)
    }
}

/// Return the inheritance chain for `stage`, base stage first and the stage
/// itself last. Returns an error on unknown stages or inheritance cycles.
///
/// Note: the parser already rejects cyclic inheritance at load time; this
/// re-check keeps the function safe for callers that build schemas by hand.
pub fn resolve_inheritance(schema: &SecretWeaverSchema, stage: &str) -> Result<Vec<String>> {
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut current = stage.to_string();

    loop {
        if !visited.insert(current.clone()) {
            bail!("Circular stage inheritance detected at '{}'", current);
        }
        chain.push(current.clone());

        let config = schema
            .stages
            .get(&current)
            .ok_or_else(|| anyhow::anyhow!("Unknown stage '{}'", current))?;

        match &config.inherits_from {
            Some(parent) => current = parent.clone(),
            None => break,
        }
    }

    chain.reverse();
    Ok(chain)
}

/// Effective requirement for every secret that applies to `stage`,
/// including inherited requirements. `Required` always wins over `Optional`.
pub fn effective_requirements(
    schema: &SecretWeaverSchema,
    stage: &str,
) -> Result<HashMap<String, SecretRequirement>> {
    let chain = resolve_inheritance(schema, stage)?;
    let mut result: HashMap<String, SecretRequirement> = HashMap::new();

    for (name, def) in &schema.secrets {
        for chain_stage in &chain {
            if def.required.iter().any(|s| s == chain_stage) {
                result.insert(name.clone(), SecretRequirement::Required);
            } else if def.optional.iter().any(|s| s == chain_stage) {
                result
                    .entry(name.clone())
                    .or_insert(SecretRequirement::Optional);
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn schema_with_stages(stages_yaml: &str, secrets_yaml: &str) -> SecretWeaverSchema {
        let secrets = if secrets_yaml.is_empty() {
            " {}".to_string() // YAML requires a space after ':'
        } else {
            format!("\n{}", secrets_yaml)
        };
        let full = format!(
            "version: \"1\"\nproject:\n  name: \"test\"\nstages:\n{}secrets:{}",
            stages_yaml, secrets
        );
        parse_schema(&full).unwrap()
    }

    #[test]
    fn chain_base_first() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  mid:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.mid\"\n  leaf:\n    inherits_from: mid\n    providers:\n      - type: env_file\n        path: \".env.leaf\"\n",
            "",
        );
        let chain = resolve_inheritance(&schema, "leaf").unwrap();
        assert_eq!(chain, vec!["base", "mid", "leaf"]);
    }

    #[test]
    fn unknown_stage_errors() {
        let schema = schema_with_stages(
            "  local:\n    providers:\n      - type: env_file\n        path: \".env\"\n",
            "",
        );
        assert!(resolve_inheritance(&schema, "nope").is_err());
    }

    #[test]
    fn effective_requirements_merge_inherited() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  staging:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.staging\"\n",
            "  BASE_ONLY:\n    required: [base]\n  SHARED:\n    required: [staging]\n  STAGE_ONLY:\n    required: [staging]\n",
        );
        let eff = effective_requirements(&schema, "staging").unwrap();
        assert_eq!(eff.get("BASE_ONLY"), Some(&SecretRequirement::Required));
        assert_eq!(eff.get("SHARED"), Some(&SecretRequirement::Required));
        assert_eq!(eff.get("STAGE_ONLY"), Some(&SecretRequirement::Required));
    }

    #[test]
    fn required_beats_optional() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  staging:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.staging\"\n",
            "  KEY:\n    optional: [base]\n    required: [staging]\n",
        );
        let eff = effective_requirements(&schema, "staging").unwrap();
        assert_eq!(eff.get("KEY"), Some(&SecretRequirement::Required));
    }

    #[test]
    fn optional_only_in_parent_stays_optional() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  staging:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.staging\"\n",
            "  KEY:\n    optional: [base]\n",
        );
        let eff = effective_requirements(&schema, "staging").unwrap();
        assert_eq!(eff.get("KEY"), Some(&SecretRequirement::Optional));
    }
}
