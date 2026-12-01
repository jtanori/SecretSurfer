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
use super::types::{ProviderConfig, SecretDefinition, SecretWeaverSchema};
use crate::stage::resolver;

/// A validated draft and its private, immutable provider/ID binding.
/// Provider indices are intentionally not exposed as persistent identifiers.
pub struct ValidatedRouting {
    routes: IndexMap<String, IndexMap<String, Vec<String>>>,
    schema: SecretWeaverSchema,
    ids_by_stage: HashMap<String, Vec<String>>,
}

// Schema metadata may contain sensitive literals; never print the schema or
// provider configs through Debug, including in a test's unwrap_err output.
impl std::fmt::Debug for ValidatedRouting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ValidatedRouting { [redacted] }")
    }
}

/// Names-only plan for a complete input set. This is not authorization to
/// write: callers must still preview exact scopes, obtain confirmation and
/// enforce provider-specific safety checks before any operation.
pub struct WritePlan<'a> {
    entries: Vec<PlannedSecret<'a>>,
}

impl std::fmt::Debug for WritePlan<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WritePlan { [redacted] }")
    }
}

impl<'a> WritePlan<'a> {
    pub fn entries(&self) -> &[PlannedSecret<'a>] {
        &self.entries
    }

    /// Identify obvious possible overlaps without I/O or provider creation.
    /// This is an incomplete warning, never evidence that other destinations
    /// are distinct or that a write is safe. In particular aliases, symlinks,
    /// hard links, API account resolution, shell commands and remote records
    /// remain unknown. Vercel matches are flagged even for disjoint configured
    /// targets because its current single-record fallback can retarget.
    /// The bound prevents quadratic work on untrusted or unusually large plans;
    /// exceeding it returns an error instead of a misleading partial report.
    pub fn possible_overlaps(&self) -> Result<OverlapReport<'_>> {
        const MAX_DESTINATIONS: usize = 512;
        let mut destinations = Vec::new();
        for secret in &self.entries {
            for provider in &secret.destinations {
                if destinations.len() == MAX_DESTINATIONS {
                    bail!("Too many destinations for static overlap analysis");
                }
                destinations.push((secret, provider));
            }
        }
        let mut warnings = Vec::new();
        for i in 0..destinations.len() {
            for j in (i + 1)..destinations.len() {
                let (left, lp) = destinations[i];
                let (right, rp) = destinations[j];
                if let Some(kind) = obvious_overlap(left, lp, right, rp) {
                    warnings.push(PossibleOverlap {
                        kind,
                        left_secret: &left.key,
                        left_provider: lp.id,
                        right_secret: &right.key,
                        right_provider: rp.id,
                    });
                }
            }
        }
        Ok(OverlapReport { warnings })
    }
}

/// An in-memory source snapshot paired with one exact routing plan. This is
/// not authorization to write, nor a promise that provider impact, schema
/// constraints, conflicts, file freshness, consent or platform safety were
/// checked. It never creates providers or performs I/O.
pub struct PreparedRoutedPush<'a> {
    plan: WritePlan<'a>,
    values: Vec<PreparedValue>,
}

struct PreparedValue {
    state: SourceValueState,
    // Values can contain credentials. Never derive Debug/Serialize or log them.
    value: Option<String>,
}

/// Classification only: usable means merely nonempty and not a known mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceValueState {
    Usable,
    Empty,
    Masked,
}

impl std::fmt::Debug for PreparedRoutedPush<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparedRoutedPush { [redacted] }")
    }
}

/// One name, its selected destinations and its value from the same snapshot.
/// Retrieving a usable value does not authorize a mutation.
pub struct PreparedRoutedEntry<'p, 's> {
    planned: &'p PlannedSecret<'s>,
    value: &'p PreparedValue,
}

impl std::fmt::Debug for PreparedRoutedEntry<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparedRoutedEntry { [redacted] }")
    }
}

impl<'p, 's> PreparedRoutedEntry<'p, 's> {
    pub fn planned(&self) -> &'p PlannedSecret<'s> {
        self.planned
    }
    pub fn value_state(&self) -> SourceValueState {
        self.value.state
    }
    /// Sensitive value for a future explicitly authorized consumer; never log
    /// or serialize it. Empty, masked and no-destination values are unavailable.
    pub fn usable_value(&self) -> Option<&'p str> {
        if self.planned.destinations.is_empty() {
            None
        } else {
            self.value.value.as_deref()
        }
    }
}

