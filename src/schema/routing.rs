//! Validation of proposed explicit routing documents.
//!
//! This is a draft-only, side-effect-free validator, not permission to use a
//! routed schema with existing provider operations. `parser::parse_schema`
//! still rejects both `routing` and provider `id` fields. Enabling those fields
//! there before all write paths enforce them could silently fan out secrets.
//!
//! The temporary schema used for validation is never returned, and the YAML
//! transformation here is never written to disk: it is not a schema editor.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Context, Result};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_yaml::{Mapping, Value};

use super::parser;
use crate::stage::resolver;

/// The validated destination IDs, indexed by stage and schema secret name.
/// Provider indices are intentionally not exposed as persistent identifiers.
#[derive(Debug)]
pub struct ValidatedRouting {
    routes: IndexMap<String, IndexMap<String, Vec<String>>>,
}

impl ValidatedRouting {
    /// Returns the explicitly selected destinations, including an explicit
    /// empty slice when the user chose no destinations. Missing is not fan-out.
    pub fn destinations(&self, stage: &str, secret: &str) -> Option<&[String]> {
        self.routes.get(stage)?.get(secret).map(Vec::as_slice)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoutingDraft {
    version: String,
    stages: IndexMap<String, IndexMap<String, Vec<String>>>,
}

fn key(name: &str) -> Value {
    Value::String(name.to_owned())
}

fn mapping<'a>(value: &'a mut Value, context: &str) -> Result<&'a mut Mapping> {
    value
        .as_mapping_mut()
        .with_context(|| format!("{context}: expected a mapping"))
}

/// Validate a complete *proposed* YAML document without changing any files,
/// constructing providers, executing commands, or making network requests.
///
/// Requires stable `id` fields on every provider and `routing.version: "1"`.
/// This does not make the document usable by the current CLI: the normal
/// schema parser continues to reject it until routing is enforced everywhere.
pub fn validate_candidate(yaml: &str) -> Result<ValidatedRouting> {
    // Schema metadata may itself contain sensitive literals. Do not relay
    // parser/serde errors, which can include input scalars or source excerpts.
    let mut root: Value =
        serde_yaml::from_str(yaml).map_err(|_| anyhow::anyhow!("Invalid proposed YAML"))?;
    let root = mapping(&mut root, "schema")?;
    let routing_value = root
        .remove(key("routing"))
        .context("Explicit routing block is required")?;
    // serde_yaml can deserialize null as an empty Vec, which would silently
    // turn an invalid route into the explicit no-destinations choice. Check
    // the raw node types first and reject null at every routing level.
    let routing_map = routing_value
        .as_mapping()
        .context("Routing must be a mapping")?;
    if !routing_map
        .get(key("version"))
        .is_some_and(Value::is_string)
    {
        bail!("Routing version must be a string");
    }
    let stage_map = routing_map
        .get(key("stages"))
        .and_then(Value::as_mapping)
        .context("Routing stages must be a mapping")?;
    for (stage, routes) in stage_map {
        if !stage.is_string() {
            bail!("Routing stage names must be strings");
        }
        let routes = routes
            .as_mapping()
            .context("Each stage needs a routing map")?;
        for (name, destinations) in routes {
            if !name.is_string() {
                bail!("Routing secret names must be strings");
            }
            let destinations = destinations
                .as_sequence()
                .context("Each route must be a list")?;
            if destinations.iter().any(|id| !id.is_string()) {
                bail!("Routing destination ids must be strings");
            }
        }
    }
    let routing: RoutingDraft = serde_yaml::from_value(routing_value)
        .map_err(|_| anyhow::anyhow!("Invalid routing block"))?;
    if routing.version != "1" {
        bail!("Unsupported routing version; expected \"1\"");
    }

    let stages = root.get_mut(key("stages")).context("Stages are required")?;
    let stages = mapping(stages, "stages")?;
    let mut ids_by_stage: HashMap<String, Vec<String>> = HashMap::new();
    let mut all_ids = HashSet::new();
    for (stage_name, stage) in stages {
        let stage_name = stage_name.as_str().context("Stage names must be strings")?;
        let stage = mapping(stage, "stage")?;
        let mut ids = Vec::new();
        if let Some(providers) = stage.get_mut(key("providers")) {
            if !providers.is_null() {
                let providers = providers
                    .as_sequence_mut()
                    .context("Stage providers must be a list")?;
                for provider in providers {
                    let provider = mapping(provider, "provider")?;
                    let id_value = provider
                        .remove(key("id"))
                        .context("Every provider needs a stable id")?;
                    let id = id_value.as_str().context("Provider id must be a string")?;
                    if id.is_empty()
                        || id.len() > 64
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    {
                        bail!("Provider id must be 1–64 ASCII letters, digits, underscores or hyphens");
                    }
                    if !all_ids.insert(id.to_owned()) {
                        bail!("Provider ids must be globally unique");
                    }
                    ids.push(id.to_owned());
                }
            }
        }
        ids_by_stage.insert(stage_name.to_owned(), ids);
    }

    // Reuse every existing strict schema and inheritance check. Serialization
    // here is confined to memory; never use it to rewrite the user's YAML.
    let schema_yaml = serde_yaml::to_string(root)
        .map_err(|_| anyhow::anyhow!("Cannot validate proposed schema"))?;
    let schema = parser::parse_schema(&schema_yaml)
        .map_err(|_| anyhow::anyhow!("Proposed schema is invalid"))?;

    for stage in routing.stages.keys() {
        if !schema.stages.contains_key(stage) {
            bail!("Routing contains an unknown stage");
        }
    }
    for stage in schema.stages.keys() {
        let routes = routing
            .stages
            .get(stage)
            .context("Every stage needs an explicit routing map")?;
        let chain = resolver::inheritance_chain(&schema, stage)?;
        let effective_ids: HashSet<&str> = chain
            .iter()
            .flat_map(|owner| ids_by_stage[owner].iter().map(String::as_str))
            .collect();
        for (name, destinations) in routes {
            if !schema.secrets.contains_key(name) {
                bail!("Routing references an undeclared secret");
            }
            let mut seen = HashSet::new();
            for id in destinations {
                if !seen.insert(id) {
                    bail!("A routing destination is listed more than once");
                }
                if !effective_ids.contains(id.as_str()) {
                    bail!("Routing references a missing or ineffective provider id");
                }
            }
        }
        for (name, definition) in &schema.secrets {
            let applies = chain.iter().any(|s| {
                definition.required.contains(s)
                    || definition.optional.contains(s)
                    || definition
                        .required_when
                        .iter()
                        .any(|rule| rule.stages.contains(s))
            });
            if applies && !routes.contains_key(name) {
                bail!("A stage-relevant secret is missing an explicit route");
            }
        }
    }
    Ok(ValidatedRouting {
        routes: routing.stages,
    })
}
