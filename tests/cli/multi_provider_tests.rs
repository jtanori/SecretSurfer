//! Multi-provider stages (issue #15, FR-PRV-7): the four acceptance
//! tests from the completion plan, plus a pin that `pull` never reads a
//! write-only provider.
//!
//! `validate`, `list` and `diff` go through the orchestrator's merged
//! view: child providers override base providers, write-only providers
//! contribute masked placeholders.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn write(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
}

#[test]
fn multi_provider_inheritance() {
    let schema = r#"
version: "1"
project:
  name: "multi"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  child:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.child"
secrets:
  SHARED_KEY:
    required: [child]
  BASE_ONLY:
    required: [base]
  CHILD_ONLY:
    required: [child]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);
    write(
        &dir.path().join(".env.base"),
        "SHARED_KEY=from_base\nBASE_ONLY=b\n",
    );
    write(
        &dir.path().join(".env.child"),
        "SHARED_KEY=from_child\nCHILD_ONLY=c\n",
    );

    sw().arg("validate")
        .arg("--stage")
        .arg("child")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("SHARED_KEY"))
        .stdout(predicate::str::contains("CHILD_ONLY"));
}

#[test]
fn multi_provider_diff() {
    let schema = r#"
version: "1"
project:
  name: "diff"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  MISSING_KEY:
    required: [local]
  EXTRA_CHECK:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);
    write(
        &dir.path().join(".env.local"),
        "EXTRA_CHECK=1\nEXTRA_KEY=2\n",
    );

    sw().arg("diff")
        .arg("--stage")
        .arg("local")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("MISSING_KEY"))
        .stdout(predicate::str::contains("EXTRA_KEY"));
}

#[test]
fn info_shows_inheritance() {
    let schema = r#"
version: "1"
project:
  name: "info"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  prod:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.prod"
secrets:
  API_KEY:
    required: [prod]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);

    sw().arg("info")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("base"))
        .stdout(predicate::str::contains("prod"))
        .stdout(predicate::str::contains("← base"))
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn check_json_output() {
    let schema = r#"
version: "1"
project:
  name: "json-test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  API_KEY:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);

    sw().arg("check")
        .arg("--format")
        .arg("json")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("\"valid\": true"))
        .stdout(predicate::str::contains("\"project\": \"json-test\""));
}

#[test]
fn pull_merges_readable_providers_child_overrides_base() {
    let schema = r#"
version: "1"
project:
  name: "pull-merge"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  child:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.child"
secrets:
  SHARED_KEY:
    required: [child]
  BASE_ONLY:
    required: [base]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);
    write(
        &dir.path().join(".env.base"),
        "SHARED_KEY=from_base\nBASE_ONLY=b\n",
    );
    write(&dir.path().join(".env.child"), "SHARED_KEY=from_child\n");

    sw().arg("pull")
        .arg("--stage")
        .arg("child")
        .arg("--output")
        .arg(dir.path().join(".env.out"))
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    // The merged view: the child's value overrides the base's.
    let out = fs::read_to_string(dir.path().join(".env.out")).unwrap();
    assert!(out.contains("SHARED_KEY=from_child"), "got: {out}");
    assert!(out.contains("BASE_ONLY=b"), "got: {out}");
}

#[test]
fn pull_never_reads_write_only_providers() {
    // The github_actions provider must contribute nothing to `pull` —
    // values are write-only. The fake token is enough to construct the
    // provider; any attempt to read would fail loudly (or hang offline).
    let schema = r#"
version: "1"
project:
  name: "pull-wo"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
      - type: github_actions
        repository: "org/repo"
secrets:
  ENV_KEY:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);
    write(&dir.path().join(".env.local"), "ENV_KEY=local_value\n");

    sw().arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("--output")
        .arg(dir.path().join(".env.out"))
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .env("GITHUB_TOKEN", "test-token")
        .assert()
        .success();

    let out = fs::read_to_string(dir.path().join(".env.out")).unwrap();
    assert!(out.contains("ENV_KEY=local_value"), "got: {out}");
}

/// A provider that cannot be constructed must not turn a read command into a
/// silent pass: `validate` and `diff` fail, naming every skipped provider
/// (FR-PRV-7: "skipped with a warning that names it").
#[test]
fn skipped_provider_fails_validate_and_diff_by_name() {
    let schema = r#"
version: "1"
project:
  name: "skipped"
stages:
  mixed:
    providers:
      - type: env_file
        path: ".env.local"
      - type: github_actions
        repository: "org/repo"
secrets:
  PRESENT_KEY:
    required: [mixed]
  ONLY_IN_GHA:
    required: [mixed]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);
    write(&dir.path().join(".env.local"), "PRESENT_KEY=here\n");

    // No GITHUB_TOKEN: the github_actions provider cannot be constructed, so
    // ONLY_IN_GHA's real state is unknown and the report would be incomplete.
    for command in ["validate", "diff"] {
        sw().arg(command)
            .arg("--stage")
            .arg("mixed")
            .arg("--config")
            .arg(dir.path().join("secretweaver.yaml"))
            .env_remove("GITHUB_TOKEN")
            .assert()
            .failure()
            .code(1)
            .stderr(predicate::str::contains(
                "github_actions (org/repo/repository)",
            ))
            .stderr(predicate::str::contains("incomplete"));
    }

    // `pull` would write an incomplete file if it ignored the skip.
    sw().arg("pull")
        .arg("--stage")
        .arg("mixed")
        .arg("--output")
        .arg(dir.path().join(".env.out"))
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("GITHUB_TOKEN")
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("incomplete"));
    assert!(!dir.path().join(".env.out").exists());

    // `list` keeps its stdout table but says plainly what is missing.
    sw().arg("list")
        .arg("--stage")
        .arg("mixed")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("GITHUB_TOKEN")
        .assert()
        .success()
        .stderr(predicate::str::contains("incomplete"))
        .stdout(predicate::str::contains("PRESENT_KEY"));
}

/// `push` must not report success while a provider was skipped (it would
/// otherwise print `Done! N secrets pushed.` after writing only some of the
/// targets). The dry-run plan stays credential-free, so it names every
/// configured provider — including one a real push will have to skip.
#[test]
fn skipped_provider_fails_push_and_is_absent_from_the_dry_run_plan() {
    let schema = r#"
version: "1"
project:
  name: "skipped-push"
stages:
  mixed:
    providers:
      - type: env_file
        path: ".env.local"
      - type: github_actions
        repository: "org/repo"
secrets:
  API_KEY:
    required: [mixed]
"#;
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("secretweaver.yaml"), schema);
    write(&dir.path().join(".env.local"), "API_KEY=abc\n");

    // Dry run stays credential-free by design, so it cannot tell which
    // providers are constructible: it lists every *configured* provider. The
    // real push is the run that must not under-report (below).
    sw().arg("push")
        .arg("--stage")
        .arg("mixed")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .arg("--dry-run")
        .env_remove("GITHUB_TOKEN")
        .assert()
        .success()
        .stdout(predicate::str::contains("2 providers"));

    sw().arg("push")
        .arg("--stage")
        .arg("mixed")
        .arg("--config")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("GITHUB_TOKEN")
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("push incomplete"))
        .stderr(predicate::str::contains(
            "github_actions (org/repo/repository)",
        ))
        .stdout(predicate::str::contains("Done!").not());
}
