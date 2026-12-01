use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

const SCHEMA: &str = r#"# important comment
version: "1"
project: {name: example}
stages:
  base:
    providers:
      - {type: env_file, path: .env.base}
      - {type: github_actions, repository: owner/repo, environment: prod}
  local:
    inherits_from: base
    providers:
      - {type: shell, name: helper, push_command: 'touch executed', pull_command: 'touch executed', list_command: 'touch executed'}
secrets:
  FIRST:
    required: [base]
    default: {base: "synthetic-secret-value"}
  SECOND: {optional: [local]}
"#;

#[test]
fn preview_is_local_names_only_and_preserves_original() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("GITHUB_TOKEN")
        .args(["migrate-routing", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("synthetic-secret-value"));
    assert!(!text.contains("touch executed"));
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["applied"], false);
    assert_eq!(report["providers"].as_array().unwrap().len(), 3);
    let child = report["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == "local")
        .unwrap();
    assert_eq!(
        child["providers"],
        serde_json::json!(["provider-1", "provider-2", "provider-3"])
    );
    assert_eq!(child["routes"][0]["destinations"], child["providers"]);
    assert!(!dir.path().join("executed").exists());
    assert!(!dir.path().join(".env.base").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        SCHEMA
    );
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .arg("migrate-routing")
        .assert()
        .success()
        .stdout(predicate::str::contains("Preview only"))
        .stdout(predicate::str::contains("synthetic-secret-value").not());
}

#[test]
fn choosing_destinations_requires_an_interactive_human_terminal() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    for extra in [vec![], vec!["--ci"], vec!["--format", "json"]] {
        let mut command = Command::cargo_bin("secretweaver").unwrap();
        command
            .current_dir(dir.path())
            .arg("migrate-routing")
            .arg("--choose-destinations")
            .args(extra)
            .write_stdin("none\n");
        command
            .assert()
            .failure()
            .stderr(predicate::str::contains("requires a terminal"))
            .stderr(predicate::str::contains("synthetic-secret-value").not());
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        SCHEMA
    );
    assert!(!dir.path().join("executed").exists());
}

#[test]
fn invalid_schema_is_refused_without_echoing_values() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        "synthetic-secret-value: [\n",
    )
    .unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .arg("migrate-routing")
        .assert()
        .failure()
        .stderr(predicate::str::contains("synthetic-secret-value").not());
}
