//! Validation engine.
//!
//! [`validate_stage`] pulls the current secret values from a provider and
//! checks them against the schema: dependency-aware presence, format,
//! pattern, length and enum constraints. It produces a [`ValidationReport`]
//! that is independent of output format — formatting lives in the CLI.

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
    let all_secrets = provider
        .get_all()
        .await
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    // Write-only providers (GitHub Actions) report presence with masked
    // placeholder values — never run format/pattern/length checks on them
    // (capability contract, FR-PRV-9). A readable provider masks only the
    // keys carrying `write_only` metadata (mixed merged views).
    let masked: std::collections::HashSet<String> = if !provider.capabilities().can_read_values {
        schema.secrets.keys().cloned().collect()
    } else {
        all_secrets
            .iter()
            .filter(|s| {
                s.metadata
                    .get("write_only")
                    .map(|v| v == "true")
                    .unwrap_or(false)
            })
            .map(|s| s.key.clone())
            .collect()
    };
    let present: HashMap<String, String> =
        all_secrets.into_iter().map(|s| (s.key, s.value)).collect();
    validate_present(schema, stage, present, &masked)
}

/// Validate an already-gathered `present` map against the schema.
///
/// This is the multi-provider entry point (plan decision D2): `cmd_validate`
/// passes the orchestrator's merged view here. `masked` names keys whose
/// values are hidden behind a write-only provider — they still count as
/// present but skip format/pattern/length checks.
pub fn validate_present(
    schema: &SecretWeaverSchema,
    stage: &str,
    present: HashMap<String, String>,
    masked: &std::collections::HashSet<String>,
) -> anyhow::Result<ValidationReport> {
    if !schema.stages.contains_key(stage) {
        anyhow::bail!(
            "Unknown stage '{}'. Available stages: {}",
            stage,
            schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }

    let dep_graph = DependencyGraph::build(schema).map_err(|e| anyhow::anyhow!("{}", e))?;

    let mut issues = dep_graph.evaluate_requirements(&present, schema, stage);

    // Validate format/pattern/length for the secrets that are present.
    for (name, def) in &schema.secrets {
        let value = match present.get(name) {
            Some(v) => v,
            None => continue,
        };
        if masked.contains(name) {
            continue;
        }

        if let Some(issue) = check_format(name, value, &def.format) {
            issues.push(issue);
        }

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

        if let Some(min) = def.min_length {
            if value.len() < min {
                issues.push(ValidationIssue::TooShort {
                    secret: name.clone(),
                    min,
                    actual: value.len(),
                });
            }
        }

        if let Some(max) = def.max_length {
            if value.len() > max {
                issues.push(ValidationIssue::TooLong {
                    secret: name.clone(),
                    max,
                    actual: value.len(),
                });
            }
        }

        if def.format == SecretFormat::Enum
            && !def.enum_values.is_empty()
            && !def.enum_values.contains(value)
        {
            issues.push(ValidationIssue::InvalidEnum {
                secret: name.clone(),
                allowed: def.enum_values.clone(),
                got_len: value.len(),
            });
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

/// Check a value against a built-in format. Returns `None` when valid.
pub(crate) fn check_format(
    name: &str,
    value: &str,
    format: &SecretFormat,
) -> Option<ValidationIssue> {
    let bad = |expected: &str| {
        Some(ValidationIssue::InvalidFormat {
            secret: name.to_string(),
            expected: expected.to_string(),
            got_len: value.len(),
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
            if value.is_empty() || !value.chars().all(|c| c.is_ascii_hexdigit()) {
                bad("hex string")
            } else {
                None
            }
        }
        // Permissive formats: string, pem, and enum (handled separately).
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
        assert!(check_format("X", "redis://localhost:6379", &SecretFormat::Url).is_none());
        assert!(check_format("X", "not-a-url", &SecretFormat::Url).is_some());
        assert!(check_format("X", "", &SecretFormat::Url).is_some());
    }

    #[test]
    fn boolean_format() {
        for v in [
            "true", "false", "1", "0", "yes", "no", "True", "FALSE", "YES",
        ] {
            assert!(
                check_format("X", v, &SecretFormat::Boolean).is_none(),
                "should accept {v}"
            );
        }
        for v in ["maybe", "2", "tru", "", "on", "off"] {
            assert!(
                check_format("X", v, &SecretFormat::Boolean).is_some(),
                "should reject {v}"
            );
        }
    }

    #[test]
    fn integer_format() {
        assert!(check_format("X", "42", &SecretFormat::Integer).is_none());
        assert!(check_format("X", "-1", &SecretFormat::Integer).is_none());
        assert!(check_format("X", "0", &SecretFormat::Integer).is_none());
        assert!(check_format("X", "3.14", &SecretFormat::Integer).is_some());
        assert!(check_format("X", "abc", &SecretFormat::Integer).is_some());
        assert!(check_format("X", "1e5", &SecretFormat::Integer).is_some());
    }

    #[test]
    fn json_format() {
        assert!(check_format("X", r#"{"a":1}"#, &SecretFormat::Json).is_none());
        assert!(check_format("X", "[1,2,3]", &SecretFormat::Json).is_none());
        assert!(check_format("X", "\"s\"", &SecretFormat::Json).is_none());
        assert!(check_format("X", "{bad}", &SecretFormat::Json).is_some());
        assert!(check_format("X", "", &SecretFormat::Json).is_some());
    }

    #[test]
    fn base64_format() {
        assert!(check_format("X", "SGVsbG8gV29ybGQ=", &SecretFormat::Base64).is_none());
        assert!(check_format("X", "!!!notbase64!!!", &SecretFormat::Base64).is_some());
    }

    #[test]
    fn hex_format() {
        assert!(check_format("X", "deadbeef", &SecretFormat::Hex).is_none());
        assert!(check_format("X", "ABCDEF0123", &SecretFormat::Hex).is_none());
        assert!(check_format("X", "xyz", &SecretFormat::Hex).is_some());
        assert!(check_format("X", "", &SecretFormat::Hex).is_some());
    }

    #[test]
    fn string_accepts_all() {
        for v in ["", "hello", "123!@#", "unicode: 日本語"] {
            assert!(check_format("X", v, &SecretFormat::String).is_none());
        }
    }
}
