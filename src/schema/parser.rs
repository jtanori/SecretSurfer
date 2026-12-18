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
use std::collections::HashSet;
use std::path::Path;

use super::types::{SecretFormat, SecretWeaverSchema};

pub fn parse_schema(yaml_str: &str) -> Result<SecretWeaverSchema> {
    reject_unknown_fields(yaml_str)?;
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

// ─── Unknown-field rejection (ADR-0012) ───────────────────────────────
//
// serde alone cannot express "these keys are the only allowed ones" for the
// internally-tagged provider enum (`#[serde(tag = "type")]`), so strictness
// is enforced once, up front, by walking the raw YAML tree instead of
// relying on per-struct attributes. Unknown keys are a hard error with a
// precise path (e.g. `secrets.DATABASE_URL: unknown field 'requied'`).

const KNOWN_ROOT: &[&str] = &["version", "project", "stages", "secrets", "groups"];
const KNOWN_PROJECT: &[&str] = &["name", "description"];
const KNOWN_STAGE: &[&str] = &["description", "providers", "inherits_from"];
const KNOWN_SECRET: &[&str] = &[
    "description",
    "required",
    "optional",
    "required_when",
    "format",
    "pattern",
    "example",
    "default",
    "min_length",
    "max_length",
    "enum_values",
    "sensitive",
    "depends_on",
    "generate",
    "tags",
    "provider_options",
    "destinations",
];
const KNOWN_CONDITIONAL: &[&str] = &["condition", "stages"];
const KNOWN_GENERATE: &[&str] = &["type", "length", "charset"];
const KNOWN_GROUP: &[&str] = &["description", "secrets"];
const KNOWN_PROVIDER_OPTION: &[&str] = &["scope", "key_name"];
const KNOWN_PROVIDERS: &[&str] = &[
    "env_file",
    "github_actions",
    "aws_secrets_manager",
    "hashicorp_vault",
    "vercel",
    "shell",
];

fn provider_fields(provider_type: &str) -> Option<&'static [&'static str]> {
    match provider_type {
        "env_file" => Some(&["type", "id", "path", "create_if_missing"]),
        "github_actions" => Some(&["type", "id", "repository", "environment", "token_env_var"]),
        "aws_secrets_manager" => Some(&["type", "id", "region", "prefix", "profile"]),
        "hashicorp_vault" => Some(&["type", "id", "address", "path", "auth_method"]),
        "vercel" => Some(&[
            "type",
            "id",
            "project_id",
            "team_id",
            "target",
            "token_env_var",
        ]),
        "shell" => Some(&[
            "type",
            "id",
            "name",
            "push_command",
            "pull_command",
            "check_command",
            "list_command",
            "exists_command",
        ]),
        _ => None,
    }
}

fn mapping_any<'a>(v: &'a serde_yaml::Value, path: &str) -> Result<&'a serde_yaml::Mapping> {
    v.as_mapping()
        .ok_or_else(|| anyhow::anyhow!("{}: expected a mapping", path))
}

fn checked_mapping<'a>(
    v: &'a serde_yaml::Value,
    allowed: &[&str],
    path: &str,
) -> Result<&'a serde_yaml::Mapping> {
    let mapping = mapping_any(v, path)?;
    for key in mapping.keys() {
        let key = key
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("{}: keys must be strings", path))?;
        if !allowed.contains(&key) {
            anyhow::bail!(
                "{}: unknown field '{}' (supported: {})",
                path,
                key,
                allowed.join(", ")
            );
        }
    }
    Ok(mapping)
}

fn field<'m>(mapping: &'m serde_yaml::Mapping, key: &str) -> Option<&'m serde_yaml::Value> {
    mapping.get(serde_yaml::Value::String(key.to_string()))
}

