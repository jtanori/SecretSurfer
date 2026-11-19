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

    sw().arg("check")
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

    sw().arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn check_missing_file() {
    sw().arg("check")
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

    sw().arg("check")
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

    sw().arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("Schema validation failed"));
}

#[test]
fn check_github_actions_format_emits_annotations() {
    // Error case: an invalid schema emits an ::error annotation and exits 1.
    let bad_dir = TempDir::new().unwrap();
    fs::write(bad_dir.path().join("secretweaver.yaml"), "version: \"1\"\n").unwrap();
    let out = sw()
        .arg("check")
        .arg("--format")
        .arg("github-actions")
        .arg("-c")
        .arg(bad_dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "exit code must stay 1 on errors"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("::error title=SecretWeaver::check: ")),
        "no error annotation: {stdout}"
    );

    // Warning case: a dependency cycle emits a ::warning annotation, exit 0.
    let cycle_dir = TempDir::new().unwrap();
    let cycle = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  A:
    required: [local]
    depends_on: [B]
  B:
    required: [local]
    depends_on: [A]
"#;
    fs::write(cycle_dir.path().join("secretweaver.yaml"), cycle).unwrap();
    let out = sw()
        .arg("check")
        .arg("--format")
        .arg("github-actions")
        .arg("-c")
        .arg(cycle_dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "exit code must stay 0 on warnings"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("::warning title=SecretWeaver::check: ")),
        "no warning annotation: {stdout}"
    );
}

// ─── #118: every dangling stage reference in one run ─────────────────────
// Repro from https://github.com/jtanori/SecretSurfer/issues/118.

#[test]
fn check_reports_all_dangling_stage_references_issue_118() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "repro"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  DATABASE_URL:
    required: [local, staging]
  APP_URL:
    required: [local, production]
"#,
    )
    .unwrap();

    let out = sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);

    assert_eq!(out.status.code(), Some(1), "must still exit 1: {stdout}");
    // Both offending (secret, stage) pairs in a single run, message text
    // per item unchanged so greps keep matching.
    assert!(
        stdout.contains("Secret 'DATABASE_URL' references unknown stage 'staging'"),
        "first dangling ref missing: {stdout}"
    );
    assert!(
        stdout.contains("Secret 'APP_URL' references unknown stage 'production'"),
        "second dangling ref missing (first-error bug): {stdout}"
    );
    // Review #122 F1: the messages must reach the human sink as separate
    // lines — `sanitize_display` maps `\n` to `?`, so the joined-error path
    // produced one unreadable line. Two messages, two lines.
    assert_eq!(
        stdout
            .lines()
            .filter(|l| l.contains("references unknown stage"))
            .count(),
        2,
        "one line per dangling reference: {stdout}"
    );
    assert!(
        !stdout.contains('?'),
        "the separator must not leak as a literal '?': {stdout}"
    );
}
