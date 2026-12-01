//! Offline, names-only planning for an explicit legacy-to-routing migration.
//!
//! This module never modifies the user's YAML, contacts a provider, or turns
//! a draft into an executable routed schema. IDs are proposed labels and must
//! be persisted with the complete reviewed migration before they are durable.

use anyhow::{bail, Context, Result};
use indexmap::IndexMap;
use std::collections::HashSet;

use super::{parser, types::ProviderConfig};
use crate::stage::resolver;

/// An offline migration proposal, including every effective inherited provider
/// and every declared key. The initial proposal preserves legacy fan-out for
/// declared keys, even when a key has no requirement for the selected stage.
/// Legacy `--allow-undeclared` cannot be retained in routed mode.
pub struct MigrationPlan {
    providers: IndexMap<String, MigrationProvider>,
    stages: IndexMap<String, MigrationStage>,
}

impl std::fmt::Debug for MigrationPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MigrationPlan { [redacted] }")
    }
}

/// One proposed provider identity and its unchanged legacy configuration.
pub struct MigrationProvider {
    owner_stage: String,
    config: ProviderConfig,
}

impl MigrationProvider {
    pub fn owner_stage(&self) -> &str {
        &self.owner_stage
    }
    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }
}

/// Effective provider IDs and explicitly proposed routes for a stage.
pub struct MigrationStage {
    provider_ids: Vec<String>,
    routes: IndexMap<String, Vec<String>>,
}

impl MigrationStage {
    pub fn provider_ids(&self) -> &[String] {
        &self.provider_ids
    }
    pub fn routes(&self) -> &IndexMap<String, Vec<String>> {
        &self.routes
    }
}

impl MigrationPlan {
    pub fn providers(&self) -> &IndexMap<String, MigrationProvider> {
        &self.providers
    }
    pub fn stages(&self) -> &IndexMap<String, MigrationStage> {
        &self.stages
    }

    /// Explicitly narrow a proposed route, including to an empty list.
    /// Unknown stages, keys, duplicate IDs and non-effective IDs fail without
    /// changing the proposal. Destination order follows the effective chain.
    pub fn select_destinations(&mut self, stage: &str, key: &str, chosen: &[String]) -> Result<()> {
        let stage = self
            .stages
            .get_mut(stage)
            .context("Unknown migration stage")?;
        if !stage.routes.contains_key(key) {
            bail!("Unknown migration secret");
        }
        let mut seen = HashSet::new();
        for id in chosen {
            if !seen.insert(id) || !stage.provider_ids.contains(id) {
                bail!("Duplicate or ineffective migration destination");
            }
        }
        let selected = stage
            .provider_ids
            .iter()
            .filter(|id| seen.contains(id))
            .cloned()
            .collect();
        stage.routes.insert(key.to_string(), selected);
        Ok(())
    }
}

/// Build a migration proposal from a legacy schema string. Errors are static
/// because legacy schema fields may contain values, commands or credentials.
/// This function performs no filesystem or network I/O.
pub fn propose(yaml: &str) -> Result<MigrationPlan> {
    const MAX_SCHEMA_BYTES: usize = 1_048_576;
    const MAX_ROUTES: usize = 25_000;
    const MAX_DESTINATIONS: usize = 100_000;
    if yaml.len() > MAX_SCHEMA_BYTES {
        bail!("Schema is too large for migration planning");
    }
    let schema = parser::parse_schema(yaml)
        .map_err(|_| anyhow::anyhow!("The legacy schema cannot be safely planned"))?;
    if schema
        .stages
        .len()
        .checked_mul(schema.secrets.len())
        .is_none_or(|n| n > MAX_ROUTES)
    {
        bail!("Too many routes for migration planning");
    }
    let mut total_destinations = 0usize;
    let mut providers = IndexMap::new();
    let mut stage_owners: IndexMap<String, Vec<String>> = IndexMap::new();
    for (owner, stage) in &schema.stages {
        let mut ids = Vec::new();
        for config in &stage.providers {
            let id = format!("provider-{}", providers.len() + 1);
            ids.push(id.clone());
            providers.insert(
                id,
                MigrationProvider {
                    owner_stage: owner.clone(),
                    config: config.clone(),
                },
            );
        }
        stage_owners.insert(owner.clone(), ids);
    }
    let mut stages = IndexMap::new();
    for stage in schema.stages.keys() {
        let chain = resolver::inheritance_chain(&schema, stage)
            .map_err(|_| anyhow::anyhow!("The legacy stage chain cannot be safely planned"))?;
        let ids: Vec<String> = chain
            .iter()
            .flat_map(|owner| stage_owners[owner].iter().cloned())
            .collect();
        let additional = ids
            .len()
            .checked_mul(schema.secrets.len())
            .context("Too many destinations for migration planning")?;
        total_destinations = total_destinations
            .checked_add(additional)
            .context("Too many destinations for migration planning")?;
        if total_destinations > MAX_DESTINATIONS {
            bail!("Too many destinations for migration planning");
        }
        let routes = schema
            .secrets
            .keys()
            .map(|key| (key.clone(), ids.clone()))
            .collect();
        stages.insert(
            stage.clone(),
            MigrationStage {
                provider_ids: ids,
                routes,
            },
        );
    }
    Ok(MigrationPlan { providers, stages })
}
