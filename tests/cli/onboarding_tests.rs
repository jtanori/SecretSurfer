use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw(dir: &TempDir) -> Command {
    let mut cmd = Command::cargo_bin("secretweaver").unwrap();
    cmd.current_dir(dir.path());
    cmd.env_remove("CI");
    cmd
}

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: { name: test }
stages:
  base:
    providers:
      - type: env_file
        path: .env.local
  local:
    inherits_from: base
    providers:
      - type: github_actions
        repository: owner/repo
secrets:
  BASE:
    required: [base]
    default: {base: "not-for-example"}
    example: "not-for-example-either"
  OPTIONAL:
    optional: [local]
  CONDITIONAL:
    required_when:
      - condition: "BASE exists"
        stages: [base]
  OTHER:
    required: []
"#,
    )
    .unwrap();
    dir
}

#[test]
fn example_previews_inherited_and_conditional_names_without_values() {
    let dir = fixture();
    fs::write(dir.path().join(".env.local"), "BASE=actual-local-value\n").unwrap();
    sw(&dir)
        .args(["example", "--stage", "local"])
        .assert()
        .success()
        .stdout("BASE=\nOPTIONAL=\nCONDITIONAL=\n")
        .stderr(predicate::str::contains("Preview only"));
    assert!(!dir.path().join(".env.example").exists());
}

#[test]
fn example_write_is_explicit_and_never_overwrites() {
    let dir = fixture();
    sw(&dir)
        .args(["example", "--stage", "local", "--write"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.example")).unwrap(),
        "BASE=\nOPTIONAL=\nCONDITIONAL=\n"
    );
    fs::write(dir.path().join(".env.example"), "DO_NOT_REPLACE=existing\n").unwrap();
    sw(&dir)
        .args(["example", "--stage", "local", "--write"])
        .assert()
        .failure();
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.example")).unwrap(),
        "DO_NOT_REPLACE=existing\n"
    );
}

#[test]
fn example_refuses_to_create_configured_secret_file() {
    let dir = fixture();
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--write",
            "--output",
            ".env.local",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("configured secret file"));
    assert!(!dir.path().join(".env.local").exists());
}

#[cfg(unix)]
#[test]
fn example_new_file_has_restrictive_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture();
    sw(&dir)
        .args(["example", "--stage", "local", "--write"])
        .assert()
        .success();
    let mode = fs::metadata(dir.path().join(".env.example"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0);
}

#[cfg(unix)]
#[test]
fn example_refuses_symlink_destination() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    symlink("victim", dir.path().join(".env.example")).unwrap();
    sw(&dir)
        .args(["example", "--stage", "local", "--write"])
        .assert()
        .failure();
    assert!(!dir.path().join("victim").exists());
}

#[cfg(unix)]
#[test]
fn example_refuses_symlink_parent() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    fs::create_dir(dir.path().join("real")).unwrap();
    symlink("real", dir.path().join("link")).unwrap();
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--write",
            "--output",
            "link/example",
        ])
        .assert()
        .failure();
    assert!(!dir.path().join("real/example").exists());
}

#[test]
fn example_refuses_parent_components() {
    let dir = fixture();
    fs::create_dir(dir.path().join("subdir")).unwrap();
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--write",
            "--output",
            "subdir/../example",
        ])
        .assert()
        .failure();
    assert!(!dir.path().join("example").exists());
}

#[test]
fn example_rejects_bad_key_and_unknown_stage_without_writes() {
    let dir = fixture();
    sw(&dir)
        .args(["example", "--stage", "missing", "--write"])
        .assert()
        .failure();
    let file = dir.path().join("secretweaver.yaml");
    let contents = fs::read_to_string(&file)
        .unwrap()
        .replace("  BASE:\n", "  'BAD=KEY':\n");
    fs::write(file, contents).unwrap();
    sw(&dir)
        .args(["example", "--stage", "local", "--write"])
        .assert()
        .failure();
    assert!(!dir.path().join(".env.example").exists());
}

#[test]
fn doctor_is_local_only_and_reports_remote_as_unknown() {
    let dir = fixture();
    let output = sw(&dir)
        .args(["doctor", "--stage", "local", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["passed"], true);
    let rows = json["checks"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|v| v["check"] == "GitHub Actions" && v["status"] == "unknown"));
    assert!(rows
        .iter()
        .any(|v| v["check"] == "local file" && v["status"] == "warning"));
    assert!(!dir.path().join(".env.local").exists());
}

#[test]
fn doctor_reports_bad_stage_and_bad_schema_as_failure_in_json() {
    let dir = fixture();
    let output = sw(&dir)
        .args(["doctor", "--stage", "absent", "--format", "json"])
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output).unwrap()["passed"],
        false
    );
    fs::write(
        dir.path().join("secretweaver.yaml"),
        "sensitive-invalid-schema: value-that-must-not-be-printed\n",
    )
    .unwrap();
    sw(&dir)
        .args(["doctor", "--stage", "local", "--format", "json"])
        .assert()
        .failure()
        .stdout(predicate::str::contains("value-that-must-not-be-printed").not());
    sw(&dir)
        .args(["example", "--stage", "local", "--write"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("value-that-must-not-be-printed").not());
}

#[cfg(unix)]
#[test]
fn doctor_never_runs_shell_adapter_commands() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: { name: test }
stages:
  local:
    providers:
      - type: shell
        name: untrusted
        push_command: 'touch executed'
        pull_command: 'touch executed'
        list_command: 'touch executed'
        check_command: 'touch executed'
secrets: {}
"#,
    )
    .unwrap();
    sw(&dir)
        .args(["doctor", "--stage", "local"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Not executed"));
    assert!(!dir.path().join("executed").exists());
}
