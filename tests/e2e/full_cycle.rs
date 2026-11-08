use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

/// init → check → validate (fail, then pass) → push → validate staging
/// → pull → diff → info. The whole happy-path lifecycle in one test.
#[test]
fn full_lifecycle() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");

    // 1. Init
    sw().arg("init").arg("-c").arg(&config).assert().success();
    assert!(config.exists());

    // 2. Overwrite with a realistic two-stage schema
    fs::write(
        &config,
        r#"
version: "1"
project:
  name: "e2e"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  DB_URL:
    required: [local, staging]
    format: url
  API_KEY:
    required: [local, staging]
    min_length: 16
  DEBUG:
    required: [local]
    optional: [staging]
    format: boolean
"#,
    )
    .unwrap();

    // 3. Schema is valid
    sw().arg("check").arg("-c").arg(&config).assert().success();

    // 4. Validate local with an empty env — missing secrets, must fail
    fs::write(dir.path().join(".env.local"), "").unwrap();
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(&config)
        .assert()
        .failure();

    // 5. Fill in local secrets — must pass
    fs::write(
        dir.path().join(".env.local"),
        "DB_URL=postgresql://localhost/test\nAPI_KEY=abcdefghijklmnop\nDEBUG=true\n",
    )
    .unwrap();
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // 6. Push local values to staging (push all three keys)
    fs::write(
        dir.path().join("staging.env"),
        "DB_URL=postgresql://staging-host/db\nAPI_KEY=staging-key-1234567890\nDEBUG=false\n",
    )
    .unwrap();
    sw()
        .arg("push")
        .arg("--stage")
        .arg("staging")
        .arg("--from")
        .arg(dir.path().join("staging.env"))
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("pushed"));

    // 7. Staging validates clean
    sw()
        .arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(&config)
        .assert()
        .success();

    // 8. Pull staging into a fresh file and inspect it
    let pull_out = dir.path().join("pulled.env");
    sw()
        .arg("pull")
        .arg("--stage")
        .arg("staging")
        .arg("--output")
        .arg(&pull_out)
        .arg("-c")
        .arg(&config)
        .assert()
        .success();
    let pulled = fs::read_to_string(&pull_out).unwrap();
    assert!(pulled.contains("DB_URL"));
    assert!(pulled.contains("API_KEY"));
    assert!(pulled.contains("DEBUG"));

    // 9. Diff staging — everything in sync
    sw()
        .arg("diff")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("in sync"));

    // 10. Info renders the schema summary
    sw()
        .arg("info")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("e2e"));
}
