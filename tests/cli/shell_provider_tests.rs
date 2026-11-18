//! Shell provider end-to-end through the CLI (issue #14).
//!
//! The first three tests are the Phase 2 proposal's acceptance tests
//! (push and validate, list keys, missing required secret), registered in
//! `main.rs`; `check_shell_fields_and_unknown_rejection` pins AC6 (the
//! parser accepts `name`/`list_command`/`exists_command` and still
//! rejects unknown fields, ADR-0012).

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn shell_provider_push_and_validate() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "shell-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "{{ printf '%s=' '{{{{key}}}}'; cat; echo; }} >> {file}"
        pull_command: "grep '^{{{{key}}}}=' {file} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {file}"
        exists_command: "grep -q '^{{{{key}}}}=' {file} && echo true || echo false"
secrets:
  MY_SECRET:
    description: "A test secret"
    required: [local]
    sensitive: true
"#,
        file = sf
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    // Push a secret through the provider (the shell `push_command` writes
    // the file), then validate: the pipeline must round-trip.
    let source = dir.path().join("source.env");
    fs::write(&source, "MY_SECRET=hello_world\n").unwrap();
    sw().args([
        "push",
        "--stage",
        "local",
        "--from",
        source.to_str().unwrap(),
        "--config",
        schema_path.to_str().unwrap(),
    ])
    .current_dir(dir.path())
    .assert()
    .success()
    .stdout(predicate::str::contains("Done!"));

    // Validate should find MY_SECRET.
    sw().args([
        "validate",
        "--stage",
        "local",
        "--config",
        schema_path.to_str().unwrap(),
    ])
    .current_dir(dir.path())
    .assert()
    .success()
    .stdout(predicate::str::contains("MY_SECRET"));
}

#[test]
fn shell_provider_list_keys() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "KEY_A=val1\nKEY_B=val2\n").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "shell-list-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "{{ printf '%s=' '{{{{key}}}}'; cat; echo; }} >> {file}"
        pull_command: "grep '^{{{{key}}}}=' {file} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {file}"
secrets:
  KEY_A:
    description: "First key"
    required: [local]
  KEY_B:
    description: "Second key"
    required: [local]
"#,
        file = sf
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    sw().args([
        "list",
        "--stage",
        "local",
        "--config",
        schema_path.to_str().unwrap(),
    ])
    .current_dir(dir.path())
    .assert()
    .success()
    .stdout(predicate::str::contains("KEY_A"))
    .stdout(predicate::str::contains("KEY_B"));
}

#[test]
fn shell_provider_missing_required() {
    let dir = TempDir::new().unwrap();
    let secrets_file = dir.path().join("secrets.txt");
    fs::write(&secrets_file, "").unwrap();
    let sf = secrets_file.to_str().unwrap();

    let schema = format!(
        r#"version: "1"
project:
  name: "shell-missing-test"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "{{ printf '%s=' '{{{{key}}}}'; cat; echo; }} >> {file}"
        pull_command: "grep '^{{{{key}}}}=' {file} | head -1 | cut -d= -f2-"
        list_command: "cut -d= -f1 {file}"
secrets:
  REQUIRED_KEY:
    description: "Must be present"
    required: [local]
"#,
        file = sf
    );

    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(&schema_path, &schema).unwrap();

    sw().args([
        "validate",
        "--stage",
        "local",
        "--config",
        schema_path.to_str().unwrap(),
    ])
    .current_dir(dir.path())
    .assert()
    .failure()
    .stdout(predicate::str::contains("MISSING"));
}

#[test]
fn check_shell_fields_and_unknown_rejection() {
    // AC6: `check` accepts name, list_command and exists_command ...
    let dir = TempDir::new().unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "shell-fields"
stages:
  local:
    providers:
      - type: shell
        name: "file-store"
        push_command: "true"
        pull_command: "true"
        check_command: "true"
        list_command: "true"
        exists_command: "true"
secrets: {}
"#,
    )
    .unwrap();
    sw().args(["check", "--config", schema_path.to_str().unwrap()])
        .assert()
        .success();

    // ... and still rejects unknown fields (ADR-0012).
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "shell-fields"
stages:
  local:
    providers:
      - type: shell
        push_command: "true"
        pull_command: "true"
        list_command: "true"
        bogus_command: "true"
secrets: {}
"#,
    )
    .unwrap();
    sw().args(["check", "--config", schema_path.to_str().unwrap()])
        .assert()
        .failure()
        .stdout(predicate::str::contains("bogus_command"));
}

/// Regression (#95 review): `pull_command` stdout is the value, so the
/// value's own leading/trailing spaces and extra lines must survive; a
/// broken `pull_command` must fail the run instead of reporting MISSING.
#[test]
fn pull_preserves_whitespace_and_broken_pull_is_not_absent() {
    let dir = TempDir::new().unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");

    let schema = r#"version: "1"
project:
  name: "shell-pull"
stages:
  local:
    providers:
      - type: shell
        name: "padded"
        push_command: "true"
        pull_command: "printf '  padded value  \n'"
        list_command: "echo PADDED"
secrets:
  PADDED:
    required: [local]
    format: string
"#;
    fs::write(&schema_path, schema).unwrap();
    let out = dir.path().join("out.env");
    sw().args([
        "pull",
        "--stage",
        "local",
        "--output",
        out.to_str().unwrap(),
        "--config",
        schema_path.to_str().unwrap(),
    ])
    .current_dir(dir.path())
    .assert()
    .success();
    let pulled = fs::read_to_string(&out).unwrap();
    assert!(
        pulled.contains("PADDED=\"  padded value  \""),
        "leading/trailing spaces must survive pull: {pulled:?}"
    );

    let broken = r#"version: "1"
project:
  name: "shell-broken"
stages:
  local:
    providers:
      - type: shell
        name: "typo"
        push_command: "true"
        pull_command: "definitely-not-installed get {{key}}"
        list_command: "echo MISSING_KEY"
secrets:
  MISSING_KEY:
    required: [local]
"#;
    fs::write(&schema_path, broken).unwrap();
    sw().args([
        "validate",
        "--stage",
        "local",
        "--config",
        schema_path.to_str().unwrap(),
    ])
    .current_dir(dir.path())
    .assert()
    .failure()
    .stderr(predicate::str::contains("exit code 127"));
}

/// `list_command` is required: the merged views list keys before reading any
/// value, so a shell provider without one would break every read command.
#[test]
fn list_command_is_required() {
    let dir = TempDir::new().unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "shell-no-list"
stages:
  local:
    providers:
      - type: shell
        push_command: "true"
        pull_command: "true"
secrets: {}
"#,
    )
    .unwrap();
    sw().args(["check", "--config", schema_path.to_str().unwrap()])
        .assert()
        .failure();
}
