use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn init_creates_schema() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");

    sw().arg("init")
        .arg("-c")
        .arg(&config)
        .assert()
        .success()
        .stdout(predicate::str::contains("Created"));

    assert!(config.exists());

    // The generated schema must itself pass `secretweaver check`.
    sw().arg("check").arg("-c").arg(&config).assert().success();
}

#[test]
fn ci_init_stays_noninteractive_and_keeps_the_template() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");
    sw().args(["--ci", "init", "-c"])
        .arg(&config)
        .write_stdin("")
        .assert()
        .success()
        .stdout(predicate::str::contains("Created"))
        .stdout(predicate::str::contains("Project name").not());
    let schema = std::fs::read_to_string(config).unwrap();
    assert!(schema.contains("DATABASE_URL"));
}

#[test]
fn init_refuses_overwrite() {
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("secretweaver.yaml");
    std::fs::write(&config, "existing").unwrap();

    sw().arg("init")
        .arg("-c")
        .arg(&config)
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("already exists"));
}
