use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn setup(schema: &str, env_name: &str, env_content: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(env_name), env_content).unwrap();
    dir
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
  DB_URL:
    required: [local]
    format: url
  API_KEY:
    required: [local]
    min_length: 8
  LOG_LEVEL:
    required: [local]
    format: enum
    enum_values: [debug, info, warn, error]
  OPTIONAL_KEY:
    optional: [local]
"#;

#[test]
fn validate_all_pass() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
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
fn validate_missing_required_fails() {
    let env = "DB_URL=postgresql://localhost/db\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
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
fn validate_invalid_url_format() {
    let env = "DB_URL=not-a-url\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("DB_URL"));
}

#[test]
fn validate_invalid_enum() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=verbose\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("LOG_LEVEL"));
}

#[test]
fn validate_too_short() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=short\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn validate_optional_missing_still_passes() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=info\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();
}

#[test]
fn validate_unknown_stage_fails() {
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
secrets: {}
"#,
    )
    .unwrap();

    sw()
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
fn validate_ci_json_output() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    let output = sw()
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
    assert_eq!(json["passed"].as_bool(), Some(true));
    assert_eq!(json["errors"].as_i64(), Some(0));
    assert_eq!(json["stage"].as_str(), Some("local"));
}

#[test]
fn validate_github_actions_format_emits_annotations() {
    let env = "LOG_LEVEL=debug\n"; // DB_URL and API_KEY missing
    let dir = setup(SCHEMA, ".env.local", env);

    let output = sw()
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
    assert!(
        stdout.contains("::error"),
        "expected GitHub Actions error annotations, got: {stdout}"
    );
    assert!(!output.status.success());
}

#[test]
fn strict_mode_fails_on_warnings_too() {
    // PARENT is optional and absent, so REQUIRED CHILD is only *skipped*,
    // which is a warning — not an error. --strict must turn it into a
    // failure while a normal run passes.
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
    optional: [local]
  CHILD:
    required: [local]
    depends_on: [PARENT]
"#;
    let env = ""; // nothing set: CHILD skipped (warning), no errors
    let dir = setup(schema, ".env.local", env);

    // Without --strict: passes (warnings allowed).
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    // With --strict: fails (warnings treated as errors).
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--strict")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}
