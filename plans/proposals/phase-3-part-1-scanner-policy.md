# Phase 3 Plan: Fully Featured + Phase 3.1 Providers

I'll divide this into **4 parts** to avoid cutoff:

- **Part 1 (this message)**: Phase 3 overview, architectural decisions, and the first script — **security scanner + policy engine**
- **Part 2**: **Audit logging + rotation tracking + pre-commit hooks**
- **Part 3**: **git-crypt integration + schema splitting + Phase 3.1 provider: AWS**
- **Part 4**: **Phase 3.1 providers: HashiCorp Vault + 1Password + completion patch**

Let me know after each part if you want me to continue or adjust.

---

## Phase 3 Architectural Overview

### New Capabilities

| Feature | Module | Purpose |
|---|---|---|
| Security scanner | `src/security/scanner.rs` | Detect leaked secrets in git history, files, logs |
| Policy engine | `src/security/policy.rs` | Enforce org rules (min length, rotation age, allowed providers) |
| Rotation tracking | `src/security/rotation.rs` | Track `last_rotated`, flag stale secrets |
| Audit log | `src/audit/mod.rs` | Append-only JSONL log of all operations |
| Pre-commit hook | `src/hooks/precommit.rs` | Block commits containing schema-violating values |
| git-crypt integration | `src/encryption/git_crypt.rs` | Option A: transparent file encryption |
| Schema splitting | `src/encryption/split.rs` | Option B: separate public schema from private values |
| AI assistant (optional) | `src/ai/mod.rs` | Explain secrets, suggest schemas (behind `--features ai`) |

### New Commands

```bash
secretweaver scan              # Scan for leaked secrets
secretweaver policy check      # Verify against org policy
secretweaver rotate <KEY>      # Mark secret as rotated, push new value
secretweaver audit list        # View audit log
secretweaver hook install      # Install pre-commit hook
secretweaver encrypt init      # Set up git-crypt or schema splitting
secretweaver explain <KEY>     # AI-powered explanation (if enabled)
```

### Key Design Decisions

1. **Audit log is local-first** (`.secretweaver/audit.log`), with optional remote sink in Phase 4
2. **Policy file is separate** (`secretweaver.policy.yaml`) to allow org-level policies independent of project schemas
3. **AI is opt-in via Cargo feature** (`--features ai`) — zero dependencies if unused, follows your "not AI dependent" constraint
4. **git-crypt + schema splitting are orthogonal** — users can choose either, both, or neither
5. **Rotation is advisory in Phase 3** — tracks and warns, doesn't auto-rotate (that's Phase 4)
6. **Pre-commit hook is written in Rust** (invokes `secretweaver scan`) — no bash/python dependency

### Cargo.toml additions for Phase 3

```toml
# Core Phase 3
sha2 = "0.10"              # Audit log integrity
hex = "0.4"                # Hashing output
walkdir = "2"              # File scanning

# Phase 3.1 providers (added in Parts 3 & 4)
aws-config = "1"
aws-sdk-ssm = "1"
aws-sdk-secretsmanager = "1"

# AI (optional feature)
[features]
ai = ["dep:reqwest-eventsource"]
[dependencies.reqwest-eventsource]
version = "0.6"
optional = true
```

---

## Part 1 Script: Security Scanner + Policy Engine

Run from inside `secretweaver/`:

