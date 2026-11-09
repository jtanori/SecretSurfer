//! Heuristic security scanner.
//!
//! Best-effort static checks over the *values that are present* plus the
//! schema metadata. This is intentionally heuristic — it never inspects
//! anything beyond the values handed to it, and findings are advisory
//! (they do not by themselves fail `secretweaver validate`).

use std::collections::HashMap;

use crate::schema::types::SecretWeaverSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecuritySeverity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityCategory {
    WeakSecret,
    DefaultValue,
    ExposedInLogs,
    RotationOverdue,
    InsecurePattern,
    MissingSensitiveFlag,
    HardcodedCredential,
}

#[derive(Debug)]
pub struct SecurityFinding {
    pub severity: SecuritySeverity,
    pub category: SecurityCategory,
    pub secret: String,
    pub message: String,
    pub remediation: String,
}

#[derive(Debug)]
pub struct SecurityReport {
    pub findings: Vec<SecurityFinding>,
    /// 0–100; 100 means no findings.
    pub score: u8,
    pub recommendations: Vec<String>,
}

pub struct SecurityScanner;

impl SecurityScanner {
    pub fn scan(
        schema: &SecretWeaverSchema,
        secrets: &HashMap<String, String>,
        stage: &str,
    ) -> SecurityReport {
        let mut findings = Vec::new();

        for (name, def) in &schema.secrets {
            if let Some(value) = secrets.get(name) {
                if def.sensitive {
                    findings.extend(Self::check_weak_secret(name, value));
                    findings.extend(Self::check_common_patterns(name, value));
                    if Self::looks_like_example(value) {
                        findings.push(SecurityFinding {
                            severity: SecuritySeverity::High,
                            category: SecurityCategory::DefaultValue,
                            secret: name.clone(),
                            message: "Value appears to be an example or placeholder".into(),
                            remediation: "Generate a unique random value (`secretweaver generate`)"
                                .into(),
                        });
                    }
                }

                if stage == "production" {
                    findings.extend(Self::check_production_safety(name, value));
                }
            }

            if def.sensitive && def.min_length.unwrap_or(0) < 16 {
                findings.push(SecurityFinding {
                    severity: SecuritySeverity::Medium,
                    category: SecurityCategory::InsecurePattern,
                    secret: name.clone(),
                    message: "Sensitive secret has no or low minimum length requirement".into(),
                    remediation: "Set min_length to at least 32 for sensitive secrets".into(),
                });
            }
        }

        let score = Self::calculate_score(&findings);
        let recommendations = Self::generate_recommendations(&findings);

        SecurityReport {
            findings,
            score,
            recommendations,
        }
    }

