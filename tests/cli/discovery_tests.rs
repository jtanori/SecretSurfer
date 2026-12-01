use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;
use wiremock::MockServer;

const SCHEMA: &str = r#"
version: "1"
project: {name: demo}
stages:
  base:
    providers:
      - {type: github_actions, repository: owner/repo, environment: staging, token_env_var: TEST_DISCOVER_GITHUB}
      - {type: shell, name: helper, push_command: 'touch executed', pull_command: 'touch executed', list_command: 'touch executed'}
  prod:
    inherits_from: base
    providers:
      - {type: vercel, project_id: prj_1, team_id: team_1, target: [production, preview], token_env_var: TEST_DISCOVER_VERCEL}
secrets:
  KEY: {required: [base], default: {base: synthetic_private}}
"#;

#[test]
fn preview_and_non_terminal_choice_never_contact_provider() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    let mut command = Command::cargo_bin("secretweaver").unwrap();
    let output = command
        .current_dir(dir.path())
        .env_remove("CI")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .env("TEST_DISCOVER_GITHUB", "synthetic-token-gh")
        .env("TEST_DISCOVER_VERCEL", "synthetic-token-vc")
        .args(["discover", "--stage", "prod", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("synthetic"));
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result["contacted"], false);
    let choices = result["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 4);
    assert_eq!(choices[0]["id"], "base:1");
    assert_eq!(choices[0]["scope"], "repository");
    assert_eq!(choices[1]["scope"], "environment");
    assert_eq!(choices[2]["id"], "prod:1");
    assert_eq!(choices[2]["scope"], "production");
    assert_eq!(choices[3]["scope"], "preview");
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("CI")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .args(["discover", "--stage", "prod", "--choose"])
        .write_stdin("1\ny\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("terminal"));
    assert!(rt.block_on(server.received_requests()).unwrap().is_empty());
    assert!(!dir.path().join("executed").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        SCHEMA
    );
}

#[test]
fn unsafe_api_bases_are_rejected_without_echoing_credentials() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    for base in [
        "https://token:synthetic-password@example.com",
        "https://example.com/?token=synthetic-password",
        "http://example.com",
        "garbage",
    ] {
        Command::cargo_bin("secretweaver")
            .unwrap()
            .current_dir(dir.path())
            .env_remove("CI")
            .env("SW_GITHUB_API_URL", base)
            .args(["discover", "--stage", "prod"])
            .assert()
            .failure()
            .stderr(predicate::str::contains("synthetic-password").not());
    }
}

#[test]
fn routed_schema_and_ci_selection_fail_without_network() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("CI")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .args(["--ci", "discover", "--stage", "prod", "--choose"])
        .assert()
        .failure();
    let routed = SCHEMA.replace(
        "type: github_actions, repository",
        "type: github_actions, id: gh, repository",
    ) + "\nrouting: {version: \"1\", stages: {base: {}, prod: {}}}\n";
    fs::write(dir.path().join("secretweaver.yaml"), routed).unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("CI")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .args(["discover", "--stage", "prod"])
        .assert()
        .failure();
    assert!(rt.block_on(server.received_requests()).unwrap().is_empty());
}

#[test]
fn api_base_containing_the_selected_token_is_never_echoed() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("CI")
        .env(
            "SW_GITHUB_API_URL",
            "https://example.com/synthetic-password/api",
        )
        .env("TEST_DISCOVER_GITHUB", "synthetic-password")
        .args(["discover", "--stage", "prod"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("synthetic-password").not())
        .stdout(predicate::str::contains("synthetic-password").not());
}
