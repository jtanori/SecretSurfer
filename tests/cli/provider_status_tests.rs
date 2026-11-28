use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};

fn sw(dir: &TempDir) -> Command {
    let mut cmd = Command::cargo_bin("secretweaver").unwrap();
    cmd.current_dir(dir.path()).env_remove("CI");
    cmd
}

const SCHEMA: &str = r#"
version: "1"
project: { name: status }
stages:
  base:
    providers:
      - type: env_file
        path: .env.local
  prod:
    inherits_from: base
    providers:
      - type: github_actions
        repository: org/repo
        environment: prod
        token_env_var: TEST_STATUS_GITHUB
      - type: vercel
        project_id: prj_demo
        team_id: team_demo
        target: [production, preview]
        token_env_var: TEST_STATUS_VERCEL
secrets:
  SECRET:
    required: [base]
    provider_options:
      github_actions:
        scope: repository
        key_name: PROD_SECRET
"#;

#[test]
fn reports_each_instance_and_requires_remote_opt_in() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "SECRET=local-do-not-print\n").unwrap();
    let out = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--per-provider",
            "--format",
            "json",
        ])
        .env_remove("TEST_STATUS_GITHUB")
        .env_remove("TEST_STATUS_VERCEL")
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("local-do-not-print"));
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(report["providers"][0]["id"], "base:1");
    assert_eq!(
        report["providers"][0]["entries"][0]["scopes"][0]["presence"],
        "present"
    );
    assert_eq!(
        report["providers"][1]["entries"][0]["scopes"][0]["presence"],
        "unknown"
    );
    assert_eq!(report["providers"][2]["state"], "unknown");
}

#[test]
fn remote_status_is_scope_aware_and_never_reports_values() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/repos/org/repo/actions/secrets"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"total_count": 1, "secrets":[{"name":"PROD_SECRET"}]})))
            .mount(&server).await;
        Mock::given(method("GET")).and(path("/v10/projects/prj_demo/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"envs":[
                {"id":"id1","key":"SECRET","value":"remote-do-not-print","type":"sensitive","target":["production"]},
                {"id":"id2","key":"SECRET","value":"branch-do-not-print","type":"plain","target":["preview"],"gitBranch":"feature"}
            ]})))
            .mount(&server).await;
        server
    });
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "SECRET=local-do-not-print\n").unwrap();
    let output = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--per-provider",
            "--include-remote",
            "--format",
            "json",
        ])
        .env("TEST_STATUS_GITHUB", "test-gh-token")
        .env("TEST_STATUS_VERCEL", "test-vercel-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("do-not-print"));
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["complete"], true);
    let gh = &report["providers"][1]["entries"][0]["scopes"][0];
    assert_eq!(gh["scope"], "repository");
    assert_eq!(gh["presence"], "present");
    assert!(gh["value_status"]
        .as_str()
        .unwrap()
        .contains("does not return"));
    let scopes = report["providers"][2]["entries"][0]["scopes"]
        .as_array()
        .unwrap();
    assert_eq!(scopes[0]["scope"], "production");
    assert_eq!(scopes[0]["presence"], "present");
    assert_eq!(scopes[1]["scope"], "preview");
    assert_eq!(scopes[1]["presence"], "missing");
}

#[test]
fn denied_and_truncated_responses_are_unknown_not_missing() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/org/repo/actions/secrets"))
            .respond_with(ResponseTemplate::new(403).set_body_string("secret-token-do-not-print"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_demo/env"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"envs":[],"pagination":{"next":123}})),
            )
            .mount(&server)
            .await;
        server
    });
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();
    let output = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--per-provider",
            "--include-remote",
            "--format",
            "json",
        ])
        .env("TEST_STATUS_GITHUB", "test-gh-token")
        .env("TEST_STATUS_VERCEL", "test-vercel-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .assert()
        .failure()
        .stderr(predicate::str::contains("secret-token-do-not-print").not())
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["providers"][1]["entries"][0]["scopes"][0]["presence"],
        "unknown"
    );
    assert_eq!(
        report["providers"][2]["entries"][0]["scopes"][0]["presence"],
        "unknown"
    );
}

