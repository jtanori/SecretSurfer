//! Offline, names-only planning for an explicit legacy-to-routing migration.
//!
//! This module never modifies the user's YAML, contacts a provider, or turns
//! a draft into an executable routed schema. IDs are proposed labels and must
//! be persisted with the complete reviewed migration before they are durable.

use anyhow::{bail, Context, Result};
use indexmap::IndexMap;
use std::collections::HashSet;

use super::{parser, routing, types::ProviderConfig};
use crate::stage::resolver;
use serde_yaml::{Mapping, Value};

/// An offline migration proposal, including every effective inherited provider
/// and every declared key. The initial proposal preserves legacy fan-out for
/// declared keys, even when a key has no requirement for the selected stage.
/// Legacy `--allow-undeclared` cannot be retained in routed mode.
pub struct MigrationPlan {
    // Keep the exact source snapshot in memory to bind verification to what was
    // planned. It may contain sensitive metadata; never format or persist it.
    source: String,
    providers: IndexMap<String, MigrationProvider>,
    stages: IndexMap<String, MigrationStage>,
}

impl std::fmt::Debug for MigrationPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MigrationPlan { [redacted] }")
    }
}

/// A proposed insertion into the exact original in-memory source. Offsets are
/// UTF-8 byte offsets in that original source, not in intermediate edits.
/// Inserted text can contain sensitive schema metadata and is never formatted.
pub struct MigrationInsertion<'a> {
    offset: usize,
    text: &'a str,
}

impl<'a> MigrationInsertion<'a> {
    pub fn new(offset: usize, text: &'a str) -> Self {
        Self { offset, text }
    }
}