/// `field`, but an explicit `null` counts as absent.
///
/// YAML's `key:` (empty value), `key: null` and `key: ~` all deserialize an
/// `Option<T>` field to `None`, so the strictness walker must not demand a
/// mapping or a list for them: "present but null" and "not written" mean the
/// same thing to the schema types. Without this, `parse_schema` is not
/// idempotent - a document that parses can fail to parse again once it has
/// been re-serialized, which is what the `parse_schema` fuzz target found in
/// `fuzz/corpus/parse_schema/fixture_minimal.yaml`.
fn field_present<'m>(mapping: &'m serde_yaml::Mapping, key: &str) -> Option<&'m serde_yaml::Value> {
    field(mapping, key).filter(|v| !v.is_null())
}

/// Skip a container the document left null (`secrets:` / `stages:` / `groups:`
/// with no value) instead of reporting "expected a mapping".
fn entries_of<'m>(
    v: &'m serde_yaml::Value,
    path: &str,
) -> Result<Vec<(&'m str, &'m serde_yaml::Value)>> {
    if v.is_null() {
        return Ok(Vec::new());
    }
    iter_entries(mapping_any(v, path)?, path)
}

fn iter_entries<'m>(
    mapping: &'m serde_yaml::Mapping,
    path: &str,
) -> Result<Vec<(&'m str, &'m serde_yaml::Value)>> {
    let mut out = Vec::with_capacity(mapping.len());
    for (k, v) in mapping {
        let key = k.as_str().ok_or_else(|| {
            anyhow::anyhow!("{}: keys must be strings (got a non-string key)", path)
        })?;
        out.push((key, v));
    }
    Ok(out)
}

fn reject_unknown_fields(yaml_str: &str) -> Result<()> {
    let root: serde_yaml::Value =
        serde_yaml::from_str(yaml_str).context("Failed to parse YAML schema")?;
    let root_map = checked_mapping(&root, KNOWN_ROOT, "secretweaver.yaml")?;
    if let Some(project) = field_present(root_map, "project") {
        checked_mapping(project, KNOWN_PROJECT, "project")?;
    }

    if let Some(stages) = field_present(root_map, "stages") {
        for (stage_name, stage_cfg) in entries_of(stages, "stages")? {
            let path = format!("stages.{}", stage_name);
            let sm = checked_mapping(stage_cfg, KNOWN_STAGE, &path)?;
            if let Some(providers) = field_present(sm, "providers") {
                let seq = providers
                    .as_sequence()
                    .ok_or_else(|| anyhow::anyhow!("{}.providers: expected a list", path))?;
                for (i, provider) in seq.iter().enumerate() {
                    let ppath = format!("{}.providers[{}]", path, i);
                    let pm = mapping_any(provider, &ppath)?;
                    let ptype = field(pm, "type").and_then(|t| t.as_str()).ok_or_else(|| {
                        anyhow::anyhow!("{}: missing required field 'type'", ppath)
                    })?;
                    let allowed = provider_fields(ptype).ok_or_else(|| {
                        anyhow::anyhow!(
                            "{}: unknown provider type '{}' (supported: {})",
                            ppath,
                            ptype,
                            KNOWN_PROVIDERS.join(", ")
                        )
                    })?;
                    checked_mapping(provider, allowed, &ppath)?;
                }
            }
        }
    }

    if let Some(secrets) = field_present(root_map, "secrets") {
        for (secret_name, sdef) in entries_of(secrets, "secrets")? {
            let path = format!("secrets.{}", secret_name);
            let sm = checked_mapping(sdef, KNOWN_SECRET, &path)?;

            if let Some(rw) = field_present(sm, "required_when") {
                let seq = rw
                    .as_sequence()
                    .ok_or_else(|| anyhow::anyhow!("{}.required_when: expected a list", path))?;
                for (i, cond) in seq.iter().enumerate() {
                    let cpath = format!("{}.required_when[{}]", path, i);
                    checked_mapping(cond, KNOWN_CONDITIONAL, &cpath)?;
                }
            }

            if let Some(gen) = field_present(sm, "generate") {
                let gpath = format!("{}.generate", path);
                checked_mapping(gen, KNOWN_GENERATE, &gpath)?;
            }

            if let Some(defaults) = field_present(sm, "default") {
                mapping_any(defaults, &format!("{}.default", path))?;
            }

            if let Some(destinations) = field_present(sm, "destinations") {
                let dpath = format!("{}.destinations", path);
                for (stage_name, provider_id) in entries_of(destinations, &dpath)? {
                    if provider_id.as_str().is_none() {
                        anyhow::bail!(
                            "{}.{}: expected a provider instance ID string",
                            dpath,
                            stage_name
                        );
                    }
                }
            }

            if let Some(po) = field_present(sm, "provider_options") {
                let popath = format!("{}.provider_options", path);
                for (provider, opts) in entries_of(po, &popath)? {
                    if !KNOWN_PROVIDERS.contains(&provider) {
                        anyhow::bail!(
                            "{}: unknown provider '{}' (supported: {})",
                            popath,
                            provider,
                            KNOWN_PROVIDERS.join(", ")
                        );
                    }
                    let opath = format!("{}.{}", popath, provider);
                    let om = checked_mapping(opts, KNOWN_PROVIDER_OPTION, &opath)?;
                    if let Some(scope) = field_present(om, "scope") {
                        let scope = scope
                            .as_str()
                            .ok_or_else(|| anyhow::anyhow!("{}.scope: expected a string", opath))?;
                        if provider == "github_actions"
                            && !["repository", "environment"].contains(&scope)
                        {
                            anyhow::bail!(
                                "{}.scope must be 'repository' or 'environment' (got '{}')",
                                opath,
                                scope
                            );
                        }
                    }
                    if let Some(key_name) = field_present(om, "key_name") {
                        let key_name = key_name.as_str().ok_or_else(|| {
                            anyhow::anyhow!("{}.key_name: expected a string", opath)
                        })?;
                        if key_name.trim().is_empty() {
                            anyhow::bail!("{}.key_name must not be empty", opath);
                        }
                    }
                }
            }
        }
    }

    if let Some(groups) = field_present(root_map, "groups") {
        for (group_name, gdef) in entries_of(groups, "groups")? {
            let path = format!("groups.{}", group_name);
            checked_mapping(gdef, KNOWN_GROUP, &path)?;
        }
    }

    Ok(())
}

