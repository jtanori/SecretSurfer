use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

#[test]
fn routed_schema_cannot_be_used_for_push_until_enforcement_is_enabled() {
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
    for args in [
        vec![
            "push",
            "--stage",
            "local",
            "--from",
            "input.env",
            "--dry-run",
        ],
        vec!["push", "--stage", "local", "--from", "input.env"],
        vec![
            "push",
            "--stage",
            "local",
            "--from",
            "input.env",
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
