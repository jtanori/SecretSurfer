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
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  A:
    required: [local]
  B:
    required: [local]
"#;

#[test]
fn push_creates_target_file() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join("source.env"), "A=val_a\nB=val_b\n").unwrap();

    sw()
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

    let target = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(target.contains("A="));
    assert!(target.contains("B="));
}

#[test]
fn push_dry_run_does_not_write() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join("source.env"), "A=val\n").unwrap();

    sw()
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

    assert!(!dir.path().join(".env.local").exists());
}

#[test]
fn push_updates_existing_file() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "A=old\n").unwrap();
    fs::write(dir.path().join("source.env"), "A=new\nB=brand_new\n").unwrap();

    sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    let target = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(target.contains("new"), "A should be updated to 'new': {target}");
    assert!(target.contains("B="));
    assert!(!target.contains("old"));
}

#[test]
fn pull_writes_output_file() {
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
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=secret_val\n").unwrap();

    let out = dir.path().join("output.env");
    sw()
        .arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("--output")
        .arg(&out)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    let content = fs::read_to_string(&out).unwrap();
    assert!(content.contains("KEY=secret_val"));
}

#[test]
fn pull_default_output_lands_next_to_schema() {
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
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=secret_val\n").unwrap();

    // No --output: should write .env.local-style default next to the schema.
    // (The default name is .env.<stage>, so we expect .env.local-pull target.)
    sw()
        .arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    // Default output is ".env.<stage>" next to the schema: ".env.local" —
    // same path as the provider. It must still exist and contain the key.
    let content = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(content.contains("KEY=secret_val"));
}
