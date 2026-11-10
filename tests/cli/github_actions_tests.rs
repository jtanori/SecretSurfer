//! CLI-level tests for the GitHub Actions provider.
//!
//! These never touch the network: dry-run constructs no provider, and the
//! pull guard trips before any HTTP call. Wire-level behavior (encryption,
//! scope endpoints, error mapping) lives in src/providers/github_actions.rs
//! unit tests with a mock HTTP server.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

const SCHEMA: &str = r#"
version: "1"
project:
  name: "test"
stages:
  production:
    providers:
      - type: github_actions
        repository: "org/repo"
        environment: "production"
secrets:
  PROD_DATABASE_URL:
    required: [production]
    provider_options:
      github_actions:
        scope: environment
        key_name: PROD_DB_URL
  REPO_SETTING:
    required: [production]
    provider_options:
      github_actions:
        scope: repository
  PLAIN_SECRET:
    required: [production]
"#;

fn setup() -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(
        dir.path().join("source.env"),
        "PROD_DATABASE_URL=postgres://x\nREPO_SETTING=a\nPLAIN_SECRET=b\n",
    )
    .unwrap();
    dir
}

#[test]
fn gha_dry_run_prints_scoped_plan_without_credentials() {
    let dir = setup();
    sw().arg("push")
        .arg("--stage")
        .arg("production")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("--dry-run")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("GITHUB_TOKEN")
        .assert()
        .success()
        .stdout(predicate::str::contains("[DRY RUN]"))
        .stdout(predicate::str::contains("PROD_DATABASE_URL"))
        .stdout(predicate::str::contains(
            "environment 'production' · PROD_DB_URL",
        ))
        .stdout(predicate::str::contains("repository · REPO_SETTING"))
        .stdout(predicate::str::contains(
            "environment 'production' · PLAIN_SECRET",
        ));
}

#[test]
fn gha_push_without_token_fails_with_actionable_error() {
    let dir = setup();
    sw().arg("push")
        .arg("--stage")
        .arg("production")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("GITHUB_TOKEN")
        .assert()
        .failure()
        .stderr(predicate::str::contains("GITHUB_TOKEN"))
        .stderr(predicate::str::contains("Secrets (read and write)"));
}

#[test]
fn pull_from_gha_stage_is_rejected_with_guidance() {
    let dir = setup();
    sw().arg("pull")
        .arg("--stage")
        .arg("production")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        // A token must be present so provider construction succeeds — the
        // write-only guard must fire before any network call.
        .env("GITHUB_TOKEN", "test-token")
        .assert()
        .failure()
        .stderr(predicate::str::contains("write-only"));
}
