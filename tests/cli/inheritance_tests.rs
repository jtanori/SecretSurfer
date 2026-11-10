//! Stage inheritance (`inherits_from`) wired through the CLI.
//!
//! `validate --stage X`, `list` and `diff` must apply the requirements of
//! ancestor stages base-first; a missing secret required by a parent stage
//! is an error in the child too.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

const SCHEMA: &str = r#"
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
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  BASE_ONLY:
    required: [base]
  LEAF_ONLY:
    required: [staging]
"#;

#[test]
fn validate_child_enforces_parent_requirements() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    // Child env has the child-only secret but NOT the parent's required one.
    fs::write(dir.path().join(".env.staging"), "LEAF_ONLY=x\n").unwrap();

    sw().arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("BASE_ONLY"))
        .stdout(predicate::str::contains("FAIL"));
}

#[test]
fn validate_child_passes_when_parent_requirements_met() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(
        dir.path().join(".env.staging"),
        "LEAF_ONLY=x\nBASE_ONLY=y\n",
    )
    .unwrap();

    sw().arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PASS"));
}

#[test]
fn diff_reports_missing_inherited_secret() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.staging"), "LEAF_ONLY=x\n").unwrap();

    sw().arg("diff")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("BASE_ONLY"));
}

#[test]
fn list_includes_inherited_requirements() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.staging"), "LEAF_ONLY=x\n").unwrap();

    sw().arg("list")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("BASE_ONLY"));
}

#[test]
fn info_prints_effective_provider_options() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
secrets:
  PROD_DATABASE_URL:
    required: [local]
    provider_options:
      github_actions:
        scope: environment
        key_name: PROD_DB_URL
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PROD_DB_URL"))
        .stdout(predicate::str::contains("scope=environment"));
}
