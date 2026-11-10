//! Shared helpers for integration tests.
//! Include with `mod common;` from a test target.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Absolute path to a fixture under tests/fixtures/.
pub fn fixture_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(relative)
}

/// Read a fixture file as a string.
pub fn read_fixture(relative: &str) -> String {
    std::fs::read_to_string(fixture_path(relative))
        .unwrap_or_else(|e| panic!("Failed to read fixture '{}': {}", relative, e))
}

/// A throwaway project directory containing a schema file.
pub struct TestProject {
    pub dir: TempDir,
}

impl TestProject {
    pub fn new(schema_content: &str) -> Self {
        let dir = TempDir::new().expect("Failed to create temp dir");
        std::fs::write(dir.path().join("secretweaver.yaml"), schema_content)
            .expect("Failed to write schema");
        Self { dir }
    }

    pub fn from_fixture(name: &str) -> Self {
        let content = read_fixture(&format!("schemas/{}", name));
        Self::new(&content)
    }

    pub fn write_env(&self, filename: &str, content: &str) -> PathBuf {
        let path = self.dir.path().join(filename);
        std::fs::write(&path, content).expect("Failed to write env file");
        path
    }

    pub fn config_path(&self) -> String {
        self.dir
            .path()
            .join("secretweaver.yaml")
            .to_str()
            .unwrap()
            .to_string()
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }
}

/// Minimal valid schema for quick tests.
pub fn minimal_schema() -> &'static str {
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
"#
}
