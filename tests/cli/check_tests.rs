use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

const VALID_SCHEMA: &str = r#"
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

#[test]
fn check_valid_schema() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), VALID_SCHEMA).unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Schema is valid"));
}

#[test]
fn check_invalid_yaml() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), "not: valid: [").unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn check_missing_file() {
    sw()
        .arg("check")
        .arg("-c")
        .arg("/nonexistent/path/secretweaver.yaml")
        .assert()
        .failure()
        .code(1);
}

#[test]
fn check_json_output() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), VALID_SCHEMA).unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .arg("--format")
        .arg("json")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"valid\": true"));
}

#[test]
fn check_unknown_stage_reference_fails() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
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
  KEY:
    required: [nonexistent]
"#,
    )
    .unwrap();

    sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("Schema validation failed"));
}