    fn check_weak_secret(name: &str, value: &str) -> Vec<SecurityFinding> {
        let mut findings = Vec::new();

        const WEAK_PATTERNS: [&str; 9] = [
            "password",
            "secret",
            "123456",
            "admin",
            "test",
            "default",
            "changeme",
            "example",
            "placeholder",
        ];

        let value_lower = value.to_lowercase();
        for pattern in WEAK_PATTERNS {
            if value_lower.contains(pattern) {
                findings.push(SecurityFinding {
                    severity: SecuritySeverity::Critical,
                    category: SecurityCategory::WeakSecret,
                    secret: name.to_string(),
                    message: format!("Value contains weak pattern '{pattern}'"),
                    remediation: "Use a cryptographically random value (`secretweaver generate`)"
                        .into(),
                });
                break;
            }
        }

        if value.len() < 16 {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::High,
                category: SecurityCategory::WeakSecret,
                secret: name.to_string(),
                message: format!("Value is only {} characters long", value.len()),
                remediation: "Use at least 32 characters for sensitive secrets".into(),
            });
        }

        findings
    }

    fn check_production_safety(name: &str, value: &str) -> Vec<SecurityFinding> {
        let mut findings = Vec::new();

        if value.starts_with("sk_test_") || value.starts_with("pk_test_") {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::Critical,
                category: SecurityCategory::InsecurePattern,
                secret: name.to_string(),
                message: "Test API key detected in production".into(),
                remediation: "Use live/production credentials for the production stage".into(),
            });
        }

        if value.contains("localhost") || value.contains("127.0.0.1") {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::High,
                category: SecurityCategory::InsecurePattern,
                secret: name.to_string(),
                message: "Localhost reference detected in production".into(),
                remediation: "Use production hostnames/URLs".into(),
            });
        }

        findings
    }

    fn check_common_patterns(name: &str, value: &str) -> Vec<SecurityFinding> {
        let mut findings = Vec::new();

        // JWTs expire — they are a bad fit for stored secrets.
        if value.starts_with("eyJ") && value.matches('.').count() >= 2 {
            findings.push(SecurityFinding {
                severity: SecuritySeverity::High,
                category: SecurityCategory::HardcodedCredential,
                secret: name.to_string(),
                message: "Value looks like a JWT (they expire and leak claims)".into(),
                remediation: "Use a long-lived credential or STS-style short-lived issuance".into(),
            });
        }

        findings
    }

    fn looks_like_example(value: &str) -> bool {
        const MARKERS: [&str; 9] = [
            "xxx",
            "your-",
            "replace-",
            "<",
            "todo",
            "changeme",
            "example.com",
            "sample",
            "dummy",
        ];
        let lower = value.to_lowercase();
        MARKERS.iter().any(|m| lower.contains(*m))
    }

    fn calculate_score(findings: &[SecurityFinding]) -> u8 {
        let mut score: i32 = 100;
        for finding in findings {
            score -= match finding.severity {
                SecuritySeverity::Critical => 25,
                SecuritySeverity::High => 15,
                SecuritySeverity::Medium => 10,
                SecuritySeverity::Low => 5,
                SecuritySeverity::Info => 1,
            };
        }
        score.clamp(0, 100) as u8
    }

    fn generate_recommendations(findings: &[SecurityFinding]) -> Vec<String> {
        let mut recommendations = Vec::new();

        if findings
            .iter()
            .any(|f| f.severity == SecuritySeverity::Critical)
        {
            recommendations
                .push("Critical security findings present — resolve them before deploying.".into());
        }

        let weak = findings
            .iter()
            .filter(|f| f.category == SecurityCategory::WeakSecret)
            .count();
        if weak > 0 {
            recommendations.push(format!(
                "{weak} weak secret(s) detected. Use `secretweaver generate --key <NAME>` to create strong values."
            ));
        }

        if recommendations.is_empty() {
            recommendations.push("No security issues detected by the heuristic scanner.".into());
        }

        recommendations
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn schema() -> SecretWeaverSchema {
        parse_schema(
            r#"
version: "1"
project:
  name: "test"
stages:
  production:
    providers:
      - type: env_file
        path: ".env.production"
secrets:
  API_KEY:
    required: [production]
    min_length: 32
    sensitive: true
  LOG_LEVEL:
    required: [production]
    sensitive: false
"#,
        )
        .unwrap()
    }

    #[test]
    fn weak_short_secret_is_flagged() {
        let secrets = HashMap::from([("API_KEY".to_string(), "abc".to_string())]);
        let report = SecurityScanner::scan(&schema(), &secrets, "production");
        assert!(report
            .findings
            .iter()
            .any(|f| f.category == SecurityCategory::WeakSecret));
        assert!(report.score < 100);
    }

    #[test]
    fn weak_pattern_is_critical() {
        let secrets = HashMap::from([(
            "API_KEY".to_string(),
            "this-contains-password-inside".to_string(),
        )]);
        let report = SecurityScanner::scan(&schema(), &secrets, "production");
        assert!(report
            .findings
            .iter()
            .any(|f| f.severity == SecuritySeverity::Critical));
    }

    #[test]
    fn test_stripe_key_in_production_is_critical() {
        let secrets = HashMap::from([(
            "API_KEY".to_string(),
            "sk_test_4eC39HqLyjWDarjtT1zdp7dc".to_string(),
        )]);
        let report = SecurityScanner::scan(&schema(), &secrets, "production");
        assert!(report
            .findings
            .iter()
            .any(|f| matches!(f.category, SecurityCategory::InsecurePattern)
                && f.severity == SecuritySeverity::Critical));
    }

    #[test]
    fn localhost_in_production_is_high() {
        let secrets = HashMap::from([(
            "API_KEY".to_string(),
            "http://localhost:5432/db-connect".to_string(),
        )]);
        let report = SecurityScanner::scan(&schema(), &secrets, "production");
        // value is 30 chars: not short, not a weak pattern, but localhost.
        assert!(report
            .findings
            .iter()
            .any(|f| f.category == SecurityCategory::InsecurePattern
                && f.message.contains("Localhost")));
    }

    #[test]
    fn example_value_is_flagged() {
        let secrets = HashMap::from([(
            "API_KEY".to_string(),
            "your-api-key-here-xxxxxxxxxxxxxxxxxxxx".to_string(),
        )]);
        let report = SecurityScanner::scan(&schema(), &secrets, "production");
        assert!(report
            .findings
            .iter()
            .any(|f| f.category == SecurityCategory::DefaultValue));
    }

    #[test]
    fn clean_values_score_100() {
        let secrets = HashMap::from([
            (
                "API_KEY".to_string(),
                "kX9mQ2vL8nR4wF6jH1pT3yB7cA0eI5sD9gK2mN4qR6tU8xW1zJ3vP7bY5".to_string(),
            ),
            ("LOG_LEVEL".to_string(), "info".to_string()),
        ]);
        let report = SecurityScanner::scan(&schema(), &secrets, "production");
        assert!(
            report.findings.is_empty(),
            "unexpected findings: {:?}",
            report.findings
        );
        assert_eq!(report.score, 100);
    }
}