/// Aggregated schema errors (PR #122 review F1). The human renderer prints
/// one line per message; messages must not travel as one joined string
/// through `sanitize_display`, which maps `\n` to `?`. `Display` joins with
/// `\n` for the JSON and GitHub Actions sinks, which handle newlines.
#[derive(Debug)]
pub struct SchemaErrors(pub Vec<String>);

impl std::fmt::Display for SchemaErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.join("\n"))
    }
}

impl std::error::Error for SchemaErrors {}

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

    // Validate stage references on secret definitions. Every dangling
    // (secret, stage) reference is collected so a repair is single-pass
    // (#118); message text per item is unchanged so greps and tests keep
    // matching.
    let mut ref_errors: Vec<String> = Vec::new();
    for (secret_name, def) in &schema.secrets {
        for stage in def.required.iter().chain(def.optional.iter()) {
            if !schema.stages.contains_key(stage) {
                ref_errors.push(format!(
                    "Secret '{}' references unknown stage '{}'. Available stages: {}",
                    secret_name,
                    stage,
                    known_stages()
                ));
            }
        }

        for cond in &def.required_when {
            for stage in &cond.stages {
                if !schema.stages.contains_key(stage) {
                    ref_errors.push(format!(
                        "Secret '{}' has required_when condition referencing unknown stage '{}'. Available stages: {}",
                        secret_name,
                        stage,
                        known_stages()
                    ));
                }
            }
        }

        for stage in def.default.keys() {
            if !schema.stages.contains_key(stage) {
                ref_errors.push(format!(
                    "Secret '{}' has a default for unknown stage '{}'. Available stages: {}",
                    secret_name,
                    stage,
                    known_stages()
                ));
            }
        }
    }

    if !ref_errors.is_empty() {
        // Typed error (review F1): the human sink renders one sanitized line
        // per message instead of one joined blob.
        return Err(anyhow::Error::new(SchemaErrors(ref_errors)));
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

        // FR-SCH-7: `providers` may be omitted only when an ancestor in the
        // chain declares at least one; a chain without any provider is an
        // error that names the stage (`stage::resolver::effective_providers`
        // re-checks for schemas built by hand).
        if chain.iter().all(|s| schema.stages[*s].providers.is_empty()) {
            anyhow::bail!(
                "Stage '{}' has no providers (including inherited)",
                stage_name
            );
        }
    }

    validate_routing(schema)?;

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

