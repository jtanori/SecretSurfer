//! Resolve a stage's effective requirement set through its inheritance chain.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};

use crate::schema::types::{ProviderConfig, SecretWeaverSchema};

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
/// itself last (FR-SCH-6). Returns an error on unknown stages or inheritance
/// cycles.
///
/// Note: the parser already rejects cyclic inheritance at load time; this
/// re-check keeps the function safe for callers that build schemas by hand.
pub fn inheritance_chain(schema: &SecretWeaverSchema, stage: &str) -> Result<Vec<String>> {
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
    let chain = inheritance_chain(schema, stage)?;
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

/// The effective providers for `stage`: the providers of every stage in its
/// inheritance chain, base first and child last (FR-SCH-7). A stage may omit
/// `providers` when it inherits. An error naming the stage if the whole
/// chain declares none.
pub fn effective_providers(
    schema: &SecretWeaverSchema,
    stage: &str,
) -> Result<Vec<ProviderConfig>> {
    let chain = inheritance_chain(schema, stage)?;
    let mut providers = Vec::new();
    for s in &chain {
        providers.extend(schema.stages[s].providers.iter().cloned());
    }
    if providers.is_empty() {
        bail!("Stage '{}' has no providers (including inherited)", stage);
    }
    Ok(providers)
}

/// Return the explicitly selected provider for a secret/stage, if this secret
/// uses routing. `None` preserves legacy provider behavior. Performs no I/O.
pub fn selected_provider_for_secret(
    schema: &SecretWeaverSchema,
    stage: &str,
    secret: &str,
) -> Result<Option<ProviderConfig>> {
    let Some(definition) = schema.secrets.get(secret) else {
        anyhow::bail!("unknown secret '{}'", secret);
    };
    let Some(destinations) = &definition.destinations else {
        return Ok(None);
    };
    let id = destinations.get(stage).ok_or_else(|| {
        anyhow::anyhow!(
            "no explicit destination for secret '{}' in stage '{}'",
            secret,
            stage
        )
    })?;
    let effective = effective_providers(schema, stage)?;
    let matches: Vec<_> = effective
        .iter()
        .filter(|provider| provider.id() == Some(id.as_str()))
        .collect();
    match matches.as_slice() {
        [provider] => Ok(Some((**provider).clone())),
        [] => anyhow::bail!(
            "provider ID '{}' is not effective for stage '{}'",
            id,
            stage
        ),
        _ => anyhow::bail!("provider ID '{}' is ambiguous for stage '{}'", id, stage),
    }
}

/// The secrets that apply to `stage` through its inheritance chain, in
/// schema declaration order: one `(name, is_required)` pair each, `Required`
/// winning over `Optional` as in [`effective_requirements`] (FR-SCH-6).
pub fn effective_secrets(schema: &SecretWeaverSchema, stage: &str) -> Result<Vec<(String, bool)>> {
    let effective = effective_requirements(schema, stage)?;
    Ok(schema
        .secrets
        .iter()
        .filter_map(|(name, _)| effective.get(name).map(|r| (name.clone(), r.is_required())))
        .collect())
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
    fn legacy_secret_has_no_explicit_destination_and_keeps_fanout_mode() {
        let schema = schema_with_stages(
            "  local:\n    providers:\n      - type: env_file\n        path: .env.local\n      - type: env_file\n        path: .env.backup\n",
            "  TOKEN:\n    required: [local]\n",
        );
        assert!(selected_provider_for_secret(&schema, "local", "TOKEN")
            .unwrap()
            .is_none());
        assert_eq!(effective_providers(&schema, "local").unwrap().len(), 2);
    }

    #[test]
    fn explicit_destination_can_select_an_inherited_provider() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        id: base-file\n        path: .env.base\n  child:\n    inherits_from: base\n    providers:\n      - type: env_file\n        id: child-file\n        path: .env.child\n",
            "  TOKEN:\n    required: [base]\n    destinations:\n      base: base-file\n      child: base-file\n",
        );
        let selected = selected_provider_for_secret(&schema, "child", "TOKEN")
            .unwrap()
            .unwrap();
        assert_eq!(selected.id(), Some("base-file"));
        assert_eq!(selected.type_name(), "env_file");
    }

    #[test]
    fn chain_base_first() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  mid:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.mid\"\n  leaf:\n    inherits_from: mid\n    providers:\n      - type: env_file\n        path: \".env.leaf\"\n",
            "",
        );
        let chain = inheritance_chain(&schema, "leaf").unwrap();
        assert_eq!(chain, vec!["base", "mid", "leaf"]);
    }

    #[test]
    fn unknown_stage_errors() {
        let schema = schema_with_stages(
            "  local:\n    providers:\n      - type: env_file\n        path: \".env\"\n",
            "",
        );
        assert!(inheritance_chain(&schema, "nope").is_err());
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

    fn env_paths(providers: &[ProviderConfig]) -> Vec<&str> {
        providers
            .iter()
            .map(|p| match p {
                ProviderConfig::EnvFile { path, .. } => path.as_str(),
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn effective_providers_base_first_child_last() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  mid:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.mid\"\n  leaf:\n    inherits_from: mid\n    providers:\n      - type: env_file\n        path: \".env.leaf\"\n",
            "",
        );
        let providers = effective_providers(&schema, "leaf").unwrap();
        assert_eq!(
            env_paths(&providers),
            vec![".env.base", ".env.mid", ".env.leaf"]
        );
    }

    #[test]
    fn effective_providers_skip_stages_that_declare_none() {
        // `mid` omits providers (allowed: it inherits); the chain keeps
        // base's and leaf's, in chain order.
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  mid:\n    inherits_from: base\n  leaf:\n    inherits_from: mid\n    providers:\n      - type: env_file\n        path: \".env.leaf\"\n",
            "",
        );
        let providers = effective_providers(&schema, "leaf").unwrap();
        assert_eq!(env_paths(&providers), vec![".env.base", ".env.leaf"]);
    }

    #[test]
    fn effective_providers_empty_chain_errors_naming_stage() {
        // Built by hand: the parser rejects a provider-less chain at load
        // time (FR-SCH-7), so this proves the runtime guard for callers
        // that construct schemas directly.
        let schema = SecretWeaverSchema {
            version: "1".into(),
            project: crate::schema::types::ProjectConfig {
                name: "t".into(),
                description: String::new(),
            },
            stages: indexmap::IndexMap::from([
                (
                    "base".to_string(),
                    crate::schema::types::StageConfig {
                        description: String::new(),
                        providers: vec![],
                        inherits_from: None,
                    },
                ),
                (
                    "child".to_string(),
                    crate::schema::types::StageConfig {
                        description: String::new(),
                        providers: vec![],
                        inherits_from: Some("base".into()),
                    },
                ),
            ]),
            secrets: indexmap::IndexMap::new(),
            groups: indexmap::IndexMap::new(),
        };
        let err = effective_providers(&schema, "child").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("no providers (including inherited)"), "{msg}");
        assert!(msg.contains("'child'"), "{msg}");
    }

    #[test]
    fn effective_secrets_names_and_required_flags() {
        let schema = schema_with_stages(
            "  base:\n    providers:\n      - type: env_file\n        path: \".env.base\"\n  staging:\n    inherits_from: base\n    providers:\n      - type: env_file\n        path: \".env.staging\"\n  prod:\n    providers:\n      - type: env_file\n        path: \".env.prod\"\n",
            "  REQUIRED_IN_BASE:\n    required: [base]\n  REQUIRED_WINS:\n    optional: [base]\n    required: [staging]\n  OPTIONAL_ONLY:\n    optional: [base]\n  IRRELEVANT:\n    required: [prod]\n",
        );
        let secrets = effective_secrets(&schema, "staging").unwrap();
        assert_eq!(
            secrets,
            vec![
                ("REQUIRED_IN_BASE".to_string(), true),
                ("REQUIRED_WINS".to_string(), true),
                ("OPTIONAL_ONLY".to_string(), false),
            ]
        );
    }
}