impl<'a> PreparedRoutedPush<'a> {
    pub fn entries(&self) -> impl Iterator<Item = PreparedRoutedEntry<'_, 'a>> {
        self.plan
            .entries
            .iter()
            .zip(&self.values)
            .map(|(planned, value)| PreparedRoutedEntry { planned, value })
    }
    pub fn possible_overlaps(&self) -> Result<OverlapReport<'_>> {
        self.plan.possible_overlaps()
    }

    /// Check the declared per-value format, pattern, length and enum rules for
    /// usable values with destinations. This is not stage requirement checking,
    /// provider validation, freshness, consent or authorization to write.
    /// Fail closed on resource limits rather than returning a partial report.
    pub fn check_source_values(&self) -> Result<Vec<SourceValueCheck<'_>>> {
        const MAX_PATTERN_BYTES: usize = 65_536;
        const MAX_REGEX_SIZE: usize = 1_048_576;
        let mut pattern_bytes = 0usize;
        let mut checks = Vec::with_capacity(self.values.len());
        for entry in self.entries() {
            let status = if entry.planned.destinations.is_empty() {
                SourceCheckStatus::NoDestinations
            } else if entry.value.state == SourceValueState::Empty {
                SourceCheckStatus::Empty
            } else if entry.value.state == SourceValueState::Masked {
                SourceCheckStatus::Masked
            } else {
                let value = entry
                    .usable_value()
                    .context("Invalid source value binding")?;
                let definition = entry.planned.definition;
                let mut failures = Vec::new();
                if crate::engine::checker::check_format("", value, &definition.format).is_some() {
                    failures.push(SourceCheckFailure::Format);
                }
                if let Some(pattern) = &definition.pattern {
                    pattern_bytes = pattern_bytes
                        .checked_add(pattern.len())
                        .filter(|n| *n <= MAX_PATTERN_BYTES)
                        .context("Source value checks exceed pattern limits")?;
                    let regex = regex::RegexBuilder::new(pattern)
                        .size_limit(MAX_REGEX_SIZE)
                        .build()
                        .map_err(|_| {
                            anyhow::anyhow!("Could not safely evaluate a source value pattern")
                        })?;
                    if !regex.is_match(value) {
                        failures.push(SourceCheckFailure::Pattern);
                    }
                }
                if definition.min_length.is_some_and(|min| value.len() < min) {
                    failures.push(SourceCheckFailure::MinimumLength);
                }
                if definition.max_length.is_some_and(|max| value.len() > max) {
                    failures.push(SourceCheckFailure::MaximumLength);
                }
                if definition.format == super::types::SecretFormat::Enum
                    && !definition
                        .enum_values
                        .iter()
                        .any(|allowed| allowed == value)
                {
                    failures.push(SourceCheckFailure::Enum);
                }
                SourceCheckStatus::Checked(failures)
            };
            checks.push(SourceValueCheck {
                key: &entry.planned.key,
                status,
            });
        }
        Ok(checks)
    }
}

/// Categories only: never include a value, pattern, enum literal or length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCheckFailure {
    Format,
    Pattern,
    MinimumLength,
    MaximumLength,
    Enum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceCheckStatus {
    /// An empty vector means only that the applicable per-value checks passed.
    Checked(Vec<SourceCheckFailure>),
    Empty,
    Masked,
    NoDestinations,
}

/// Only the name and value-free classification are accessible. Debug redacts
/// even the name, which can itself contain sensitive metadata.
pub struct SourceValueCheck<'a> {
    key: &'a str,
    status: SourceCheckStatus,
}

impl SourceValueCheck<'_> {
    pub fn key(&self) -> &str {
        self.key
    }
    pub fn status(&self) -> &SourceCheckStatus {
        &self.status
    }
}

impl std::fmt::Debug for SourceValueCheck<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SourceValueCheck { [redacted] }")
    }
}

/// Static warnings only. Absence of warnings does not establish safety.
pub struct OverlapReport<'a> {
    warnings: Vec<PossibleOverlap<'a>>,
}

impl std::fmt::Debug for OverlapReport<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OverlapReport { [redacted] }")
    }
}

impl<'a> OverlapReport<'a> {
    pub fn warnings(&self) -> &[PossibleOverlap<'a>] {
        &self.warnings
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlapKind {
    EnvFile,
    GitHubActions,
    Vercel,
}

/// Names and IDs only; no provider configuration, secret values or tokens.
pub struct PossibleOverlap<'a> {
    pub kind: OverlapKind,
    pub left_secret: &'a str,
    pub left_provider: &'a str,
    pub right_secret: &'a str,
    pub right_provider: &'a str,
}

fn github_scope<'a>(
    secret: &'a PlannedSecret<'_>,
    environment: Option<&'a str>,
) -> Option<Option<&'a str>> {
    let scope = secret
        .definition
        .options_for("github_actions")
        .and_then(|o| o.scope.as_deref());
    match (scope, environment) {
        (Some("repository"), _) | (None, None) => Some(None),
        (Some("environment"), Some(env)) | (None, Some(env)) => Some(Some(env)),
        _ => None,
    }
}