fn validate_routing(schema: &SecretWeaverSchema) -> Result<()> {
    // Provider IDs are required only for instances actually selected by an
    // explicit destination. Legacy schemas retain their prior requirements.
    for (secret_name, definition) in &schema.secrets {
        let Some(destinations) = &definition.destinations else {
            continue;
        };
        for (stage_name, provider_id) in destinations {
            if !schema.stages.contains_key(stage_name) {
                anyhow::bail!(
                    "secrets.{}.destinations references unknown stage '{}'",
                    secret_name,
                    stage_name
                );
            }
            if !secret_applies_to_stage(schema, definition, stage_name)? {
                anyhow::bail!(
                    "secrets.{}.destinations.{} is not an applicable stage for this secret",
                    secret_name,
                    stage_name
                );
            }
            validate_provider_target(schema, secret_name, stage_name, provider_id)?;
        }
        for stage_name in schema.stages.keys() {
            if secret_applies_to_stage(schema, definition, stage_name)?
                && !destinations.contains_key(stage_name)
            {
                anyhow::bail!(
                    "secrets.{}.destinations.{} is required because this secret applies to that stage",
                    secret_name,
                    stage_name
                );
            }
        }
    }
    Ok(())
}

fn validate_provider_target(
    schema: &SecretWeaverSchema,
    secret_name: &str,
    stage_name: &str,
    provider_id: &str,
) -> Result<()> {
    let effective = crate::stage::resolver::effective_providers(schema, stage_name)?;
    let mut ids = HashSet::new();
    for provider in &effective {
        if let Some(id) = provider.id() {
            if !ids.insert(id) {
                anyhow::bail!(
                    "stage '{}' has duplicate effective provider ID '{}'",
                    stage_name,
                    id
                );
            }
        }
    }
    if !ids.contains(provider_id) {
        anyhow::bail!(
            "secrets.{}.destinations.{} references provider ID '{}' that is missing or not effective for that stage",
            secret_name,
            stage_name,
            provider_id
        );
    }
    let valid = provider_id.len() <= 64
        && !provider_id.is_empty()
        && provider_id.as_bytes()[0].is_ascii_alphanumeric()
        && provider_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.');
    if !valid {
        anyhow::bail!(
            "provider ID '{}' must start with an ASCII letter or digit and contain only letters, digits, '.', '_' or '-' (max 64 characters)",
            provider_id
        );
    }
    Ok(())
}

fn secret_applies_to_stage(
    schema: &SecretWeaverSchema,
    definition: &super::types::SecretDefinition,
    stage: &str,
) -> Result<bool> {
    let chain = crate::stage::resolver::inheritance_chain(schema, stage)?;
    Ok(definition
        .required
        .iter()
        .chain(&definition.optional)
        .any(|declared| chain.iter().any(|inherited| inherited == declared))
        || definition.required_when.iter().any(|requirement| {
            requirement
                .stages
                .iter()
                .any(|declared| chain.iter().any(|inherited| inherited == declared))
        }))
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
    fn parse_stage_without_providers_when_inheriting() {
        // FR-SCH-7: a stage with `inherits_from` may omit `providers`;
        // the chain (here: base) supplies them.
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
secrets:
  KEY:
    required: [staging]
"#;
        let schema = parse_schema(yaml).unwrap();
        assert!(schema.stages["staging"].providers.is_empty());
        assert_eq!(
            schema.stages["staging"].inherits_from.as_deref(),
            Some("base")
        );
    }

    #[test]
    fn reject_stage_chain_without_providers() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  empty:
    description: "declares no provider and inherits nothing"
secrets: {}
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("no providers (including inherited)"), "{err}");
        assert!(err.contains("'empty'"), "{err}");
    }

    #[test]
    fn reject_inheriting_chain_without_providers() {
        // The child omits providers, but the parent has none either: the
        // whole chain is provider-less and must be rejected.
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  base: {}
  child:
    inherits_from: base
secrets: {}
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("no providers (including inherited)"), "{err}");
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
    fn explicit_destination_selects_one_named_provider_instance() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: .env
      - type: env_file
        id: backup-file
        path: .env.backup
