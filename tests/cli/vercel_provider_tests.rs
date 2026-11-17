//! Vercel provider end-to-end through the CLI (issue #13).
//!
//! `check_vercel_fields_and_unknown_rejection` pins the AC that `check`
//! accepts `token_env_var` and still rejects unknown fields (ADR-0012).

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn pull_leaves_out_values_the_api_withholds() {
    // F1: `pull` must never write the masked placeholder into the output
    // file — the next `push` would PATCH it over the real secret. A value
    // the API withholds (e.g. a `sensitive` record) is skipped with a
    // warning instead.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e1", "key": "PLAIN", "value": "readable", "type": "plain",
                         "target": ["production"]},
                        {"id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let out_file = dir.path().join("pulled.env");
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-pull-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PULL"
secrets:
  PLAIN:
    required: [production]
  WITHHELD:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "pull",
        "--stage",
        "production",
        "--output",
        out_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PULL", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("not pulled"))
    .stdout(predicate::str::contains("WITHHELD"));

    let content = fs::read_to_string(&out_file).unwrap();
    assert!(content.contains("PLAIN=readable"), "{content}");
    assert!(!content.contains("****"), "placeholder written: {content}");
    assert!(
        !content.contains("WITHHELD"),
        "withheld key written: {content}"
    );
}

#[test]
fn check_vercel_fields_and_unknown_rejection() {
    let dir = TempDir::new().unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");

    // `check` accepts project_id, team_id, target and token_env_var.
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-fields"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        team_id: "team_1"
        target: ["production", "preview"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI"
secrets:
  MY_SECRET:
    description: "A test secret"
    required: [production]
    sensitive: true
"#,
    )
    .unwrap();
    sw().args(["-c", schema_path.to_str().unwrap(), "check"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Schema is valid"));

    // ...and still rejects unknown fields (ADR-0012).
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-fields"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        bogus_field: "nope"
secrets:
  MY_SECRET:
    description: "A test secret"
    required: [production]
    sensitive: true
"#,
    )
    .unwrap();
    sw().args(["-c", schema_path.to_str().unwrap(), "check"])
        .assert()
        .failure()
        .stdout(predicate::str::contains("bogus_field"));
}