fn obvious_overlap(
    left: &PlannedSecret<'_>,
    lp: &PlannedProvider<'_>,
    right: &PlannedSecret<'_>,
    rp: &PlannedProvider<'_>,
) -> Option<OverlapKind> {
    match (lp.config, rp.config) {
        (ProviderConfig::EnvFile { path: a, .. }, ProviderConfig::EnvFile { path: b, .. })
            if a == b && left.key == right.key =>
        {
            Some(OverlapKind::EnvFile)
        }
        (
            ProviderConfig::GitHubActions {
                repository: a,
                environment: ae,
                ..
            },
            ProviderConfig::GitHubActions {
                repository: b,
                environment: be,
                ..
            },
        ) => {
            let an = left
                .definition
                .options_for("github_actions")
                .and_then(|options| options.key_name.as_deref())
                .unwrap_or(&left.key);
            let bn = right
                .definition
                .options_for("github_actions")
                .and_then(|options| options.key_name.as_deref())
                .unwrap_or(&right.key);
            let scopes_match = match (
                github_scope(left, ae.as_deref()),
                github_scope(right, be.as_deref()),
            ) {
                (Some(None), Some(None)) => true,
                (Some(Some(a)), Some(Some(b))) => a.eq_ignore_ascii_case(b),
                _ => false,
            };
            if a.eq_ignore_ascii_case(b) && an.eq_ignore_ascii_case(bn) && scopes_match {
                Some(OverlapKind::GitHubActions)
            } else {
                None
            }
        }
        (
            ProviderConfig::Vercel { project_id: a, .. },
            ProviderConfig::Vercel { project_id: b, .. },
        ) if a == b && left.key == right.key => Some(OverlapKind::Vercel),
        _ => None,
    }
}

/// A source key and its explicitly selected provider instances. An empty
/// destinations slice is an intentional no-op, not a request to fan out.
pub struct PlannedSecret<'a> {
    key: String,
    definition: &'a SecretDefinition,
    destinations: Vec<PlannedProvider<'a>>,
}

impl<'a> PlannedSecret<'a> {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn destinations(&self) -> &[PlannedProvider<'a>] {
        &self.destinations
    }

    /// GitHub's per-secret provider-facing name and scope override. Values
    /// and other schema metadata are deliberately not exposed.
    pub fn github_options(&self) -> (Option<&str>, Option<&str>) {
        let options = self.definition.options_for("github_actions");
        (
            options.and_then(|o| o.scope.as_deref()),
            options.and_then(|o| o.key_name.as_deref()),
        )
    }
}

/// Exact ID and configuration from the same validated immutable snapshot.
/// It is deliberately not serializable or printable via Debug.
pub struct PlannedProvider<'a> {
    id: &'a str,
    config: &'a ProviderConfig,
}

impl PlannedProvider<'_> {
    pub fn id(&self) -> &str {
        self.id
    }

    pub fn config(&self) -> &ProviderConfig {
        self.config
    }
}