secrets:
  TOKEN:
    required: [local]
    destinations:
      local: backup-file
"#;
        let schema = parse_schema(yaml).unwrap();
        let target =
            crate::stage::resolver::selected_provider_for_secret(&schema, "local", "TOKEN")
                .unwrap()
                .unwrap();
        assert_eq!(target.id(), Some("backup-file"));
    }

    #[test]
    fn explicit_destination_requires_every_applicable_stage() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: .env
  production:
    providers:
      - type: env_file
        id: prod-file
        path: .env.production
secrets:
  TOKEN:
    required: [local, production]
    destinations:
      local: local-file
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("destinations.production"), "{err}");
    }

    #[test]
    fn explicit_destination_rejects_unknown_provider_id() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: .env
secrets:
  TOKEN:
    required: [local]
    destinations:
      local: missing-provider
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(
            err.contains("missing or not effective for that stage"),
            "{err}"
        );
    }

    #[test]
    fn explicit_destination_rejects_provider_not_effective_for_stage() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: .env
  production:
    providers:
      - type: env_file
        id: prod-file
        path: .env.production
secrets:
  TOKEN:
    required: [production]
    destinations:
      production: local-file
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("not effective for that stage"), "{err}");
    }

    #[test]
    fn destinations_do_not_change_provider_options_type_keying() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  production:
    providers:
      - type: github_actions
        id: production-github
        repository: org/repo
secrets:
  API_KEY:
    required: [production]
    destinations:
      production: production-github
    provider_options:
      github_actions:
        scope: repository
        key_name: API_KEY_FOR_CI
"#;
        let schema = parse_schema(yaml).unwrap();
        assert_eq!(
            schema.secrets["API_KEY"].provider_options["github_actions"]
                .scope
                .as_deref(),
            Some("repository")
        );
    }

    #[test]
    fn reject_obsolete_top_level_routing_block() {
        let yaml = MINIMAL.replace("secrets:", "routing:\n  version: \"1\"\nsecrets:");
        let err = parse_schema(&yaml).unwrap_err().to_string();
        assert!(err.contains("unknown field 'routing'"), "{err}");
    }

    #[test]
    fn reject_list_form_destinations() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: .env
secrets:
  TOKEN:
    required: [local]
    destinations:
      - local-file
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("destinations"), "{err}");
        assert!(err.contains("expected a mapping"), "{err}");

        let per_stage_list = yaml.replace("- local-file", "local: [local-file]");
        let err = parse_schema(&per_stage_list).unwrap_err().to_string();
        assert!(
            err.contains("expected a provider instance ID string"),
            "{err}"
        );
    }

    #[test]
    fn reject_duplicate_effective_provider_ids() {
        let yaml = r#"
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        id: same
        path: .env
      - type: env_file
        id: same
        path: .env.backup
secrets:
  TOKEN:
    required: [local]
    destinations:
      local: same
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(
            err.contains("duplicate effective provider ID 'same'"),
            "{err}"
        );
    }

    #[test]
    fn reject_unknown_root_key() {
        let yaml = MINIMAL.replace("stages:", "stgs:");
        let err = parse_schema(&yaml).unwrap_err().to_string();
        assert!(err.contains("unknown field 'stgs'"), "got: {}", err);
    }

    #[test]
    fn reject_unknown_secret_key_typo() {
        let yaml = MINIMAL.replace("required:", "requied:");
        let err = parse_schema(&yaml).unwrap_err().to_string();
        assert!(err.contains("requied"), "got: {}", err);
    }

    #[test]
    fn reject_unknown_provider_field() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
        repostory: "typo"
secrets:
  KEY:
    required: [local]
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("repostory"), "got: {}", err);
    }

    #[test]
    fn reject_unknown_provider_type() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: gcp_secret_manager
        project: "x"
