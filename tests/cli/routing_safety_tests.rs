use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;
use wiremock::MockServer;

#[test]
fn routed_schema_allows_names_only_dry_run_but_no_writes() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("input.env"), "KEY=synthetic-value\n").unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, id: destination, path: output.env}
secrets:
  KEY: {required: [local]}
routing:
  version: "1"
  stages:
    local:
      KEY: []
"#,
    )
    .unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .args([
            "push",
            "--stage",
            "local",
            "--from",
            "input.env",
            "--dry-run",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("no destinations (explicit)"))
        .stdout(predicate::str::contains("synthetic-value").not());
    for args in [
        vec!["push", "--stage", "local", "--from", "input.env"],
        vec![
            "push",
            "--stage",
            "local",
            "--from",
            "input.env",
            "--allow-undeclared",
        ],
        vec![
            "push",
            "--stage",
            "local",
            "--from",
            "input.env",
            "--dry-run",
            "--allow-undeclared",
        ],
    ] {
        Command::cargo_bin("secretweaver")
            .unwrap()
            .current_dir(dir.path())
            .args(args)
            .assert()
            .failure();
        assert!(!dir.path().join("output.env").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("input.env")).unwrap(),
            "KEY=synthetic-value\n"
        );
    }
}

#[test]
fn routed_preview_shows_exact_selected_instances_without_contacting_providers() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("input.env"),
        "KEY=synthetic-private-value\nEMPTY=\n",
    )
    .unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), r#"
version: "1"
project: {name: example}
stages:
  base:
    providers:
      - {type: env_file, id: local-file, path: output.env}
      - {type: github_actions, id: gha, repository: owner/repo, environment: staging}
  child:
    inherits_from: base
    providers:
      - {type: vercel, id: cloud, project_id: prj_1, team_id: team_1, target: [preview]}
      - {type: shell, id: adapter, name: helper, push_command: 'touch executed', pull_command: 'touch executed', list_command: 'touch executed'}
secrets:
  KEY:
    required: [base]
    provider_options:
      github_actions: {scope: repository, key_name: ALIAS}
  EMPTY: {optional: [child]}
routing:
  version: "1"
  stages:
    base:
      KEY: [local-file]
    child:
      KEY: [gha, cloud]
      EMPTY: []
"#).unwrap();
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env("GITHUB_TOKEN", "synthetic-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .args([
            "push",
            "--stage",
            "child",
            "--from",
            "input.env",
            "--dry-run",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(
        text.contains("[gha] GitHub repository owner/repo / repository / key ALIAS"),
        "{text}"
    );
    assert!(
        text.contains("[cloud] Vercel project prj_1 / team team_1 / targets preview"),
        "{text}"
    );
    assert!(text.contains("EMPTY → no destinations (explicit)"));
    assert!(text.contains("EMPTY: empty source value; would not be written"));
    assert!(text.contains("Routed writes are not enabled"));
    assert!(!text.contains("synthetic-private-value"));
    assert!(!text.contains("synthetic-token"));
    assert!(!text.contains("[local-file]"));
    assert!(!text.contains("[adapter]"));
    assert!(!dir.path().join("output.env").exists());
    assert!(!dir.path().join("executed").exists());
    assert!(rt.block_on(server.received_requests()).unwrap().is_empty());
}

#[test]
fn routed_preview_warns_about_overlap_but_does_not_claim_completeness() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("input.env"), "KEY=synthetic-value\n").unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, id: one, path: output.env}
      - {type: env_file, id: two, path: output.env}
secrets:
  KEY: {required: [local]}
routing:
  version: "1"
  stages:
    local:
      KEY: [one, two]
"#,
    )
    .unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .args([
            "push",
            "--stage",
            "local",
            "--from",
            "input.env",
            "--dry-run",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Possible overlapping destination: KEY [one] / KEY [two]",
        ))
        .stdout(predicate::str::contains(
            "Missing overlap warnings do not prove targets distinct",
        ))
        .stdout(predicate::str::contains("synthetic-value").not());
    assert!(!dir.path().join("output.env").exists());
}

#[cfg(unix)]
#[test]
fn routed_preview_refuses_symlink_input() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, id: destination, path: output.env}
secrets:
  KEY: {required: [local]}
routing:
  version: "1"
  stages:
    local:
      KEY: [destination]
