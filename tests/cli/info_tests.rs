//! `secretweaver info` rendering tests.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn write_schema(content: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), content).unwrap();
    dir
}

// ─── #119: a conditional-only secret must not render as `string []` ─────
// Repro from https://github.com/jtanori/SecretSurfer/issues/119: the empty
// bracket list reads as "belongs to no stage". The expected rendering names
// the condition inline for a single rule.

#[test]
fn info_conditional_only_secret_names_the_condition_issue_119() {
    let dir = write_schema(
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
  ALLOW_LOCAL_SEED:
    optional: [local]
    format: boolean
  LOCAL_SEED_PASSWORD:
    required_when:
      - condition: "ALLOW_LOCAL_SEED == true"
        stages: [local]
    min_length: 12
"#,
    );

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "[local when ALLOW_LOCAL_SEED == true]",
        ))
        .stdout(predicate::str::contains("[local?]"))
        .stdout(predicate::str::contains("string []").not());
}

#[test]
fn info_conditional_secret_with_two_rules_summarizes_issue_119() {
    // The suggested fix: multiple conditions render as a summary rather than
    // an unreadable inline list; detail stays with `check`/`validate`.
    let dir = write_schema(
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
  FLAG_A:
    optional: [local]
    format: boolean
  FLAG_B:
    optional: [local]
    format: boolean
  MULTI:
    required_when:
      - condition: "FLAG_A == true"
        stages: [local]
      - condition: "FLAG_B == true"
        stages: [local]
"#,
    );

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("[conditional: 2 rules]"))
        .stdout(predicate::str::contains("string []").not());
}

// ─── Review #122 F4: a mixed secret must not hide its conditions ────────

#[test]
fn info_mixed_secret_appends_conditional_count_issue_119() {
    // MIXED is required on local AND conditionally required on staging:
    // `info` must say so instead of showing a complete-looking `[local]`.
    let dir = write_schema(
        r#"
version: "1"
project:
  name: "repro"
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
  MIXED:
    required: [local]
    required_when:
      - condition: "DEPLOY == prod"
        stages: [staging]
"#,
    );

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("[local, +1 conditional]"));
}