secrets:
  KEY:
    required: [local]
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("gcp_secret_manager"), "got: {}", err);
    }

    #[test]
    fn reject_unknown_generate_key() {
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
    generate:
      type: random
      lenght: 32
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("lenght"), "got: {}", err);
    }

    #[test]
    fn reject_invalid_github_actions_scope() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
secrets:
  KEY:
    required: [local]
    provider_options:
      github_actions:
        scope: org
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("repository"), "got: {}", err);
    }

    #[test]
    fn reject_empty_key_name_override() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
secrets:
  KEY:
    required: [local]
    provider_options:
      github_actions:
        key_name: "   "
"#;
        let err = parse_schema(yaml).unwrap_err().to_string();
        assert!(err.contains("key_name"), "got: {}", err);
    }

    #[test]
    fn parse_provider_options_roundtrip() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
secrets:
  DATABASE_URL:
    required: [local]
    provider_options:
      github_actions:
        scope: environment
        key_name: STAGING_DB_URL
"#;
        let schema = parse_schema(yaml).unwrap();
        let def = &schema.secrets["DATABASE_URL"];
        assert_eq!(
            def.provider_key_name("github_actions", "DATABASE_URL"),
            "STAGING_DB_URL"
        );
        let opts = def.options_for("github_actions").unwrap();
        assert_eq!(opts.scope.as_deref(), Some("environment"));
        assert_eq!(
            def.provider_key_name("env_file", "DATABASE_URL"),
            "DATABASE_URL"
        );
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

    /// `parse_schema` must be idempotent: parse → serialize → parse gives the
    /// same schema back.
    ///
    /// It was not. An absent `generate` deserialized to `None`, which serde
    /// then wrote out as an explicit `generate: null`, and the strictness
    /// walker rejected that with "expected a mapping" — so *every* schema
    /// without a `generate` block failed to re-parse, including the one
    /// `secretweaver init` writes. Found by the `parse_schema` fuzz target
    /// replaying `fuzz/corpus/parse_schema/fixture_minimal.yaml`.
    #[test]
    fn parse_serialize_parse_is_idempotent() {
        for yaml in [
            // No optional field set at all — the shape that used to fail.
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
  API_KEY:
    description: "A simple key"
    required: [local]
"#,
            // Every optional field set, so the round trip is checked both ways.
            r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  local:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env"
secrets:
  API_KEY:
    required: [local]
    pattern: "^sk-"
    example: "sk-abc123"
    min_length: 8
    max_length: 64
    default:
      local: "dev-only"
    provider_options:
      github_actions:
        scope: repository
        key_name: "API_KEY_PROD"
    generate:
      type: random
      length: 48
      charset: "abcdef0123456789"
"#,
        ] {
            let schema = parse_schema(yaml).unwrap();
            let remarshalled = serde_yaml::to_string(&schema).unwrap();
            let reparsed = parse_schema(&remarshalled)
                .unwrap_or_else(|e| panic!("re-serialized schema must parse: {e}\n{remarshalled}"));
            assert_eq!(
                serde_json::to_value(&schema).unwrap(),
                serde_json::to_value(&reparsed).unwrap(),
                "round trip changed the schema:\n{remarshalled}"
            );
        }
    }

    /// An optional field written as an explicit null means the same as not
    /// writing it: `key:`, `key: null` and `key: ~` all deserialize to `None`,
    /// so the strictness walker must not demand a mapping or a list for them.
    #[test]
    fn explicit_nulls_are_treated_as_absent() {
        let with_nulls = r#"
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
    required_when:
    generate:
    default:
    provider_options:
    pattern:
"#;
        let omitted = r#"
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
"#;
        let a = parse_schema(with_nulls).unwrap_or_else(|e| panic!("nulls must parse: {e}"));
        let b = parse_schema(omitted).unwrap();
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            serde_json::to_value(&b).unwrap(),
            "explicit nulls must be equivalent to omitting the field"
        );
        assert!(a.secrets["KEY"].generate.is_none());
    }
}