"#,
    )
    .unwrap();
    fs::write(dir.path().join("private.env"), "KEY=synthetic-value\n").unwrap();
    symlink("private.env", dir.path().join("link.env")).unwrap();
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .args([
            "push",
            "--stage",
            "local",
            "--from",
            "link.env",
            "--dry-run",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("synthetic-value").not());
    assert!(!dir.path().join("output.env").exists());
}

#[test]
fn routed_preview_rejects_bad_inputs_and_never_writes() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, id: destination, path: output.env}
secrets:
  KEY: {required: [local]}
  OUTSIDE: {}
routing:
  version: "1"
  stages:
    local:
      KEY: [destination]
"#,
    )
    .unwrap();
    for input in [
        "KEY=valid\nUNKNOWN=synthetic-secret\n",
        "KEY=valid\nOUTSIDE=synthetic-secret\n",
        "KEY=one\nKEY=synthetic-secret\n",
    ] {
        fs::write(dir.path().join("input.env"), input).unwrap();
        Command::cargo_bin("secretweaver")
            .unwrap()
            .current_dir(dir.path())
            .args([
                "push",
                "--stage",
                "local",
                "--from",
                "input.env",
                "--dry-run",
            ])
            .assert()
            .failure()
            .stderr(predicate::str::contains("synthetic-secret").not());
    }
    Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .args(["push", "--stage", "local", "--dry-run"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("requires an explicit --from"));
    assert!(!dir.path().join("output.env").exists());
}

#[test]
fn routed_preview_classifies_masks_and_empty_values_without_touching_targets() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let dir = TempDir::new().unwrap();
    let yaml = r#"
version: "1"
project: {name: example}
stages:
  dev:
    providers:
      - {type: github_actions, id: gh, repository: owner/repo}
      - {type: env_file, id: file, path: output.env}
secrets:
  GOOD: {required: [dev]}
  MASK: {optional: [dev]}
  EMPTY: {optional: [dev]}
routing:
  version: "1"
  stages:
    dev: {GOOD: [gh], MASK: [gh], EMPTY: [file]}
"#;
    let input = "GOOD=synthetic-secret-value\nMASK=\" **** \"\nEMPTY=\n";
    fs::write(dir.path().join("secretweaver.yaml"), yaml).unwrap();
    fs::write(dir.path().join("input.env"), input).unwrap();
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env("GITHUB_TOKEN", "synthetic-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .args(["push", "--stage", "dev", "--from", "input.env", "--dry-run"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("MASK: masked source value; would not be written"));
    assert!(text.contains("EMPTY: empty source value; would not be written"));
    assert!(!text.contains("synthetic-secret-value"));
    assert!(!text.contains("synthetic-token"));
    assert!(!text.contains("****"));
    assert!(rt.block_on(server.received_requests()).unwrap().is_empty());
    assert!(!dir.path().join("output.env").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        yaml
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("input.env")).unwrap(),
        input
    );
}

#[test]
fn routed_preview_reports_bad_source_values_without_leaking_or_writing() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let dir = TempDir::new().unwrap();
    let yaml = r#"
version: "1"
project: {name: example}
stages:
  dev:
    providers:
      - {type: github_actions, id: gh, repository: owner/repo}
      - {type: env_file, id: local, path: output.env}
secrets:
  BAD: {required: [dev], format: integer, pattern: '^synthetic-pattern$'}
  VALID: {optional: [dev], format: integer}
  OMIT: {optional: [dev], format: integer}
routing:
  version: "1"
  stages:
    dev: {BAD: [gh], VALID: [local], OMIT: []}
"#;
    let input = "BAD=synthetic-private-value\nVALID=123\nOMIT=ignored-value\n";
    fs::write(dir.path().join("secretweaver.yaml"), yaml).unwrap();
    fs::write(dir.path().join("input.env"), input).unwrap();
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env("GITHUB_TOKEN", "synthetic-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .args(["push", "--stage", "dev", "--from", "input.env", "--dry-run"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains(
        "BAD: source fails declared per-value checks (format, pattern); not write-ready"
    ));
    assert!(!text.contains("VALID: source fails"));
    assert!(!text.contains("OMIT: source fails"));
    assert!(!text.contains("synthetic-private-value"));
    assert!(!text.contains("synthetic-pattern"));
    assert!(!text.contains("synthetic-token"));
    assert!(text.contains(
        "Stage requirements, provider configuration and actual Vercel impact were not verified"
    ));
    assert!(rt.block_on(server.received_requests()).unwrap().is_empty());
    assert!(!dir.path().join("output.env").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        yaml
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("input.env")).unwrap(),
        input
    );
}