#[test]
fn ambiguous_vercel_target_and_incomplete_github_page_are_unknown() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/org/repo/actions/secrets"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({"total_count": 2, "secrets":[{"name":"PROD_SECRET"}]}),
            ))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_demo/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"envs":[
                    {"id":"id1","key":"SECRET","target":["production"]},
                    {"id":"id2","key":"SECRET","target":["production"]}
                ]})),
            )
            .mount(&server)
            .await;
        server
    });
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();
    let output = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--per-provider",
            "--include-remote",
            "--format",
            "json",
        ])
        .env("TEST_STATUS_GITHUB", "test-gh-token")
        .env("TEST_STATUS_VERCEL", "test-vercel-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        report["providers"][1]["entries"][0]["scopes"][0]["presence"],
        "unknown"
    );
    assert_eq!(
        report["providers"][2]["entries"][0]["scopes"][0]["presence"],
        "unknown"
    );
    assert_eq!(
        report["providers"][2]["entries"][0]["scopes"][1]["presence"],
        "missing"
    );
}

#[test]
fn conflicting_vercel_pagination_flags_do_not_imply_absence() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/org/repo/actions/secrets"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"total_count": 0, "secrets":[]})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_demo/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({"envs":[], "has_next_page":false, "hasNextPage":true}),
            ))
            .mount(&server)
            .await;
        server
    });
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();
    let output = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--per-provider",
            "--include-remote",
            "--format",
            "json",
        ])
        .env("TEST_STATUS_GITHUB", "test-gh-token")
        .env("TEST_STATUS_VERCEL", "test-vercel-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        report["providers"][2]["entries"][0]["scopes"][0]["presence"],
        "unknown"
    );
}

#[test]
fn doctor_opt_in_checks_only_project_connectivity_and_reports_permissions_unknown() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/org/repo"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_demo"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        server
    });
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "SECRET=hidden\n").unwrap();
    let output = sw(&dir)
        .args([
            "doctor",
            "--stage",
            "prod",
            "--check-remotes",
            "--format",
            "json",
        ])
        .env("TEST_STATUS_GITHUB", "test-gh-token")
        .env("TEST_STATUS_VERCEL", "test-vercel-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("test-gh-token") && !text.contains("test-vercel-token"));
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result["remote_checks"].as_array().unwrap().len(), 2);
    assert_eq!(result["remote_checks"][0]["status"], "reachable");
    assert!(result["remote_checks"][0]["detail"]
        .as_str()
        .unwrap()
        .contains("permissions remain unknown"));
    assert_eq!(result["configured_providers"][0]["id"], "base:1");
    let requests = rt.block_on(server.received_requests()).unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests
        .iter()
        .all(|request| request.method.as_str() == "GET"));
}

#[test]
fn doctor_default_makes_no_remote_requests_even_with_credentials() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();
    sw(&dir)
        .args(["doctor", "--stage", "prod", "--format", "json"])
        .env("TEST_STATUS_GITHUB", "test-gh-token")
        .env("TEST_STATUS_VERCEL", "test-vercel-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .env("SW_VERCEL_API_URL", server.uri())
        .assert()
        .success();
    assert!(rt.block_on(server.received_requests()).unwrap().is_empty());
}

#[test]
fn doctor_failed_remote_is_unknown_and_nonzero() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();
    let output = sw(&dir)
        .args([
            "doctor",
            "--stage",
            "prod",
            "--check-remotes",
            "--format",
            "json",
        ])
        .env_remove("TEST_STATUS_GITHUB")
        .env_remove("TEST_STATUS_VERCEL")
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["passed"], false);
    assert_eq!(report["remote_checks"][0]["status"], "unknown");
    assert_eq!(report["remote_checks"][1]["status"], "unknown");
}

#[cfg(unix)]
#[test]
fn shell_providers_are_never_executed_for_status() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: { name: status }
stages:
  local:
    providers:
      - type: shell
        name: shell
        push_command: 'touch executed'
        pull_command: 'touch executed'
        list_command: 'touch executed'
secrets:
  KEY: { required: [local] }
"#,
    )
    .unwrap();
    sw(&dir)
        .args([
            "diff",
            "--stage",
            "local",
            "--per-provider",
            "--include-remote",
        ])
        .assert()
        .failure()
        .stdout(predicate::str::contains("shell commands are never run"));
    sw(&dir)
        .args(["doctor", "--stage", "local", "--check-remotes"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Not executed"));
    assert!(!dir.path().join("executed").exists());
}
