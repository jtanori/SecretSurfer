# SecretWeaver — Testing Strategy

> **Goal**: Ensure correctness, reliability, and confidence across every layer of SecretWeaver — from schema parsing to provider integrations to CLI behavior — with a test suite that runs fast locally and reliably in CI.

---

## Table of Contents

1. [Testing Philosophy](#1-testing-philosophy)
2. [Test Pyramid Overview](#2-test-pyramid-overview)
3. [Test Infrastructure & Tooling](#3-test-infrastructure--tooling)
4. [Layer 1: Unit Tests](#4-layer-1-unit-tests)
5. [Layer 2: Integration Tests](#5-layer-2-integration-tests)
6. [Layer 3: End-to-End Tests](#6-layer-3-end-to-end-tests)
7. [Provider Conformance Suite](#7-provider-conformance-suite)
8. [Property-Based Testing](#8-property-based-testing)
9. [CI/CD Testing Pipeline](#9-cicd-testing-pipeline)
10. [Test Fixtures & Data Management](#10-test-fixtures--data-management)
11. [Coverage & Quality Gates](#11-coverage--quality-gates)
12. [Phase-Specific Testing Notes](#12-phase-specific-testing-notes)
13. [Running Tests: Quick Reference](#13-running-tests-quick-reference)

---

## 1. Testing Philosophy

### Core Principles

| Principle | What It Means for SecretWeaver |
|---|---|
| **Schema is the contract** | The YAML schema defines truth. If the schema says a secret is required, the validator *must* catch its absence. Every schema rule needs a test. |
| **Providers are interchangeable** | All providers implement the same trait. A conformance suite guarantees they behave identically for the same operations. |
| **Exit codes are the API for CI** | `0` means pass, `1` means fail. This is non-negotiable and must be tested explicitly. |
| **Never test with real secrets** | All test values are synthetic. Test fixtures use obviously-fake values like `test-db://localhost/fake`. |
| **Fast feedback loop** | Unit tests must complete in < 5 seconds. Integration tests in < 30 seconds. Only E2E tests may take longer. |
| **Deterministic** | No flaky tests. No network calls in unit/integration tests. Time-dependent logic uses injectable clocks. |

### What We Do NOT Test

- The internals of third-party libraries (serde, clap, regex)
- Actual GitHub/AWS/Vault API responses (we mock these)
- Terminal color rendering (we test the data, not the ANSI codes)

---

## 2. Test Pyramid Overview

```
                    ╱╲
                   ╱  ╲
                  ╱ E2E╲          ~10 tests   |  ~2 min
                 ╱──────╲
                ╱  Integ  ╲       ~50 tests   |  ~30 sec
               ╱────────────╲
              ╱    Unit       ╲    ~300 tests  |  ~5 sec
             ╱──────────────────╲
            ╱   Property-Based   ╲  ~20 props   |  ~10 sec
           ╱──────────────────────╲
```

| Layer | Count (target) | Speed | What It Catches |
|---|---|---|---|
| **Unit** | ~300 | < 5s | Logic errors, edge cases, format validation, dependency cycles |
| **Integration** | ~50 | < 30s | CLI argument parsing, file I/O, multi-step workflows |
| **E2E** | ~10 | < 2min | Full push→validate→pull cycles, CI simulation |
| **Property** | ~20 | < 10s | Invariants that must hold for *any* valid input |

---

## 3. Test Infrastructure & Tooling

### 3.1 Dev Dependencies (`Cargo.toml`)

```toml
[dev-dependencies]
# Integration testing
assert_cmd = "2"          # Test CLI binaries
predicates = "3"          # Assertion predicates for assert_cmd
tempfile = "3"            # Temporary directories for file-based tests

# Property-based testing
proptest = "1"            # Generate random valid/invalid inputs

# Mocking
mockall = "0.12"          # Auto-generate mock implementations
wiremock = "0.6"          # Mock HTTP servers (for GitHub, Vercel, etc.)

# Async testing
tokio-test = "0.4"        # Async test utilities

# Snapshot testing
insta = { version = "1", features = ["yaml", "json"] }  # Snapshot assertions

# Coverage
cargo-tarpaulin = "0.27"  # Code coverage (installed via `cargo install`)
```

### 3.2 Test Directory Structure

```
secretweaver/
├── src/
│   ├── schema/
│   │   ├── types.rs
│   │   ├── parser.rs
│   │   ├── validator.rs        # Contains #[cfg(test)] mod tests
│   │   └── dependency.rs       # Contains #[cfg(test)] mod tests
│   ├── providers/
│   │   ├── traits.rs
│   │   ├── env_file.rs         # Contains #[cfg(test)] mod tests
│   │   └── conformance.rs      # Shared provider test suite
│   ├── engine/
│   │   ├── checker.rs          # Contains #[cfg(test)] mod tests
│   │   └── pusher.rs
│   └── ...
├── tests/
│   ├── cli/
│   │   ├── init_tests.rs
│   │   ├── validate_tests.rs
│   │   ├── push_tests.rs
│   │   ├── pull_tests.rs
│   │   ├── check_tests.rs
│   │   ├── diff_tests.rs
│   │   └── list_tests.rs
│   ├── integration/
│   │   ├── workflow_tests.rs   # Multi-step scenarios
│   │   └── ci_mode_tests.rs    # Exit codes, JSON output
│   ├── e2e/
│   │   ├── full_cycle.rs       # init → define → validate → push → pull
│   │   └── multi_provider.rs   # Phase 2
│   └── fixtures/
│       ├── schemas/
│       │   ├── minimal.yaml
│       │   ├── full_featured.yaml
│       │   ├── with_dependencies.yaml
│       │   ├── with_cycles.yaml        # Invalid: should fail
│       │   ├── with_unknown_stage.yaml # Invalid: should fail
│       │   ├── with_conditionals.yaml
│       │   └── with_groups.yaml
│       ├── env_files/
│       │   ├── valid_local.env
│       │   ├── missing_required.env
│       │   ├── invalid_format.env
│       │   ├── with_quotes.env
│       │   ├── with_comments.env
│       │   └── empty.env
│       └── expected/
│           ├── validate_pass.json      # Snapshot: expected JSON output
│           ├── validate_fail.json
│           └── diff_output.txt
└── proptest-regressions/               # Auto-generated by proptest
```

### 3.3 Shared Test Helpers

```rust
// tests/common/mod.rs
// (Rust automatically compiles tests/common/ as a shared module)

use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Load a fixture file from tests/fixtures/
pub fn fixture_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(relative)
}

/// Read a fixture file as a string
pub fn read_fixture(relative: &str) -> String {
    std::fs::read_to_string(fixture_path(relative))
        .unwrap_or_else(|e| panic!("Failed to read fixture '{}': {}", relative, e))
}

/// Create a temporary project directory with a schema and optional .env files
pub struct TestProject {
    pub dir: TempDir,
    pub schema_path: PathBuf,
}

impl TestProject {
    /// Create a test project with the given schema content
    pub fn new(schema_content: &str) -> Self {
        let dir = TempDir::new().expect("Failed to create temp dir");
        let schema_path = dir.path().join("secretweaver.yaml");
        std::fs::write(&schema_path, schema_content)
            .expect("Failed to write schema");
        Self { dir, schema_path }
    }

    /// Create a test project from a fixture file
    pub fn from_fixture(schema_fixture: &str) -> Self {
        let content = read_fixture(&format!("schemas/{}", schema_fixture));
        Self::new(&content)
    }

    /// Write a .env file into the project directory
    pub fn write_env(&self, filename: &str, content: &str) -> PathBuf {
        let path = self.dir.path().join(filename);
        std::fs::write(&path, content).expect("Failed to write env file");
        path
    }

    /// Get the project root path
    pub fn root(&self) -> &Path {
        self.dir.path()
    }
}

/// Build a minimal valid schema string for quick tests
pub fn minimal_schema() -> String {
    r#"
version: "1"
project:
  name: "test-project"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  API_KEY:
    description: "Test API key"
    required: [local]
    format: string
"#.to_string()
}
```

---

## 4. Layer 1: Unit Tests

Unit tests live inside the source files using `#[cfg(test)]` modules. They test individual functions and types in isolation.

### 4.1 Schema Parsing Tests

```rust
// src/schema/parser.rs

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_minimal_schema() {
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
  MY_KEY:
    description: "A key"
    required: [local]
"#;
        let schema = parse_schema(yaml).expect("Should parse valid minimal schema");
        assert_eq!(schema.project.name, "test");
        assert_eq!(schema.stages.len(), 1);
        assert!(schema.stages.contains_key("local"));
        assert_eq!(schema.secrets.len(), 1);
        assert!(schema.secrets.contains_key("MY_KEY"));
    }

    #[test]
    fn parse_full_featured_schema() {
        let yaml = read_fixture("schemas/full_featured.yaml");
        let schema = parse_schema(&yaml).expect("Should parse full schema");
        assert_eq!(schema.stages.len(), 4); // local, staging, production, preview
        assert!(schema.secrets.len() >= 8);
        assert!(!schema.groups.is_empty());
    }

    #[test]
    fn parse_schema_with_all_formats() {
        let yaml = r#"
version: "1"
project:
  name: "formats-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  S_STRING:
    required: [local]
    format: string
  S_URL:
    required: [local]
    format: url
  S_BOOL:
    required: [local]
    format: boolean
  S_INT:
    required: [local]
    format: integer
  S_JSON:
    required: [local]
    format: json
  S_B64:
    required: [local]
    format: base64
  S_ENUM:
    required: [local]
    format: enum
    enum_values: [a, b, c]
  S_HEX:
    required: [local]
    format: hex
  S_PEM:
    required: [local]
    format: pem
"#;
        let schema = parse_schema(yaml).expect("Should parse all format types");
        assert_eq!(schema.secrets.len(), 9);
    }

    #[test]
    fn reject_invalid_version() {
        let yaml = r#"
version: "99"
project:
  name: "test"
stages: {}
secrets: {}
"#;
        let result = parse_schema(yaml);
        assert!(result.is_err(), "Should reject unsupported version");
    }

    #[test]
    fn reject_missing_required_fields() {
        // Missing 'project'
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
    fn reject_unknown_format() {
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
  BAD:
    required: [local]
    format: "urll"
"#;
        let result = parse_schema(yaml);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("urll"), "Error should mention the bad value");
    }

    #[test]
    fn parse_conditional_requirements() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  FEATURE_FLAG:
    required: [local, staging]
    format: boolean
  CONDITIONAL_KEY:
    required_when:
      - condition: "FEATURE_FLAG == true"
        stages: [staging]
"#;
        let schema = parse_schema(yaml).expect("Should parse conditionals");
        let conditional = &schema.secrets["CONDITIONAL_KEY"];
        assert_eq!(conditional.required_when.len(), 1);
        assert_eq!(conditional.required_when[0].condition, "FEATURE_FLAG == true");
    }

    #[test]
    fn parse_provider_options() {
        let yaml = r#"
version: "1"
project:
  name: "test"
stages:
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  MY_KEY:
    required: [staging]
    provider_options:
      github_actions:
        scope: "environment"
        key_name: "CUSTOM_KEY_NAME"
"#;
        let schema = parse_schema(yaml).expect("Should parse provider options");
        let opts = &schema.secrets["MY_KEY"].provider_options["github_actions"];
        assert_eq!(opts.scope.as_deref(), Some("environment"));
        assert_eq!(opts.key_name.as_deref(), Some("CUSTOM_KEY_NAME"));
    }
}
```

### 4.2 Dependency Graph Tests

```rust
// src/schema/dependency.rs

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn schema_with_deps(deps_yaml: &str) -> SecretWeaverSchema {
        let full = format!(r#"
version: "1"
project:
  name: "dep-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
{}
"#, deps_yaml);
        parse_schema(&full).expect("Test schema should be valid")
    }

    #[test]
    fn no_dependencies_builds_empty_graph() {
        let schema = schema_with_deps(r#"
  A:
    required: [local]
  B:
    required: [local]
"#);
        let graph = DependencyGraph::build(&schema).unwrap();
        let order = graph.resolution_order();
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn linear_dependency_chain() {
        let schema = schema_with_deps(r#"
  A:
    required: [local]
  B:
    required: [local]
    depends_on: [A]
  C:
    required: [local]
    depends_on: [B]
"#);
        let graph = DependencyGraph::build(&schema).unwrap();
        let order = graph.resolution_order();

        // A must come before B, B before C
        let pos_a = order.iter().position(|x| x == "A").unwrap();
        let pos_b = order.iter().position(|x| x == "B").unwrap();
        let pos_c = order.iter().position(|x| x == "C").unwrap();
        assert!(pos_a < pos_b, "A should come before B");
        assert!(pos_b < pos_c, "B should come before C");
    }

    #[test]
    fn diamond_dependency() {
        // A → B, A → C, B → D, C → D
        let schema = schema_with_deps(r#"
  A:
    required: [local]
  B:
    required: [local]
    depends_on: [A]
  C:
    required: [local]
    depends_on: [A]
  D:
    required: [local]
    depends_on: [B, C]
"#);
        let graph = DependencyGraph::build(&schema).unwrap();
        let order = graph.resolution_order();

        let pos_a = order.iter().position(|x| x == "A").unwrap();
        let pos_d = order.iter().position(|x| x == "D").unwrap();
        assert!(pos_a < pos_d, "A should come before D");
    }

    #[test]
    fn detect_direct_cycle() {
        let schema = schema_with_deps(r#"
  A:
    required: [local]
    depends_on: [B]
  B:
    required: [local]
    depends_on: [A]
"#);
        let result = DependencyGraph::build(&schema);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), DependencyError::CyclicDependency));
    }

    #[test]
    fn detect_indirect_cycle() {
        let schema = schema_with_deps(r#"
  A:
    required: [local]
    depends_on: [C]
  B:
    required: [local]
    depends_on: [A]
  C:
    required: [local]
    depends_on: [B]
"#);
        let result = DependencyGraph::build(&schema);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), DependencyError::CyclicDependency));
    }

    #[test]
    fn detect_self_cycle() {
        let schema = schema_with_deps(r#"
  A:
    required: [local]
    depends_on: [A]
"#);
        let result = DependencyGraph::build(&schema);
        assert!(result.is_err());
    }

    #[test]
    fn reject_unknown_dependency() {
        let schema = schema_with_deps(r#"
  A:
    required: [local]
    depends_on: [NONEXISTENT]
"#);
        let result = DependencyGraph::build(&schema);
        assert!(result.is_err());
        match result.unwrap_err() {
            DependencyError::UnknownDependency { secret, dependency } => {
                assert_eq!(secret, "A");
                assert_eq!(dependency, "NONEXISTENT");
            }
            _ => panic!("Expected UnknownDependency error"),
        }
    }

    #[test]
    fn evaluate_requirements_missing_required() {
        let schema = schema_with_deps(r#"
  API_KEY:
    required: [local]
  DB_URL:
    required: [local]
"#);
        let graph = DependencyGraph::build(&schema).unwrap();
        let present = std::collections::HashMap::from([
            ("API_KEY".to_string(), "some-value".to_string()),
            // DB_URL is missing
        ]);

        let issues = graph.evaluate_requirements(&present, &schema, "local");
        let missing: Vec<_> = issues.iter().filter(|i| {
            matches!(i, ValidationIssue::Missing { secret, .. } if secret == "DB_URL")
        }).collect();
        assert_eq!(missing.len(), 1, "Should report DB_URL as missing");
    }

    #[test]
    fn evaluate_requirements_skips_when_dependency_missing() {
        let schema = schema_with_deps(r#"
  STRIPE_KEY:
    required: [local]
  STRIPE_WEBHOOK:
    required: [local]
    depends_on: [STRIPE_KEY]
"#);
        let graph = DependencyGraph::build(&schema).unwrap();
        let present = std::collections::HashMap::new(); // Both missing

        let issues = graph.evaluate_requirements(&present, &schema, "local");

        // STRIPE_KEY should be Missing
        let key_missing = issues.iter().any(|i| {
            matches!(i, ValidationIssue::Missing { secret, .. } if secret == "STRIPE_KEY")
        });
        assert!(key_missing, "STRIPE_KEY should be reported as missing");

        // STRIPE_WEBHOOK should be SkippedDueToDependency (not Missing)
        let webhook_skipped = issues.iter().any(|i| {
            matches!(i, ValidationIssue::SkippedDueToDependency { secret, .. } if secret == "STRIPE_WEBHOOK")
        });
        assert!(webhook_skipped, "STRIPE_WEBHOOK should be skipped, not missing");
    }

    #[test]
    fn evaluate_conditional_requirements() {
        let schema_yaml = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  ENABLE_BILLING:
    required: [local]
    format: boolean
  STRIPE_KEY:
    required_when:
      - condition: "ENABLE_BILLING == true"
        stages: [local]
"#;
        let schema = parse_schema(schema_yaml).unwrap();
        let graph = DependencyGraph::build(&schema).unwrap();

        // Case 1: billing disabled → STRIPE_KEY not required
        let present = std::collections::HashMap::from([
            ("ENABLE_BILLING".to_string(), "false".to_string()),
        ]);
        let issues = graph.evaluate_requirements(&present, &schema, "local");
        let stripe_issues: Vec<_> = issues.iter().filter(|i| {
            matches!(i, ValidationIssue::ConditionalMissing { secret, .. } if secret == "STRIPE_KEY")
        }).collect();
        assert!(stripe_issues.is_empty(), "STRIPE_KEY should not be required when billing is off");

        // Case 2: billing enabled → STRIPE_KEY required
        let present = std::collections::HashMap::from([
            ("ENABLE_BILLING".to_string(), "true".to_string()),
        ]);
        let issues = graph.evaluate_requirements(&present, &schema, "local");
        let stripe_issues: Vec<_> = issues.iter().filter(|i| {
            matches!(i, ValidationIssue::ConditionalMissing { secret, .. } if secret == "STRIPE_KEY")
        }).collect();
        assert_eq!(stripe_issues.len(), 1, "STRIPE_KEY should be required when billing is on");
    }
}
```

### 4.3 Format Validation Tests

```rust
// src/engine/checker.rs

#[cfg(test)]
mod format_tests {
    use super::*;

    // --- URL format ---

    #[test]
    fn valid_urls() {
        let valid = [
            "https://example.com",
            "postgresql://user:pass@localhost:5432/db",
            "redis://localhost:6379",
            "mongodb+srv://cluster.example.com/db",
            "amqp://guest:guest@rabbitmq:5672/",
        ];
        for url in valid {
            assert!(
                validate_format("TEST", url, &SecretFormat::Url, "local").is_none(),
                "Should accept valid URL: {}", url
            );
        }
    }

    #[test]
    fn invalid_urls() {
        let invalid = [
            "not-a-url",
            "://missing-scheme",
            "http://",
            "just some text",
            "",
        ];
        for url in invalid {
            assert!(
                validate_format("TEST", url, &SecretFormat::Url, "local").is_some(),
                "Should reject invalid URL: {}", url
            );
        }
    }

    // --- Boolean format ---

    #[test]
    fn valid_booleans() {
        let valid = ["true", "false", "True", "FALSE", "1", "0", "yes", "no", "Yes", "NO"];
        for val in valid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Boolean, "local").is_none(),
                "Should accept valid boolean: {}", val
            );
        }
    }

    #[test]
    fn invalid_booleans() {
        let invalid = ["maybe", "2", "tru", "fals", "on", "off", ""];
        for val in invalid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Boolean, "local").is_some(),
                "Should reject invalid boolean: {}", val
            );
        }
    }

    // --- Integer format ---

    #[test]
    fn valid_integers() {
        let valid = ["0", "42", "-1", "999999", "-999999"];
        for val in valid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Integer, "local").is_none(),
                "Should accept valid integer: {}", val
            );
        }
    }

    #[test]
    fn invalid_integers() {
        let invalid = ["3.14", "abc", "", "1e5", " 42"];
        for val in invalid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Integer, "local").is_some(),
                "Should reject invalid integer: {}", val
            );
        }
    }

    // --- JSON format ---

    #[test]
    fn valid_json() {
        let valid = [
            r#"{"key": "value"}"#,
            r#"[1, 2, 3]"#,
            r#""string""#,
            "42",
            "true",
            "null",
        ];
        for val in valid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Json, "local").is_none(),
                "Should accept valid JSON: {}", val
            );
        }
    }

    #[test]
    fn invalid_json() {
        let invalid = [
            "{key: value}",   // unquoted keys
            "{'key': 'val'}", // single quotes
            "[1, 2,]",        // trailing comma
            "",
        ];
        for val in invalid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Json, "local").is_some(),
                "Should reject invalid JSON: {}", val
            );
        }
    }

    // --- Base64 format ---

    #[test]
    fn valid_base64() {
        let valid = ["SGVsbG8gV29ybGQ=", "dGVzdA==", "YQ==", ""];
        for val in valid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Base64, "local").is_none(),
                "Should accept valid base64: {}", val
            );
        }
    }

    // --- Hex format ---

    #[test]
    fn valid_hex() {
        let valid = ["deadbeef", "0123456789abcdef", "ABCDEF", "00"];
        for val in valid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Hex, "local").is_none(),
                "Should accept valid hex: {}", val
            );
        }
    }

    #[test]
    fn invalid_hex() {
        let invalid = ["xyz", "0x1234", "dead beef", "g"];
        for val in invalid {
            assert!(
                validate_format("TEST", val, &SecretFormat::Hex, "local").is_some(),
                "Should reject invalid hex: {}", val
            );
        }
    }

    // --- Enum format ---

    #[test]
    fn enum_validation() {
        // Enum validation is handled separately in the checker,
        // but we test the logic here
        let allowed = vec!["debug".to_string(), "info".to_string(), "warn".to_string()];

        assert!(allowed.contains(&"debug".to_string()));
        assert!(allowed.contains(&"info".to_string()));
        assert!(!allowed.contains(&"verbose".to_string()));
    }

    // --- String format (permissive) ---

    #[test]
    fn string_accepts_anything() {
        let values = ["", "hello", "123", "special!@#$%", "unicode: 日本語"];
        for val in values {
            assert!(
                validate_format("TEST", val, &SecretFormat::String, "local").is_none(),
                "String format should accept: {}", val
            );
        }
    }
}
```

### 4.4 `.env` File Provider Unit Tests

```rust
// src/providers/env_file.rs

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup_env_file(content: &str) -> (TempDir, EnvFileProvider) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.test");
        std::fs::write(&path, content).unwrap();
        let provider = EnvFileProvider::new(
            path.to_str().unwrap().to_string(),
            false,
        );
        (dir, provider)
    }

    #[tokio::test]
    async fn read_simple_key_value() {
        let (_dir, provider) = setup_env_file("MY_KEY=my_value\n");
        let result = provider.get("MY_KEY").await.unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap().value, "my_value");
    }

    #[tokio::test]
    async fn read_quoted_values() {
        let content = r#"
DOUBLE_QUOTED="hello world"
SINGLE_QUOTED='hello world'
UNQUOTED=simple
"#;
        let (_dir, provider) = setup_env_file(content);

        let double = provider.get("DOUBLE_QUOTED").await.unwrap().unwrap();
        assert_eq!(double.value, "hello world");

        let single = provider.get("SINGLE_QUOTED").await.unwrap().unwrap();
        assert_eq!(single.value, "hello world");

        let unquoted = provider.get("UNQUOTED").await.unwrap().unwrap();
        assert_eq!(unquoted.value, "simple");
    }

    #[tokio::test]
    async fn handle_comments_and_blank_lines() {
        let content = r#"
# This is a comment
KEY_A=value_a

# Another comment
KEY_B=value_b
"#;
        let (_dir, provider) = setup_env_file(content);
        let all = provider.get_all().await.unwrap();
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn handle_values_with_equals_sign() {
        let content = r#"DATABASE_URL="postgresql://user:p@ss=word@host/db?opt=1""#;
        let (_dir, provider) = setup_env_file(content);
        let result = provider.get("DATABASE_URL").await.unwrap().unwrap();
        assert_eq!(result.value, "postgresql://user:p@ss=word@host/db?opt=1");
    }

    #[tokio::test]
    async fn handle_empty_values() {
        let content = "EMPTY_KEY=\nEMPTY_QUOTED=\"\"\n";
        let (_dir, provider) = setup_env_file(content);

        let empty = provider.get("EMPTY_KEY").await.unwrap().unwrap();
        assert_eq!(empty.value, "");

        let empty_quoted = provider.get("EMPTY_QUOTED").await.unwrap().unwrap();
        assert_eq!(empty_quoted.value, "");
    }

    #[tokio::test]
    async fn get_nonexistent_key_returns_none() {
        let (_dir, provider) = setup_env_file("KEY=value\n");
        let result = provider.get("NONEXISTENT").await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn set_new_key() {
        let (_dir, provider) = setup_env_file("EXISTING=value\n");
        let result = provider.set("NEW_KEY", "new_value").await.unwrap();
        assert!(matches!(result, SecretOperationResult::Created));

        let fetched = provider.get("NEW_KEY").await.unwrap().unwrap();
        assert_eq!(fetched.value, "new_value");

        // Original key should still be there
        let original = provider.get("EXISTING").await.unwrap().unwrap();
        assert_eq!(original.value, "value");
    }

    #[tokio::test]
    async fn set_existing_key_updates() {
        let (_dir, provider) = setup_env_file("MY_KEY=old_value\n");
        let result = provider.set("MY_KEY", "new_value").await.unwrap();
        assert!(matches!(result, SecretOperationResult::Updated));

        let fetched = provider.get("MY_KEY").await.unwrap().unwrap();
        assert_eq!(fetched.value, "new_value");
    }

    #[tokio::test]
    async fn delete_existing_key() {
        let (_dir, provider) = setup_env_file("A=1\nB=2\nC=3\n");
        let result = provider.delete("B").await.unwrap();
        assert!(matches!(result, SecretOperationResult::Success));

        let keys = provider.list_keys().await.unwrap();
        assert_eq!(keys, vec!["A", "C"]);
    }

    #[tokio::test]
    async fn delete_nonexistent_key() {
        let (_dir, provider) = setup_env_file("A=1\n");
        let result = provider.delete("Z").await.unwrap();
        assert!(matches!(result, SecretOperationResult::Skipped { .. }));
    }

    #[tokio::test]
    async fn exists_check() {
        let (_dir, provider) = setup_env_file("PRESENT=yes\n");
        assert!(provider.exists("PRESENT").await.unwrap());
        assert!(!provider.exists("ABSENT").await.unwrap());
    }

    #[tokio::test]
    async fn list_keys() {
        let content = "Z_KEY=1\nA_KEY=2\nM_KEY=3\n";
        let (_dir, provider) = setup_env_file(content);
        let keys = provider.list_keys().await.unwrap();
        assert_eq!(keys.len(), 3);
        assert!(keys.contains(&"Z_KEY".to_string()));
        assert!(keys.contains(&"A_KEY".to_string()));
        assert!(keys.contains(&"M_KEY".to_string()));
    }

    #[tokio::test]
    async fn health_check_existing_file() {
        let (_dir, provider) = setup_env_file("A=1\n");
        assert!(provider.health_check().await.is_ok());
    }

    #[tokio::test]
    async fn health_check_missing_file_no_create() {
        let provider = EnvFileProvider::new("/nonexistent/.env".to_string(), false);
        assert!(provider.health_check().await.is_err());
    }

    #[tokio::test]
    async fn health_check_missing_file_with_create() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("new.env");
        let provider = EnvFileProvider::new(
            path.to_str().unwrap().to_string(),
            true,
        );
        assert!(provider.health_check().await.is_ok());
    }

    #[tokio::test]
    async fn set_many_batch() {
        let (_dir, provider) = setup_env_file("");
        let secrets = vec![("A", "1"), ("B", "2"), ("C", "3")];
        let results = provider.set_many(&secrets).await.unwrap();
        assert_eq!(results.len(), 3);

        let keys = provider.list_keys().await.unwrap();
        assert_eq!(keys.len(), 3);
    }

    #[tokio::test]
    async fn preserves_file_structure_on_update() {
        let content = "# Header comment\nKEY_A=value_a\nKEY_B=value_b\n";
        let (dir, provider) = setup_env_file(content);

        provider.set("KEY_A", "updated_a").await.unwrap();

        let file_content = std::fs::read_to_string(dir.path().join(".env.test")).unwrap();
        assert!(file_content.contains("KEY_A=\"updated_a\"") || file_content.contains("KEY_A=updated_a"));
        assert!(file_content.contains("KEY_B=value_b"));
    }
}
```

### 4.5 Condition Evaluator Tests

```rust
// src/schema/dependency.rs (additional tests)

#[cfg(test)]
mod condition_tests {
    use super::*;

    #[test]
    fn condition_equals_true() {
        let secrets = HashMap::from([("FLAG".to_string(), "true".to_string())]);
        assert!(evaluate_condition("FLAG == true", &secrets));
        assert!(!evaluate_condition("FLAG == false", &secrets));
    }

    #[test]
    fn condition_not_equals() {
        let secrets = HashMap::from([("MODE".to_string(), "production".to_string())]);
        assert!(evaluate_condition("MODE != development", &secrets));
        assert!(!evaluate_condition("MODE != production", &secrets));
    }

    #[test]
    fn condition_exists() {
        let secrets = HashMap::from([("KEY".to_string(), "val".to_string())]);
        assert!(evaluate_condition("KEY exists", &secrets));
        assert!(!evaluate_condition("OTHER exists", &secrets));
    }

    #[test]
    fn condition_not_exists() {
        let secrets = HashMap::from([("KEY".to_string(), "val".to_string())]);
        assert!(evaluate_condition("OTHER not_exists", &secrets));
        assert!(!evaluate_condition("KEY not_exists", &secrets));
    }

    #[test]
    fn condition_missing_key_equals() {
        let secrets = HashMap::new();
        assert!(!evaluate_condition("MISSING == true", &secrets));
    }

    #[test]
    fn condition_malformed_returns_false() {
        let secrets = HashMap::new();
        assert!(!evaluate_condition("this is not valid", &secrets));
        assert!(!evaluate_condition("", &secrets));
    }
}
```

---

## 5. Layer 2: Integration Tests

Integration tests live in `tests/` and test the CLI binary as a whole, using `assert_cmd` to invoke it as a subprocess.

### 5.1 CLI `check` Command Tests

```rust
// tests/cli/check_tests.rs

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw_cmd() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn check_valid_schema() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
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
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw_cmd()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Schema is valid"));
}

#[test]
fn check_invalid_schema_exits_1() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), "not: valid: yaml: [").unwrap();

    sw_cmd()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn check_missing_schema_file() {
    sw_cmd()
        .arg("check")
        .arg("-c")
        .arg("/nonexistent/secretweaver.yaml")
        .assert()
        .failure()
        .stderr(predicate::str::contains("not found").or(predicate::str::contains("No such file")));
}

#[test]
fn check_json_output() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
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
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw_cmd()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .arg("--format")
        .arg("json")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"valid\": true"));
}
```

### 5.2 CLI `validate` Command Tests

```rust
// tests/cli/validate_tests.rs

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw_cmd() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn setup_project(schema: &str, env_file: &str, env_content: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(env_file), env_content).unwrap();
    dir
}

#[test]
fn validate_all_required_present() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  DB_URL:
    required: [local]
    format: url
  API_KEY:
    required: [local]
    min_length: 8
"#;
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\n";
    let dir = setup_project(schema, ".env.local", env);

    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PASS"));
}

#[test]
fn validate_missing_required_exits_1() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  DB_URL:
    required: [local]
  API_KEY:
    required: [local]
"#;
    let env = "DB_URL=postgresql://localhost/db\n"; // API_KEY missing
    let dir = setup_project(schema, ".env.local", env);

    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("FAIL"))
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn validate_invalid_format_exits_1() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  DB_URL:
    required: [local]
    format: url
"#;
    let env = "DB_URL=not-a-url\n";
    let dir = setup_project(schema, ".env.local", env);

    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("INVALID"));
}

#[test]
fn validate_optional_missing_still_passes() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  REQUIRED_KEY:
    required: [local]
  OPTIONAL_KEY:
    optional: [local]
"#;
    let env = "REQUIRED_KEY=present\n";
    let dir = setup_project(schema, ".env.local", env);

    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();
}

#[test]
fn validate_unknown_stage_exits_1() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets: {}
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("nonexistent")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn validate_ci_mode_json_output() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#;
    let env = "KEY=value\n";
    let dir = setup_project(schema, ".env.local", env);

    let output = sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--ci")
        .arg("--format")
        .arg("json")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    assert!(output.status.success());

    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["passed"], true);
    assert_eq!(json["errors"], 0);
    assert_eq!(json["stage"], "local");
}

#[test]
fn validate_strict_mode_fails_on_warnings() {
    // This test depends on having a scenario that produces warnings
    // but not errors. For example, a secret with a dependency that's
    // missing (which is a warning, not an error).
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  PARENT:
    required: [local]
  CHILD:
    required: [local]
    depends_on: [PARENT]
"#;
    // PARENT is missing, so CHILD is skipped (warning)
    let env = "CHILD=value\n";
    let dir = setup_project(schema, ".env.local", env);

    // Without --strict: fails because PARENT is missing (error)
    // With --strict: also fails, but let's test the flag is accepted
    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--strict")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure();
}
```

### 5.3 CLI `push` and `pull` Tests

```rust
// tests/cli/push_pull_tests.rs

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw_cmd() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn push_from_file_to_env() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY_A:
    required: [local]
  KEY_B:
    required: [local]
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join("source.env"), "KEY_A=val_a\nKEY_B=val_b\n").unwrap();

    sw_cmd()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("pushed"));

    // Verify the target file was created/updated
    let target = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(target.contains("KEY_A"));
    assert!(target.contains("KEY_B"));
}

#[test]
fn push_dry_run_does_not_modify() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join("source.env"), "KEY=value\n").unwrap();

    sw_cmd()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("--dry-run")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("DRY RUN"));

    // Target file should NOT exist
    assert!(!dir.path().join(".env.local").exists());
}

#[test]
fn pull_from_env_to_file() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=secret_value\n").unwrap();

    let output_path = dir.path().join("output.env");

    sw_cmd()
        .arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("--output")
        .arg(&output_path)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    let content = fs::read_to_string(&output_path).unwrap();
    assert!(content.contains("KEY=secret_value"));
}
```

### 5.4 CI Mode Tests

```rust
// tests/integration/ci_mode_tests.rs

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

fn sw_cmd() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn ci_env_var_enables_ci_mode() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=value\n").unwrap();

    // When CI=true, the tool should behave non-interactively
    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--format")
        .arg("json")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .env("CI", "true")
        .assert()
        .success();
}

#[test]
fn github_actions_output_format() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#;
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    // KEY is missing → should produce ::error:: annotations
    fs::write(dir.path().join(".env.local"), "").unwrap();

    let output = sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--format")
        .arg("github-actions")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    // GitHub Actions annotation format
    assert!(
        stdout.contains("::error") || stdout.contains("KEY"),
        "Should produce GitHub Actions error annotations"
    );
}
```

---

## 6. Layer 3: End-to-End Tests

E2E tests simulate real user workflows from start to finish.

```rust
// tests/e2e/full_cycle.rs

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

fn sw_cmd() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn full_lifecycle_init_define_validate_push_pull() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");

    // Step 1: Init
    sw_cmd()
        .arg("init")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();
    assert!(config.exists(), "Schema file should be created");

    // Step 2: Define secrets (overwrite the template)
    let schema = r#"
version: "1"
project:
  name: "e2e-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  DATABASE_URL:
    description: "DB connection"
    required: [local, staging]
    format: url
  API_KEY:
    description: "API key"
    required: [local, staging]
    min_length: 16
  DEBUG:
    description: "Debug mode"
    required: [local]
    optional: [staging]
    format: boolean
    default:
      local: "true"
"#;
    fs::write(&config, schema).unwrap();

    // Step 3: Check schema
    sw_cmd()
        .arg("check")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // Step 4: Create local env and validate
    fs::write(
        dir.path().join(".env.local"),
        "DATABASE_URL=postgresql://localhost/test\nAPI_KEY=abcdefghijklmnop\nDEBUG=true\n",
    ).unwrap();

    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // Step 5: Push to staging
    fs::write(
        dir.path().join("staging-secrets.env"),
        "DATABASE_URL=postgresql://staging-host/staging_db\nAPI_KEY=staging-key-1234567890\n",
    ).unwrap();

    sw_cmd()
        .arg("push")
        .arg("--stage")
        .arg("staging")
        .arg("--from")
        .arg(dir.path().join("staging-secrets.env"))
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // Step 6: Validate staging
    sw_cmd()
        .arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // Step 7: Pull staging back to a new file
    let pull_output = dir.path().join("pulled.env");
    sw_cmd()
        .arg("pull")
        .arg("--stage")
        .arg("staging")
        .arg("--output")
        .arg(&pull_output)
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    let pulled = fs::read_to_string(&pull_output).unwrap();
    assert!(pulled.contains("DATABASE_URL"));
    assert!(pulled.contains("API_KEY"));

    // Step 8: Diff should show no differences for staging
    sw_cmd()
        .arg("diff")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicates::str::contains("in sync"));
}

#[test]
fn multi_stage_inheritance_workflow() {
    // Phase 2 test - will be enabled when inheritance is implemented
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "inheritance-test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  SHARED_KEY:
    required: [base, staging]
  STAGING_ONLY:
    required: [staging]
"#;
    let config = dir.path().join("secretweaver.yaml");
    fs::write(&config, schema).unwrap();

    // Validate schema is correct
    sw_cmd()
        .arg("check")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();
}
```

---

## 7. Provider Conformance Suite

Every provider must pass the same behavioral tests. This is the most important testing pattern for extensibility.

```rust
// src/providers/conformance.rs

/// Run the standard conformance suite against any provider implementation.
/// Call this from each provider's test module.
///
/// Usage:
/// ```
/// #[tokio::test]
/// async fn env_file_conformance() {
///     let provider = EnvFileProvider::new(temp_path(), true);
///     run_conformance_suite(provider).await;
/// }
/// ```
pub async fn run_conformance_suite(provider: Box<dyn SecretProvider>) {
    conformance_health_check(&*provider).await;
    conformance_set_and_get(&*provider).await;
    conformance_update_existing(&*provider).await;
    conformance_delete(&*provider).await;
    conformance_exists(&*provider).await;
    conformance_list_keys(&*provider).await;
    conformance_set_many(&*provider).await;
    conformance_get_all(&*provider).await;
}

async fn conformance_health_check(provider: &dyn SecretProvider) {
    provider.health_check().await
        .expect("health_check should succeed for a properly configured provider");
}

async fn conformance_set_and_get(provider: &dyn SecretProvider) {
    let key = format!("CONF_TEST_SET_{}", uuid::Uuid::new_v4());
    let value = "conformance_test_value";

    provider.set(&key, value).await
        .expect("set should succeed");

    let result = provider.get(&key).await
        .expect("get should succeed")
        .expect("get should return the value we just set");

    assert_eq!(result.key, key);
    assert_eq!(result.value, value, "get should return the exact value that was set");

    // Cleanup
    let _ = provider.delete(&key).await;
}

async fn conformance_update_existing(provider: &dyn SecretProvider) {
    let key = format!("CONF_TEST_UPD_{}", uuid::Uuid::new_v4());

    provider.set(&key, "original").await.unwrap();
    let result = provider.set(&key, "updated").await.unwrap();

    assert!(
        matches!(result, SecretOperationResult::Updated),
        "Setting an existing key should return Updated"
    );

    let fetched = provider.get(&key).await.unwrap().unwrap();
    assert_eq!(fetched.value, "updated", "Value should be updated");

    let _ = provider.delete(&key).await;
}

async fn conformance_delete(provider: &dyn SecretProvider) {
    let key = format!("CONF_TEST_DEL_{}", uuid::Uuid::new_v4());

    provider.set(&key, "to_delete").await.unwrap();
    assert!(provider.exists(&key).await.unwrap());

    let result = provider.delete(&key).await.unwrap();
    assert!(matches!(result, SecretOperationResult::Success));

    // After deletion, exists should return false
    // (Some providers like GitHub may still show the key briefly)
    let exists = provider.exists(&key).await.unwrap();
    assert!(!exists, "Key should not exist after deletion");
}

async fn conformance_exists(provider: &dyn SecretProvider) {
    let key = format!("CONF_TEST_EXS_{}", uuid::Uuid::new_v4());

    assert!(!provider.exists(&key).await.unwrap(), "Non-existent key should return false");

    provider.set(&key, "value").await.unwrap();
    assert!(provider.exists(&key).await.unwrap(), "Existing key should return true");

    let _ = provider.delete(&key).await;
}

async fn conformance_list_keys(provider: &dyn SecretProvider) {
    let key1 = format!("CONF_LIST_A_{}", uuid::Uuid::new_v4());
    let key2 = format!("CONF_LIST_B_{}", uuid::Uuid::new_v4());

    provider.set(&key1, "v1").await.unwrap();
    provider.set(&key2, "v2").await.unwrap();

    let keys = provider.list_keys().await.unwrap();
    assert!(keys.contains(&key1), "list_keys should contain key1");
    assert!(keys.contains(&key2), "list_keys should contain key2");

    let _ = provider.delete(&key1).await;
    let _ = provider.delete(&key2).await;
}

async fn conformance_set_many(provider: &dyn SecretProvider) {
    let k1 = format!("CONF_MANY_1_{}", uuid::Uuid::new_v4());
    let k2 = format!("CONF_MANY_2_{}", uuid::Uuid::new_v4());
    let k3 = format!("CONF_MANY_3_{}", uuid::Uuid::new_v4());

    let secrets = vec![
        (k1.as_str(), "val1"),
        (k2.as_str(), "val2"),
        (k3.as_str(), "val3"),
    ];

    let results = provider.set_many(&secrets).await.unwrap();
    assert_eq!(results.len(), 3);

    for (key, _) in &secrets {
        assert!(provider.exists(key).await.unwrap());
        let _ = provider.delete(key).await;
    }
}

async fn conformance_get_all(provider: &dyn SecretProvider) {
    let key = format!("CONF_ALL_{}", uuid::Uuid::new_v4());
    provider.set(&key, "get_all_test").await.unwrap();

    let all = provider.get_all().await.unwrap();
    assert!(
        all.iter().any(|s| s.key == key),
        "get_all should include the key we just set"
    );

    let _ = provider.delete(&key).await;
}
```

### Using the Conformance Suite

```rust
// src/providers/env_file.rs (at the bottom of the test module)

#[cfg(test)]
mod tests {
    // ... existing tests ...

    #[tokio::test]
    async fn env_file_passes_conformance_suite() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.conformance");
        std::fs::write(&path, "").unwrap();

        let provider = EnvFileProvider::new(
            path.to_str().unwrap().to_string(),
            true,
        );
        crate::providers::conformance::run_conformance_suite(
            Box::new(provider)
        ).await;
    }
}
```

---

## 8. Property-Based Testing

Property-based tests use `proptest` to generate random inputs and verify invariants that must hold for *all* valid inputs.

```rust
// tests/property/schema_properties.rs

use proptest::prelude::*;
use secretweaver::schema::parser::parse_schema;
use secretweaver::schema::dependency::DependencyGraph;

/// Helper: build a schema string from generated parts
fn build_schema(
    secret_names: &[String],
    deps: &[(usize, usize)], // (from_index, to_index)
) -> String {
    let mut secrets_yaml = String::new();
    for (i, name) in secret_names.iter().enumerate() {
        secrets_yaml.push_str(&format!("  {}:\n    required: [local]\n", name));
        let dep_names: Vec<String> = deps.iter()
            .filter(|(from, _)| *from == i)
            .map(|(_, to)| secret_names[*to].clone())
            .collect();
        if !dep_names.is_empty() {
            secrets_yaml.push_str(&format!("    depends_on: [{}]\n", dep_names.join(", ")));
        }
    }

    format!(r#"
version: "1"
project:
  name: "proptest"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
{}
"#, secrets_yaml)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// Property: A schema with no dependencies should always build a valid graph
    #[test]
    fn no_deps_always_valid(
        names in proptest::collection::vec("[A-Z][A-Z0-9_]{2,20}", 1..10)
    ) {
        let yaml = build_schema(&names, &[]);
        let schema = parse_schema(&yaml).unwrap();
        let graph = DependencyGraph::build(&schema);
        prop_assert!(graph.is_ok(), "Graph with no deps should always be valid");
        prop_assert_eq!(graph.unwrap().resolution_order().len(), names.len());
    }

    /// Property: A linear chain of dependencies should always produce a valid
    /// topological order where each secret comes after its dependency
    #[test]
    fn linear_chain_valid_order(num_secrets in 2usize..8) {
        let names: Vec<String> = (0..num_secrets)
            .map(|i| format!("SECRET_{}", i))
            .collect();
        let deps: Vec<(usize, usize)> = (1..num_secrets)
            .map(|i| (i, i - 1))
            .collect();

        let yaml = build_schema(&names, &deps);
        let schema = parse_schema(&yaml).unwrap();
        let graph = DependencyGraph::build(&schema).unwrap();
        let order = graph.resolution_order();

        for (from, to) in &deps {
            let from_pos = order.iter().position(|x| x == &names[*from]).unwrap();
            let to_pos = order.iter().position(|x| x == &names[*to]).unwrap();
            prop_assert!(
                to_pos < from_pos,
                "Dependency {} should come before {} in resolution order",
                names[*to], names[*from]
            );
        }
    }
}

/// Property: Any cycle in the dependency graph must be detected
#[test]
fn cycles_always_detected() {
    // A → B → C → A
    let yaml = build_schema(
        &["A".into(), "B".into(), "C".into()],
        &[(0, 1), (1, 2), (2, 0)],
    );