impl ValidatedRouting {
    /// Bind validated names, values and destination configurations from one
    /// bounded dotenv snapshot. Reject the entire source if any entry is
    /// malformed, duplicated, undeclared or unrouted; no partial plan escapes.
    /// Empty and known mask values have no retrievable value. This intentionally
    /// differs from legacy env-file-only empty-value behavior and is not a write
    /// authorization or full value/schema validation.
    pub fn prepare_dotenv_push(&self, stage: &str, source: &str) -> Result<PreparedRoutedPush<'_>> {
        let entries = crate::providers::env_file::parse_routed_source(source)
            .map_err(|_| anyhow::anyhow!("Invalid, ambiguous or oversized dotenv source"))?;
        let keys: Vec<_> = entries.iter().map(|(key, _)| key.clone()).collect();
        let plan = self.plan_writes(stage, &keys)?;
        let values = entries
            .into_iter()
            .zip(&plan.entries)
            .map(
                |((_, value), planned)| match crate::providers::unwritable_value_reason(&value) {
                    Some("empty") => PreparedValue {
                        state: SourceValueState::Empty,
                        value: None,
                    },
                    Some(_) => PreparedValue {
                        state: SourceValueState::Masked,
                        value: None,
                    },
                    None => PreparedValue {
                        state: SourceValueState::Usable,
                        value: if planned.destinations.is_empty() {
                            None
                        } else {
                            Some(value)
                        },
                    },
                },
            )
            .collect();
        Ok(PreparedRoutedPush { plan, values })
    }

    /// Returns the explicitly selected destinations, including an explicit
    /// empty slice when the user chose no destinations. Missing is not fan-out.
    pub fn destinations(&self, stage: &str, secret: &str) -> Option<&[String]> {
        self.routes.get(stage)?.get(secret).map(Vec::as_slice)
    }

    /// Plan *all* source names before constructing any provider. Unknown,
    /// duplicated, or unrouted names reject the entire plan; there is no
    /// `allow_undeclared` escape hatch or legacy fan-out in routed mode.
    /// Destinations follow inherited provider order, base first, independent
    /// of route-list order. This method never reads values or performs I/O.
    /// Any future caller must bind values to this exact validated input
    /// snapshot, not re-read a source after planning. Provider scope collisions,
    /// aliases, external mutations and Vercel target impact are not validated
    /// here and remain mandatory checks before enabling writes.
    pub fn plan_writes(&self, stage: &str, keys: &[String]) -> Result<WritePlan<'_>> {
        let routes = self.routes.get(stage).context("Unknown routing stage")?;
        let chain = resolver::inheritance_chain(&self.schema, stage)
            .map_err(|_| anyhow::anyhow!("Invalid routing stage"))?;
        const MAX_INPUT_KEYS: usize = 25_000;
        const MAX_PLANNED_DESTINATIONS: usize = 100_000;
        if keys.len() > MAX_INPUT_KEYS {
            bail!("Source exceeds routing plan limits");
        }
        let mut seen = HashSet::new();
        let mut total_destinations = 0usize;
        // Validate the entire input set before building even an in-memory plan.
        for name in keys {
            if !seen.insert(name) {
                bail!("Source contains a duplicate secret name");
            }
            if !self.schema.secrets.contains_key(name) {
                bail!("Source contains an undeclared secret");
            }
            let selected = routes
                .get(name)
                .context("Source contains a secret without an explicit route")?;
            total_destinations = total_destinations
                .checked_add(selected.len())
                .filter(|n| *n <= MAX_PLANNED_DESTINATIONS)
                .context("Source exceeds routing plan limits")?;
        }

        let mut providers = Vec::new();
        for owner in &chain {
            let ids = self
                .ids_by_stage
                .get(owner)
                .context("Invalid provider binding")?;
            let configs = &self.schema.stages[owner].providers;
            if ids.len() != configs.len() {
                bail!("Invalid provider binding");
            }
            providers.extend(ids.iter().zip(configs.iter()));
        }
        let by_id: HashMap<_, _> = providers
            .iter()
            .enumerate()
            .map(|(index, (id, config))| (id.as_str(), (index, *config)))
            .collect();
        let mut entries = Vec::with_capacity(keys.len());
        for name in keys {
            let selected = &routes[name];
            let mut bound = Vec::with_capacity(selected.len());
            for id in selected {
                let (index, config) = by_id
                    .get(id.as_str())
                    .context("A routing destination could not be bound to a provider")?;
                bound.push((*index, PlannedProvider { id, config }));
            }
            bound.sort_unstable_by_key(|(index, _)| *index);
            let destinations = bound.into_iter().map(|(_, provider)| provider).collect();
            entries.push(PlannedSecret {
                key: name.clone(),
                definition: &self.schema.secrets[name],
                destinations,
            });
        }
        Ok(WritePlan { entries })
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
    const MAX_CANDIDATE_BYTES: usize = 8 * 1_048_576;
    if yaml.len() > MAX_CANDIDATE_BYTES {
        bail!("Routing candidate exceeds validation limits");
    }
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
    let mut route_count = 0usize;
    let mut destination_count = 0usize;
    for (stage, routes) in stage_map {
        if !stage.is_string() {
            bail!("Routing stage names must be strings");
        }
        let routes = routes
            .as_mapping()
            .context("Each stage needs a routing map")?;
        for (name, destinations) in routes {
            route_count = route_count
                .checked_add(1)
                .filter(|n| *n <= 25_000)
                .context("Routing candidate exceeds validation limits")?;
            if !name.is_string() {
                bail!("Routing secret names must be strings");
            }
            let destinations = destinations
                .as_sequence()
                .context("Each route must be a list")?;
            destination_count = destination_count
                .checked_add(destinations.len())
                .filter(|n| *n <= 100_000)
                .context("Routing candidate exceeds validation limits")?;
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
        schema,
        ids_by_stage,
    })
}
