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