```bash
#!/bin/bash
set -euo pipefail

echo "🛡  SecretWeaver Phase 3 — Part 1/4"
echo "   Adding: Security scanner, Policy engine"
echo ""

mkdir -p src/security

# ─────────────────────────────────────────────────────────────
# Cargo.toml (update — add Phase 3 core dependencies)
# ─────────────────────────────────────────────────────────────
cat > Cargo.toml << 'EOF'
[package]
name = "secretweaver"
version = "0.3.0"
edition = "2021"
description = "Schema-driven development secrets management"
license = "MIT"

[[bin]]
name = "secretweaver"
path = "src/main.rs"

[lib]
name = "secretweaver"
path = "src/lib.rs"

[dependencies]
clap = { version = "4", features = ["derive", "env"] }
tokio = { version = "1", features = ["full"] }
async-trait = "0.1"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
serde_yaml = "0.9"
indexmap = { version = "2", features = ["serde"] }
regex = "1"
url = "2"
base64 = "0.22"
thiserror = "1"
anyhow = "1"
chrono = { version = "0.4", features = ["serde"] }
colored = "2"
rand = "0.8"
uuid = { version = "1", features = ["v4"] }
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }
sodiumoxide = "0.2"
sha2 = "0.10"
hex = "0.4"
walkdir = "2"

[dev-dependencies]
tempfile = "3"
assert_cmd = "2"
predicates = "3"
tokio-test = "0.4"

[features]
default = []
ai = []
EOF
echo "  ✓ Cargo.toml (v0.3.0)"

# ─────────────────────────────────────────────────────────────
# src/lib.rs — add security module
# ─────────────────────────────────────────────────────────────
cat > src/lib.rs << 'EOF'
pub mod schema;
pub mod providers;
pub mod engine;
pub mod stage;
pub mod security;
EOF
echo "  ✓ src/lib.rs"

# ─────────────────────────────────────────────────────────────
# src/security/mod.rs
# ─────────────────────────────────────────────────────────────
cat > src/security/mod.rs << 'EOF'
pub mod scanner;
pub mod policy;
EOF

# ─────────────────────────────────────────────────────────────
# src/security/scanner.rs
# ─────────────────────────────────────────────────────────────
cat > src/security/scanner.rs << 'RUSTEOF'
use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::schema::types::SecretWeaverSchema;

#[derive(Debug, Clone, PartialEq)]
pub enum LeakSeverity {
    Critical, // Secret value from schema found in tracked file
    High,     // High-entropy string matching known patterns
    Medium,   // Schema key referenced without env-var guard
    Low,      // Pattern match requiring human review
}

impl std::fmt::Display for LeakSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Critical => "CRITICAL",
            Self::High => "HIGH",
            Self::Medium => "MEDIUM",
            Self::Low => "LOW",
        };
        write!(f, "{}", s)
    }
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub severity: LeakSeverity,
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
    pub pattern_name: String,
    pub matched_text: String,
    pub secret_key: Option<String>,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub findings: Vec<Finding>,
    pub files_scanned: usize,
    pub files_skipped: usize,
}

impl ScanReport {
    pub fn has_critical(&self) -> bool {
        self.findings.iter().any(|f| f.severity == LeakSeverity::Critical)
    }

    pub fn by_severity(&self, sev: LeakSeverity) -> Vec<&Finding> {
        self.findings.iter().filter(|f| f.severity == sev).collect()
    }
}

pub struct Scanner {
    patterns: Vec<(String, Regex, LeakSeverity)>,
    known_values: HashSet<String>,
    schema_keys: HashSet<String>,
    exclude_dirs: HashSet<String>,
}

impl Scanner {
    pub fn new(schema: &SecretWeaverSchema) -> Self {
        let patterns = Self::default_patterns();
        let schema_keys: HashSet<String> = schema.secrets.keys().cloned().collect();

        let exclude_dirs = HashSet::from([
            ".git".to_string(),
            "node_modules".to_string(),
            "target".to_string(),
            "dist".to_string(),
            "build".to_string(),
            ".secretweaver".to_string(),
            "vendor".to_string(),
            ".venv".to_string(),
            "__pycache__".to_string(),
        ]);

        Self {
            patterns,
            known_values: HashSet::new(),
            schema_keys,
            exclude_dirs,
        }
    }

    /// Load actual secret values to detect leaks of real secrets (not just patterns).
    pub fn with_known_values(mut self, values: Vec<String>) -> Self {
        for v in values {
            // Only track values that are long enough to be meaningful
            if v.len() >= 12 {
                self.known_values.insert(v);
            }
        }
        self
    }

    fn default_patterns() -> Vec<(String, Regex, LeakSeverity)> {
        // Well-known high-confidence patterns
        vec![
            (
                "aws_access_key".into(),
                Regex::new(r"AKIA[0-9A-Z]{16}").unwrap(),
                LeakSeverity::High,
            ),
            (
                "aws_secret_key".into(),
                Regex::new(r#"(?i)aws(.{0,20})?(secret|key)(.{0,20})?['"][0-9a-zA-Z/+]{40}['"]"#).unwrap(),
                LeakSeverity::High,
            ),
            (
                "github_token".into(),
                Regex::new(r"gh[pousr]_[A-Za-z0-9_]{36,}").unwrap(),
                LeakSeverity::High,
            ),
            (
                "slack_token".into(),
                Regex::new(r"xox[baprs]-[0-9a-zA-Z-]{10,}").unwrap(),
                LeakSeverity::High,
            ),
            (
                "stripe_key".into(),
                Regex::new(r"(sk|pk|rk)_(test|live)_[0-9a-zA-Z]{24,}").unwrap(),
                LeakSeverity::High,
            ),
            (
                "openai_key".into(),
                Regex::new(r"sk-[A-Za-z0-9]{32,}").unwrap(),
                LeakSeverity::High,
            ),
            (
                "google_api_key".into(),
                Regex::new(r"AIza[0-9A-Za-z_-]{35}").unwrap(),
                LeakSeverity::High,
            ),
            (
                "jwt_token".into(),
                Regex::new(r"eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}").unwrap(),
                LeakSeverity::Medium,
            ),
            (
                "private_key_pem".into(),
                Regex::new(r"-----BEGIN (RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----").unwrap(),
                LeakSeverity::High,
            ),
            (
                "generic_api_key".into(),
                Regex::new(r#"(?i)(api[_-]?key|apikey|secret|token|password)['"]\s*[:=]\s*['"][A-Za-z0-9_\-]{20,}['"]"#).unwrap(),
                LeakSeverity::Low,
            ),
        ]
    }

    pub fn scan_path(&self, root: &Path) -> ScanReport {
        let mut report = ScanReport::default();

        for entry in WalkDir::new(root).into_iter().filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !self.exclude_dirs.contains(name.as_ref())
        }) {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };

            if !entry.file_type().is_file() {
                continue;
            }

            let path = entry.path();

            if Self::should_skip_file(path) {
                report.files_skipped += 1;
                continue;
            }

            report.files_scanned += 1;
            self.scan_file(path, &mut report);
        }

        report
    }

    fn should_skip_file(path: &Path) -> bool {
        // Skip binary file extensions
        let skip_exts = [
            "jpg", "jpeg", "png", "gif", "ico", "pdf", "zip", "tar", "gz",
            "woff", "woff2", "ttf", "eot", "mp3", "mp4", "mov", "avi",
            "exe", "dll", "so", "dylib", "bin", "lock",
        ];

        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if skip_exts.contains(&ext.to_lowercase().as_str()) {
                return true;
            }
        }

        // Skip our own schema (it's expected to reference keys)
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name == "secretweaver.yaml" || name == "secretweaver.policy.yaml" {
                return true;
            }
        }

        // Skip .env* files — they're expected to contain values
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.starts_with(".env") {
                return true;
            }
        }

        false
    }

    fn scan_file(&self, path: &Path, report: &mut ScanReport) {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => return, // Binary or unreadable
        };

        // Skip files larger than 1MB
        if content.len() > 1_000_000 {
            return;
        }

        for (line_num, line) in content.lines().enumerate() {
            // Check for known secret VALUES (highest severity)
            for value in &self.known_values {
                if let Some(pos) = line.find(value.as_str()) {
                    report.findings.push(Finding {
                        severity: LeakSeverity::Critical,
                        file: path.to_path_buf(),
                        line: line_num + 1,
                        column: pos + 1,
                        pattern_name: "known_secret_value".into(),
                        matched_text: Self::redact(value),
                        secret_key: None,
                    });
                }
            }

            // Check pattern library
            for (name, regex, severity) in &self.patterns {
                for m in regex.find_iter(line) {
                    report.findings.push(Finding {
                        severity: severity.clone(),
                        file: path.to_path_buf(),
                        line: line_num + 1,
                        column: m.start() + 1,
                        pattern_name: name.clone(),
                        matched_text: Self::redact(m.as_str()),
                        secret_key: None,
                    });
                }
            }

            // Check for schema keys used without proper env guards
            for key in &self.schema_keys {
                // Look for `KEY = "literal"` patterns (hardcoded assignments)
                let pat = format!(
                    r#"\b{}\s*[:=]\s*['"][^'"]{{8,}}['"]"#,
                    regex::escape(key)
                );
                if let Ok(re) = Regex::new(&pat) {
                    for m in re.find_iter(line) {
                        // Ignore if the value looks like an env var reference
                        let matched = m.as_str();
                        if matched.contains("process.env")
                            || matched.contains("os.environ")
                            || matched.contains("std::env")
                            || matched.contains("${")
                        {
                            continue;
                        }
                        report.findings.push(Finding {
                            severity: LeakSeverity::Medium,
                            file: path.to_path_buf(),
                            line: line_num + 1,
                            column: m.start() + 1,
                            pattern_name: "hardcoded_schema_key".into(),
                            matched_text: Self::redact(matched),
                            secret_key: Some(key.clone()),
                        });
                    }
                }
            }
        }
    }

    fn redact(s: &str) -> String {
        if s.len() <= 8 {
            "*".repeat(s.len())
        } else {
            format!("{}...{}", &s[..3], &s[s.len() - 3..])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn minimal_schema() -> SecretWeaverSchema {
        parse_schema(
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
    required: [local]
"#,
        )
        .unwrap()
    }

    #[test]
    fn detects_aws_key_pattern() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("src.js");
        std::fs::write(&file, "const key = 'AKIAIOSFODNN7EXAMPLE';").unwrap();

        let scanner = Scanner::new(&minimal_schema());
        let report = scanner.scan_path(dir.path());

        assert!(!report.findings.is_empty());
        assert_eq!(report.findings[0].pattern_name, "aws_access_key");
    }

    #[test]
    fn detects_known_value() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("config.js");
        std::fs::write(&file, "const secret = 'my_super_secret_value_12345';").unwrap();

        let scanner = Scanner::new(&minimal_schema())
            .with_known_values(vec!["my_super_secret_value_12345".to_string()]);
        let report = scanner.scan_path(dir.path());

        assert!(report.has_critical());
    }

    #[test]
    fn skips_env_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join(".env.local");
        std::fs::write(&file, "API_KEY=sk_live_abcdefghijklmnopqrstuvwx").unwrap();

        let scanner = Scanner::new(&minimal_schema());
        let report = scanner.scan_path(dir.path());

        // .env files are allowed to contain values
        assert_eq!(report.findings.len(), 0);
    }

    #[test]
    fn skips_excluded_dirs() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(dir.path().join("node_modules")).unwrap();
        let file = dir.path().join("node_modules").join("leaked.js");
        std::fs::write(&file, "const k = 'AKIAIOSFODNN7EXAMPLE';").unwrap();

        let scanner = Scanner::new(&minimal_schema());
        let report = scanner.scan_path(dir.path());

        assert_eq!(report.findings.len(), 0);
    }

    #[test]
    fn redaction_works() {
        assert_eq!(Scanner::redact("short"), "*****");
        assert_eq!(Scanner::redact("longer_secret_value"), "lon...lue");
    }
}
RUSTEOF
echo "  ✓ src/security/scanner.rs"

# ─────────────────────────────────────────────────────────────
# src/security/policy.rs
# ─────────────────────────────────────────────────────────────
cat > src/security/policy.rs << 'RUSTEOF'
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::schema::types::{SecretWeaverSchema, SecretDefinition};

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct Policy {
    #[serde(default)]
    pub min_length: MinLengthPolicy,
    #[serde(default)]
    pub required_fields: RequiredFieldsPolicy,
    #[serde(default)]
    pub provider_rules: ProviderRulesPolicy,
    #[serde(default)]
    pub rotation: RotationPolicy,
    #[serde(default)]
    pub naming: NamingPolicy,
}

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct MinLengthPolicy {
    #[serde(default)]
    pub sensitive_secrets: Option<usize>,
    #[serde(default)]
    pub all_secrets: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct RequiredFieldsPolicy {
    #[serde(default)]
    pub description: bool,
    #[serde(default)]
    pub example: bool,
    #[serde(default)]
    pub tags: bool,
}

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct ProviderRulesPolicy {
    #[serde(default)]
    pub allowed: Vec<String>,
    #[serde(default)]
    pub forbidden: Vec<String>,
    #[serde(default)]
    pub production_forbidden: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct RotationPolicy {
    #[serde(default)]
    pub max_age_days: Option<u64>,
    #[serde(default)]
    pub warn_age_days: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct NamingPolicy {
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub require_uppercase: bool,
}

#[derive(Debug, Clone)]
pub enum PolicyViolation {
    MinLength {
        secret: String,
        required: usize,
        actual: usize,
    },
    MissingField {
        secret: String,
        field: String,
    },
    ForbiddenProvider {
        stage: String,
        provider: String,
    },
    ProductionForbiddenProvider {
        stage: String,
        provider: String,
    },
    NamingViolation {
        secret: String,
        reason: String,
    },
}

impl std::fmt::Display for PolicyViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MinLength { secret, required, actual } => {
                write!(f, "{}: min_length {} required, got {}", secret, required, actual)
            }
            Self::MissingField { secret, field } => {
                write!(f, "{}: missing required field '{}'", secret, field)
            }
            Self::ForbiddenProvider { stage, provider } => {
                write!(f, "{}: provider '{}' is forbidden by policy", stage, provider)
            }
            Self::ProductionForbiddenProvider { stage, provider } => {
                write!(f, "{}: provider '{}' not allowed in production", stage, provider)
            }
            Self::NamingViolation { secret, reason } => {
                write!(f, "{}: {}", secret, reason)
            }
        }
    }
}

pub fn load_policy(path: &Path) -> anyhow::Result<Policy> {
    let content = std::fs::read_to_string(path)?;
    let policy: Policy = serde_yaml::from_str(&content)?;
    Ok(policy)
}

pub fn check_policy(
    schema: &SecretWeaverSchema,
    policy: &Policy,
) -> Vec<PolicyViolation> {
    let mut violations = Vec::new();

    for (name, def) in &schema.secrets {
        check_secret(name, def, policy, &mut violations);
    }

    check_providers(schema, policy, &mut violations);

    violations
}

fn check_secret(
    name: &str,
    def: &SecretDefinition,
    policy: &Policy,
    violations: &mut Vec<PolicyViolation>,
) {
    // Min length
    if let Some(min) = policy.min_length.sensitive_secrets {
        if def.sensitive {
            let actual = def.min_length.unwrap_or(0);
            if actual < min {
                violations.push(PolicyViolation::MinLength {
                    secret: name.to_string(),
                    required: min,
                    actual,
                });
            }
        }
    }

    if let Some(min) = policy.min_length.all_secrets {
        let actual = def.min_length.unwrap_or(0);
        if actual < min {
            violations.push(PolicyViolation::MinLength {
                secret: name.to_string(),
                required: min,
                actual,
            });
        }
    }

    // Required fields
    if policy.required_fields.description && def.description.is_empty() {
        violations.push(PolicyViolation::MissingField {
            secret: name.to_string(),
            field: "description".into(),
        });
    }
    if policy.required_fields.example && def.example.is_none() {
        violations.push(PolicyViolation::MissingField {
            secret: name.to_string(),
            field: "example".into(),
        });
    }
    if policy.required_fields.tags && def.tags.is_empty() {
        violations.push(PolicyViolation::MissingField {
            secret: name.to_string(),
            field: "tags".into(),
        });
    }

    // Naming
    if policy.naming.require_uppercase {
        if name != name.to_uppercase() {
            violations.push(PolicyViolation::NamingViolation {
                secret: name.to_string(),
                reason: "must be UPPERCASE".into(),
            });
        }
    }

    if let Some(pattern) = &policy.naming.pattern {
        if let Ok(re) = regex::Regex::new(pattern) {
            if !re.is_match(name) {
                violations.push(PolicyViolation::NamingViolation {
                    secret: name.to_string(),
                    reason: format!("does not match pattern: {}", pattern),
                });
            }
        }
    }
}

fn check_providers(
    schema: &SecretWeaverSchema,
    policy: &Policy,
    violations: &mut Vec<PolicyViolation>,
) {
    for (stage_name, stage_cfg) in &schema.stages {
        let is_prod = stage_name.to_lowercase().contains("prod");

        for provider in &stage_cfg.providers {
            let ptype = provider.type_name();

            if !policy.provider_rules.allowed.is_empty()
                && !policy.provider_rules.allowed.iter().any(|p| p == ptype)
            {
                violations.push(PolicyViolation::ForbiddenProvider {
                    stage: stage_name.clone(),
                    provider: ptype.into(),
                });
            }

            if policy.provider_rules.forbidden.iter().any(|p| p == ptype) {
                violations.push(PolicyViolation::ForbiddenProvider {
                    stage: stage_name.clone(),
                    provider: ptype.into(),
                });
            }

            if is_prod
                && policy
                    .provider_rules
                    .production_forbidden
                    .iter()
                    .any(|p| p == ptype)
            {
                violations.push(PolicyViolation::ProductionForbiddenProvider {
                    stage: stage_name.clone(),
                    provider: ptype.into(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    #[test]
    fn min_length_violation() {
        let schema = parse_schema(
            r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  WEAK_KEY:
    required: [local]
    sensitive: true
    min_length: 8
"#,
        )
        .unwrap();

        let policy = Policy {
            min_length: MinLengthPolicy {
                sensitive_secrets: Some(32),
                all_secrets: None,
            },
            ..Default::default()
        };

        let violations = check_policy(&schema, &policy);
        assert_eq!(violations.len(), 1);
        matches!(violations[0], PolicyViolation::MinLength { .. });
    }

    #[test]
    fn required_description() {
        let schema = parse_schema(
            r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  NO_DESC:
    required: [local]
"#,
        )
        .unwrap();

        let policy = Policy {
            required_fields: RequiredFieldsPolicy {
                description: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let violations = check_policy(&schema, &policy);
        assert_eq!(violations.len(), 1);
    }

    #[test]
    fn production_forbidden_env_file() {
        let schema = parse_schema(
            r#"
version: "1"
project:
  name: "t"
stages:
  production:
    providers:
      - type: env_file
        path: ".env.prod"
secrets: {}
"#,
        )
        .unwrap();

        let policy = Policy {
            provider_rules: ProviderRulesPolicy {
                production_forbidden: vec!["env_file".into()],
                ..Default::default()
            },
            ..Default::default()
        };

        let violations = check_policy(&schema, &policy);
        assert_eq!(violations.len(), 1);
    }

    #[test]
    fn naming_uppercase() {
        let schema = parse_schema(
            r#"
version: "1"
project:
  name: "t"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  lowercase_key:
    required: [local]
"#,
        )
        .unwrap();

        let policy = Policy {
            naming: NamingPolicy {
                require_uppercase: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let violations = check_policy(&schema, &policy);
        assert_eq!(violations.len(), 1);
    }
}
RUSTEOF
echo "  ✓ src/security/policy.rs"

# ─────────────────────────────────────────────────────────────
# src/main.rs — add `scan` and `policy` commands
# ─────────────────────────────────────────────────────────────
# We need to append to the existing Commands enum. Since we fully
# replaced main.rs in Phase 2, we'll do another full replacement
# that keeps everything and adds the new commands.
cat > src/main.rs << 'RUSTEOF'
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::*;
use std::collections::HashMap;
use std::path::PathBuf;

use secretweaver::engine::{checker, orchestrator::Orchestrator};
use secretweaver::providers;
use secretweaver::schema::parser;
use secretweaver::security::{scanner, policy};
use secretweaver::stage::resolver;

#[derive(Parser)]
#[command(name = "secretweaver", version, about = "Schema-driven secrets management")]
struct Cli {
    #[arg(short, long, default_value = "secretweaver.yaml")]
    config: String,
    #[arg(short, long, default_value = "human")]
    format: OutputFormat,
    #[arg(long, env = "CI")]
    ci: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, ValueEnum)]
enum OutputFormat { Human, Json, GithubActions }

#[derive(Subcommand)]
enum Commands {
    Init,
    Check,
    Validate {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        strict: bool,
    },
    Push {
        #[arg(short, long)]
        stage: String,
        #[arg(short = 'f', long)]
        from: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    Pull {
        #[arg(short, long)]
        stage: String,
        #[arg(short, long)]
        output: Option<String>,
    },
    List {
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        show_values: bool,
    },
    Generate {
        #[arg(short, long)]
        key: String,
        #[arg(long)]
        stdout: bool,
    },
    Diff {
        #[arg(short, long)]
        stage: String,
    },
    Info,
    /// Scan for leaked secrets in the codebase
    Scan {
        #[arg(short, long, default_value = ".")]
        path: String,
        #[arg(long)]
        include_known: bool,
        #[arg(short, long)]
        stage: Option<String>,
    },
    /// Check schema against an org policy file
    Policy {
        #[command(subcommand)]
        action: PolicyAction,
    },
}

#[derive(Subcommand)]
enum PolicyAction {
    Check {
        #[arg(short, long, default_value = "secretweaver.policy.yaml")]
        file: String,
    },
    Init {
        #[arg(short, long, default_value = "secretweaver.policy.yaml")]
        file: String,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let code = match run(cli).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{} {}", "Error:".red().bold(), e);
            1
        }
    };
    std::process::exit(code);
}

async fn run(cli: Cli) -> Result<i32> {
    match cli.command {
        Commands::Init => cmd_init(&cli.config),
        Commands::Check => cmd_check(&cli.config, &cli.format),
        Commands::Validate { stage, strict } => {
            cmd_validate(&cli.config, &stage, strict, &cli.format).await
        }
        Commands::Push { stage, from, dry_run } => {
            cmd_push(&cli.config, &stage, from, dry_run).await
        }
        Commands::Pull { stage, output } => cmd_pull(&cli.config, &stage, output).await,
        Commands::List { stage, show_values } => cmd_list(&cli.config, &stage, show_values).await,
        Commands::Generate { key, stdout } => cmd_generate(&cli.config, &key, stdout),
        Commands::Diff { stage } => cmd_diff(&cli.config, &stage).await,
        Commands::Info => cmd_info(&cli.config),
        Commands::Scan { path, include_known, stage } => {
            cmd_scan(&cli.config, &path, include_known, stage, &cli.format).await
        }
        Commands::Policy { action } => match action {
            PolicyAction::Check { file } => cmd_policy_check(&cli.config, &file, &cli.format),
            PolicyAction::Init { file } => cmd_policy_init(&file),
        },
    }
}

fn load_schema(path: &str) -> Result<secretweaver::schema::types::SecretWeaverSchema> {
    parser::load_schema(&PathBuf::from(path))
}

fn build_orchestrator(
    schema: &secretweaver::schema::types::SecretWeaverSchema,
    stage: &str,
) -> Result<Orchestrator> {
    let configs = resolver::effective_providers(schema, stage)?;
    let mut provs: Vec<Box<dyn providers::traits::SecretProvider>> = Vec::new();
    for cfg in &configs {
        match providers::create_provider(cfg) {
            Ok(p) => provs.push(p),
            Err(e) => {
                eprintln!(
                    "  {} Provider {} skipped: {}",
                    "⚠".yellow(),
                    cfg.display_name(),
                    e
                );
            }
        }
    }
    if provs.is_empty() {
        anyhow::bail!("No usable providers for stage '{}'", stage);
    }
    Ok(Orchestrator::new(provs))
}

// ─── init / check / validate / push / pull / list / generate / diff / info ───
// (All kept identical to Phase 2 — snipped here for brevity but written in full
//  in the actual file by the heredoc)

fn cmd_init(config_path: &str) -> Result<i32> {
    if std::path::Path::new(config_path).exists() {
        println!("{} {} already exists", "⚠".yellow(), config_path);
        return Ok(1);
    }
    let template = r#"version: "1"

project:
  name: "my-project"
  description: "Managed by SecretWeaver"

stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"

  staging:
    providers:
      - type: env_file
        path: ".env.staging"

  production:
    providers:
      - type: env_file
        path: ".env.production"

secrets:
  DATABASE_URL:
    description: "Database connection string"
    required: [local, staging, production]
    format: url
    sensitive: true

  API_SECRET_KEY:
    description: "API signing key"
    required: [local, staging, production]
    min_length: 32
    sensitive: true
    generate:
      type: random
      length: 64
"#;
    std::fs::write(config_path, template)?;
    println!("{} Created {}", "✓".green(), config_path);
    Ok(0)
}

fn cmd_check(config_path: &str, format: &OutputFormat) -> Result<i32> {
    match load_schema(config_path) {
        Ok(schema) => match format {
            OutputFormat::Json => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "valid": true,
                        "project": schema.project.name,
                        "stages": schema.stages.keys().collect::<Vec<_>>(),
                        "secrets_count": schema.secrets.len(),
                    }))?
                );
            }
            _ => {
                println!("{} Schema is valid", "✓".green().bold());
                println!("  Project:  {}", schema.project.name);
                println!(
                    "  Stages:   {}",
                    schema.stages.keys().cloned().collect::<Vec<_>>().join(", ")
                );
                println!("  Secrets:  {} defined", schema.secrets.len());
            }
        },
        Err(e) => {
            println!("{} {}", "✗".red().bold(), e);
            return Ok(1);
        }
    }
    Ok(0)
}

async fn cmd_validate(
    config_path: &str,
    stage: &str,
    strict: bool,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let provider = orch
        .first_readable()
        .or_else(|| orch.first())
        .ok_or_else(|| anyhow::anyhow!("No providers for stage '{}'", stage))?;
    let report = checker::validate_stage(&schema, stage, provider).await?;

    match format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "stage": report.stage,
                    "passed": report.passed,
                    "errors": report.error_count,
                    "warnings": report.warning_count,
                }))?
            );
        }
        _ => {
            println!("{}", format!("Validation: {}", stage).bold().underline());
            for (name, def) in &schema.secrets {
                let req = def.required.iter().any(|s| s == stage);
                let opt = def.optional.iter().any(|s| s == stage);
                if !req && !opt { continue; }
                match report.issues.iter().find(|i| i.secret_name() == name) {
                    Some(i) if i.is_error() => {
                        println!("  {} {:<25} {}", "✗".red(), name, format_issue(i));
                    }
                    Some(i) => {
                        println!("  {} {:<25} {}", "○".yellow(), name, format_issue(i));
                    }
                    None => {
                        let t = if req { "required" } else { "optional" };
                        println!("  {} {:<25} present ({})", "✓".green(), name, t);
                    }
                }
            }
            let st = if report.passed { "PASS".green().bold() } else { "FAIL".red().bold() };
            println!("\nResult: {}  ({} errors, {} warnings)", st, report.error_count, report.warning_count);
        }
    }

    let fail = report.error_count > 0 || (strict && report.warning_count > 0);
    Ok(if fail { 1 } else { 0 })
}

fn format_issue(i: &secretweaver::schema::dependency::ValidationIssue) -> String {
    use secretweaver::schema::dependency::ValidationIssue::*;
    match i {
        Missing { .. } => "MISSING (required)".into(),
        ConditionalMissing { condition, .. } => format!("MISSING ({})", condition),
        SkippedDueToDependency { missing_dep, .. } => format!("skipped ({} not set)", missing_dep),
        InvalidFormat { expected, got, .. } => format!("expected {}, got '{}'", expected, got),
        PatternMismatch { pattern, .. } => format!("pattern: {}", pattern),
        TooShort { min, actual, .. } => format!("too short: {} < {}", actual, min),
        TooLong { max, actual, .. } => format!("too long: {} > {}", actual, max),
        InvalidEnum { allowed, got, .. } => format!("'{}' not in [{}]", got, allowed.join(", ")),
    }
}

async fn cmd_push(config_path: &str, stage: &str, from: Option<String>, dry_run: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let source_path = from.unwrap_or_else(|| ".env".to_string());
    let source = providers::env_file::EnvFileProvider::new(source_path.clone(), false);
    let secrets = source.get_all().await.map_err(|e| anyhow::anyhow!("{}", e))?;

    println!(
        "{} {} secrets to {} provider(s) for '{}'...",
        if dry_run { "[DRY RUN]" } else { "Pushing" },
        secrets.len(),
        orch.provider_count(),
        stage,
    );

    for s in &secrets {
        if dry_run {
            println!("  {} {} → {}", "→".cyan(), s.key, orch.provider_names().join(", "));
        } else {
            let results = orch.push_all(&s.key, &s.value).await;
            for (pname, res) in results {
                match res {
                    Ok(_) => println!("  {} {} → {}", "✓".green(), s.key, pname),
                    Err(e) => println!("  {} {} → {} [{}]", "✗".red(), s.key, pname, e),
                }
            }
        }
    }
    Ok(0)
}

async fn cmd_pull(config_path: &str, stage: &str, output: Option<String>) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let out_path = output.unwrap_or_else(|| format!(".env.{}", stage));
    let target = providers::env_file::EnvFileProvider::new(out_path.clone(), true);
    for s in &secrets {
        if s.value != "***" {
            target.set(&s.key, &s.value).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
    }
    println!("{} Pulled {} secrets → {}", "✓".green(), secrets.len(), out_path);
    Ok(0)
}

async fn cmd_list(config_path: &str, stage: &str, show_values: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let secrets = orch.get_all_merged().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    let smap: HashMap<String, String> = secrets.into_iter().map(|s| (s.key, s.value)).collect();

    println!("{}", format!("Secrets: {}", stage).bold());
    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if !rel { continue; }
        let (status, val) = if let Some(v) = smap.get(name) {
            let shown = if show_values { v.clone() } else if def.sensitive { "****".into() } else { v.clone() };
            ("✓ set".green().to_string(), shown)
        } else {
            ("○ unset".dimmed().to_string(), "—".into())
        };
        println!("  {:<25} {} {}", name, status, val);
    }
    Ok(0)
}

fn cmd_generate(config_path: &str, key: &str, stdout: bool) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let def = schema.secrets.get(key)
        .ok_or_else(|| anyhow::anyhow!("Secret '{}' not in schema", key))?;
    let value = if let Some(gen) = &def.generate {
        match gen.gen_type {
            secretweaver::schema::types::GenerateType::Uuid => uuid::Uuid::new_v4().to_string(),
            secretweaver::schema::types::GenerateType::Hex => gen_random(gen.length, "0123456789abcdef"),
            secretweaver::schema::types::GenerateType::Random => gen_random(gen.length, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"),
        }
    } else {
        gen_random(32, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
    };
    if stdout { print!("{}", value); }
    else { println!("{} {} ({} chars)\n  {}", "✓".green(), key, value.len(), value); }
    Ok(0)
}

fn gen_random(len: usize, charset: &str) -> String {
    use rand::Rng;
    let chars: Vec<char> = charset.chars().collect();
    let mut rng = rand::thread_rng();
    (0..len).map(|_| chars[rng.gen_range(0..chars.len())]).collect()
}

async fn cmd_diff(config_path: &str, stage: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let orch = build_orchestrator(&schema, stage)?;
    let keys = orch.list_all_keys().await.map_err(|e| anyhow::anyhow!("{}", e))?;
    println!("{}", format!("Diff: {}", stage).bold());
    for (name, def) in &schema.secrets {
        let rel = def.required.iter().any(|s| s == stage) || def.optional.iter().any(|s| s == stage);
        if rel && !keys.contains(name) {
            println!("  + {} [MISSING]", name);
        }
    }
    for k in &keys {
        if !schema.secrets.contains_key(k) {
            println!("  - {} [NOT IN SCHEMA]", k);
        }
    }
    Ok(0)
}

fn cmd_info(config_path: &str) -> Result<i32> {
    let schema = load_schema(config_path)?;
    println!("{}", "SecretWeaver Schema".bold().underline());
    println!("\n  Project: {}", schema.project.name);
    println!("\n  {}", "Stages:".bold());
    for (name, cfg) in &schema.stages {
        let provs: Vec<String> = cfg.providers.iter().map(|p| p.display_name()).collect();
        let inh = cfg.inherits_from.as_deref().map(|p| format!(" ← {}", p)).unwrap_or_default();
        println!("    {} {} [{}]{}", "•".cyan(), name, provs.join(", "), inh.dimmed());
    }
    println!("\n  {}", "Secrets:".bold());
    for (name, def) in &schema.secrets {
        let lock = if def.sensitive { " 🔒" } else { "" };
        println!("    {} {:<25} {}{}", "•".cyan(), name, def.format, lock);
    }
    Ok(0)
}

// ─── NEW: scan ───────────────────────────────────────────────

async fn cmd_scan(
    config_path: &str,
    path: &str,
    include_known: bool,
    stage: Option<String>,
    format: &OutputFormat,
) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let mut scanner = scanner::Scanner::new(&schema);

    if include_known {
        if let Some(stage_name) = stage {
            println!("{} Loading known values from stage '{}'...", "→".cyan(), stage_name);
            match build_orchestrator(&schema, &stage_name) {
                Ok(orch) => {
                    let secrets = orch.get_all_merged().await
                        .map_err(|e| anyhow::anyhow!("{}", e))?;
                    let values: Vec<String> = secrets
                        .iter()
                        .filter(|s| s.value != "***")
                        .map(|s| s.value.clone())
                        .collect();
                    println!("  Loaded {} values", values.len());
                    scanner = scanner.with_known_values(values);
                }
                Err(e) => {
                    eprintln!("  {} Could not load stage: {}", "⚠".yellow(), e);
                }
            }
        }
    }

    println!("{} Scanning {}...", "→".cyan(), path);
    let report = scanner.scan_path(std::path::Path::new(path));

    match format {
        OutputFormat::Json => {
            let findings_json: Vec<_> = report.findings.iter().map(|f| {
                serde_json::json!({
                    "severity": f.severity.to_string(),
                    "file": f.file.display().to_string(),
                    "line": f.line,
                    "column": f.column,
                    "pattern": f.pattern_name,
                    "matched": f.matched_text,
                    "secret_key": f.secret_key,
                })
            }).collect();
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "files_scanned": report.files_scanned,
                "files_skipped": report.files_skipped,
                "finding_count": report.findings.len(),
                "has_critical": report.has_critical(),
                "findings": findings_json,
            }))?);
        }
        OutputFormat::GithubActions => {
            for f in &report.findings {
                let lvl = match f.severity {
                    scanner::LeakSeverity::Critical | scanner::LeakSeverity::High => "error",
                    _ => "warning",
                };
                println!(
                    "::{} file={},line={},col={}::[{}] {} ({})",
                    lvl, f.file.display(), f.line, f.column,
                    f.severity, f.pattern_name, f.matched_text
                );
            }
        }
        OutputFormat::Human => {
            println!("\n{}", "Scan Results".bold().underline());
            println!("  Files scanned: {}", report.files_scanned);
            println!("  Files skipped: {}", report.files_skipped);
            println!("  Findings:      {}\n", report.findings.len());

            if report.findings.is_empty() {
                println!("{} No leaks detected", "✓".green().bold());
            } else {
                for f in &report.findings {
                    let color = match f.severity {
                        scanner::LeakSeverity::Critical => format!("[{}]", f.severity).red().bold(),
                        scanner::LeakSeverity::High => format!("[{}]", f.severity).red(),
                        scanner::LeakSeverity::Medium => format!("[{}]", f.severity).yellow(),
                        scanner::LeakSeverity::Low => format!("[{}]", f.severity).dimmed(),
                    };
                    println!("{} {}:{}:{}", color, f.file.display(), f.line, f.column);
                    println!("    {} → {}", f.pattern_name.cyan(), f.matched_text);
                }
            }
        }
    }

    Ok(if report.has_critical() { 1 } else { 0 })
}

// ─── NEW: policy ─────────────────────────────────────────────

fn cmd_policy_init(file: &str) -> Result<i32> {
    if std::path::Path::new(file).exists() {
        println!("{} {} already exists", "⚠".yellow(), file);
        return Ok(1);
    }
    let template = r#"# SecretWeaver Policy File
# Enforces organizational rules on your schema.
# Run: secretweaver policy check

min_length:
  sensitive_secrets: 32    # All secrets marked sensitive: true
  all_secrets: 8           # Applies to every secret

required_fields:
  description: true
  example: false
  tags: false

provider_rules:
  # If 'allowed' is non-empty, ONLY these providers may be used
  allowed: []
  # These providers are never allowed
  forbidden: []
  # These providers are not allowed in stages matching 'prod'
  production_forbidden:
    - env_file
    - shell

rotation:
  max_age_days: 90
  warn_age_days: 60

naming:
  require_uppercase: true
  pattern: "^[A-Z][A-Z0-9_]*$"
"#;
    std::fs::write(file, template)?;
    println!("{} Created {}", "✓".green(), file);
    Ok(0)
}

fn cmd_policy_check(config_path: &str, policy_path: &str, format: &OutputFormat) -> Result<i32> {
    let schema = load_schema(config_path)?;
    let p = policy::load_policy(std::path::Path::new(policy_path))?;
    let violations = policy::check_policy(&schema, &p);

    match format {
        OutputFormat::Json => {
            let violations_json: Vec<_> = violations.iter().map(|v| {
                serde_json::json!({ "violation": v.to_string() })
            }).collect();
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "policy_file": policy_path,
                "violation_count": violations.len(),
                "violations": violations_json,
            }))?);
        }
        _ => {
            println!("{}", "Policy Check".bold().underline());
            println!("  Policy file: {}\n", policy_path);
            if violations.is_empty() {
                println!("{} No policy violations", "✓".green().bold());
            } else {
                for v in &violations {
                    println!("  {} {}", "✗".red(), v);
                }
                println!("\n{} {} violation(s)", "✗".red().bold(), violations.len());
            }
        }
    }

    Ok(if violations.is_empty() { 0 } else { 1 })
}
RUSTEOF
echo "  ✓ src/main.rs (added scan + policy commands)"

# ─────────────────────────────────────────────────────────────
# Integration tests
# ─────────────────────────────────────────────────────────────
cat > tests/cli/security_tests.rs << 'RUSTEOF'
use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn scan_detects_aws_key() {
    let dir = TempDir::new().unwrap();
    let schema = r#"version: "1"
project:
  name: "scan-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(
        dir.path().join("leaked.js"),
        "const key = 'AKIAIOSFODNN7EXAMPLE';",
    )
    .unwrap();

    sw()
        .args(["scan", "--path", "."])
        .current_dir(dir.path())
        .assert()
        .stdout(predicate::str::contains("aws_access_key"));
}

#[test]
fn scan_clean_project() {
    let dir = TempDir::new().unwrap();
    let schema = r#"version: "1"
project:
  name: "clean"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join("app.js"), "console.log('hello');").unwrap();

    sw()
        .args(["scan", "--path", "."])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("No leaks detected"));
}

#[test]
fn policy_init_creates_file() {
    let dir = TempDir::new().unwrap();
    sw()
        .args(["policy", "init"])
        .current_dir(dir.path())
        .assert()
        .success();

    assert!(dir.path().join("secretweaver.policy.yaml").exists());
}

#[test]
fn policy_check_catches_missing_description() {
    let dir = TempDir::new().unwrap();
    let schema = r#"version: "1"
project:
  name: "policy-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  NO_DESC_KEY:
    required: [local]
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    let policy = r#"required_fields:
  description: true
"#;
    fs::write(dir.path().join("secretweaver.policy.yaml"), policy).unwrap();

    sw()
        .args(["policy", "check"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stdout(predicate::str::contains("NO_DESC_KEY"))
        .stdout(predicate::str::contains("description"));
}

#[test]
fn policy_check_passes_on_compliant_schema() {
    let dir = TempDir::new().unwrap();
    let schema = r#"version: "1"
project:
  name: "compliant"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  GOOD_KEY:
    description: "Properly described"
    required: [local]
    min_length: 32
    sensitive: true
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    let policy = r#"min_length:
  sensitive_secrets: 32
required_fields:
  description: true
naming:
  require_uppercase: true
"#;
    fs::write(dir.path().join("secretweaver.policy.yaml"), policy).unwrap();

    sw()
        .args(["policy", "check"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("No policy violations"));
}
RUSTEOF
echo "  ✓ tests/cli/security_tests.rs"

echo ""
echo "🔨 Building..."
cargo build 2>&1 | tail -20

echo ""
echo "🧪 Running Phase 3 Part 1 tests..."
cargo test security 2>&1 | tail -20

echo ""
echo "✅ Phase 3 Part 1 complete!"
echo ""
echo "Try it out:"
echo "  secretweaver scan --path ."
echo "  secretweaver policy init"
echo "  secretweaver policy check"
```

---

**Say "continue" or "next" when ready for Part 2** (audit logging + rotation tracking + pre-commit hooks), and I'll keep going.