impl std::fmt::Debug for MigrationInsertion<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MigrationInsertion { [redacted] }")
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

    /// Check that the caller still has exactly the source bytes used to build
    /// this proposal. This is not a filesystem identity or atomicity check;
    /// a future writer must also guard concurrent changes through commit.
    pub fn source_matches(&self, source: &str) -> bool {
        self.source == source
    }

    /// Check a candidate's parsed semantics against this exact source snapshot
    /// and the current selected routes, without returning YAML or diagnostics
    /// derived from it. This is a *necessary*, not sufficient, migration
    /// check: it does not establish byte/comment/ordering/quoting preservation,
    /// detect every unsupported YAML construct, authorize a write, or check
    /// whether the source file has changed. A future editor must separately
    /// enforce those properties and refuse unsafe inputs before writing.
    pub fn verify_candidate_semantics(&self, candidate: &str) -> Result<()> {
        const MAX_CANDIDATE_BYTES: usize = 8 * 1_048_576;
        if candidate.len() > MAX_CANDIDATE_BYTES {
            bail!("Migration candidate is too large to verify");
        }
        let invalid =
            || anyhow::anyhow!("Migration candidate does not match the reviewed proposal");
        let mut expected: Value = serde_yaml::from_str(&self.source).map_err(|_| invalid())?;
        let root = expected.as_mapping_mut().ok_or_else(invalid)?;
        let stages = root
            .get_mut(Value::String("stages".into()))
            .and_then(Value::as_mapping_mut)
            .ok_or_else(invalid)?;
        let mut owners: IndexMap<&str, Vec<&str>> = IndexMap::new();
        for (id, provider) in &self.providers {
            owners.entry(&provider.owner_stage).or_default().push(id);
        }
        for (owner, ids) in owners {
            let stage = stages
                .get_mut(Value::String(owner.to_owned()))
                .and_then(Value::as_mapping_mut)
                .ok_or_else(invalid)?;
            let providers = stage
                .get_mut(Value::String("providers".into()))
                .and_then(Value::as_sequence_mut)
                .ok_or_else(invalid)?;
            if providers.len() != ids.len() {
                return Err(invalid());
            }
            for (provider, id) in providers.iter_mut().zip(ids) {
                let provider = provider.as_mapping_mut().ok_or_else(invalid)?;
                if provider
                    .insert(Value::String("id".into()), Value::String(id.to_owned()))
                    .is_some()
                {
                    return Err(invalid());
                }
            }
        }
        let mut stages = Mapping::new();
        for (stage, data) in &self.stages {
            let routes = serde_yaml::to_value(&data.routes).map_err(|_| invalid())?;
            stages.insert(Value::String(stage.clone()), routes);
        }
        let mut block = Mapping::new();
        block.insert(Value::String("version".into()), Value::String("1".into()));
        block.insert(Value::String("stages".into()), Value::Mapping(stages));
        if root
            .insert(Value::String("routing".into()), Value::Mapping(block))
            .is_some()
        {
            return Err(invalid());
        }
        let actual: Value = serde_yaml::from_str(candidate).map_err(|_| invalid())?;
        if actual != expected {
            return Err(invalid());
        }
        routing::validate_candidate(candidate).map_err(|_| invalid())?;
        Ok(())
    }

    /// Verify a candidate against explicit, strictly ordered insertions into
    /// this plan's original snapshot, and check its routed semantics. This
    /// proves that no original byte was removed, reordered or replaced under
    /// the provided witness. It does NOT prove comment attachment, supported
    /// YAML constructs, safe insertion locations, staleness, filesystem
    /// identity, atomicity or consent, and cannot authorize a schema write.
    pub fn verify_candidate_insertions(
        &self,
        candidate: &str,
        edits: &[MigrationInsertion<'_>],
    ) -> Result<()> {
        const MAX_CANDIDATE_BYTES: usize = 8 * 1_048_576;
        const MAX_INSERTIONS: usize = 4_096;
        let invalid =
            || anyhow::anyhow!("Migration candidate does not match the insertion witness");
        if candidate.len() > MAX_CANDIDATE_BYTES || edits.len() > MAX_INSERTIONS {
            return Err(invalid());
        }
        let source = self.source.as_bytes();
        let target = candidate.as_bytes();
        let mut source_cursor = 0usize;
        let mut target_cursor = 0usize;
        let mut previous = None;
        for edit in edits {
            if edit.text.is_empty()
                || edit.offset > source.len()
                || !self.source.is_char_boundary(edit.offset)
                || previous.is_some_and(|offset| edit.offset <= offset)
            {
                return Err(invalid());
            }
            let unchanged = &source[source_cursor..edit.offset];
            let end = target_cursor
                .checked_add(unchanged.len())
                .ok_or_else(invalid)?;
            if target.get(target_cursor..end) != Some(unchanged) {
                return Err(invalid());
            }
            target_cursor = end;
            let inserted = edit.text.as_bytes();
            let end = target_cursor
                .checked_add(inserted.len())
                .ok_or_else(invalid)?;
            if target.get(target_cursor..end) != Some(inserted) {
                return Err(invalid());
            }
            target_cursor = end;
            source_cursor = edit.offset;
            previous = Some(edit.offset);
        }
        if target.get(target_cursor..) != Some(&source[source_cursor..]) {
            return Err(invalid());
        }
        self.verify_candidate_semantics(candidate)
            .map_err(|_| invalid())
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
    // Bound the repeated route names as well as the number of routes: a
    // small schema can otherwise expand one huge name across many stages.
    const MAX_EXPANDED_NAME_BYTES: usize = 8 * 1_048_576;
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
    let name_bytes = schema
        .secrets
        .keys()
        .try_fold(0usize, |sum, name| sum.checked_add(name.len()))
        .and_then(|sum| sum.checked_mul(schema.stages.len()))
        .context("Too many route name bytes for migration planning")?;
    if name_bytes > MAX_EXPANDED_NAME_BYTES {
        bail!("Too many route name bytes for migration planning");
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
    Ok(MigrationPlan {
        source: yaml.to_owned(),
        providers,
        stages,
    })
}
