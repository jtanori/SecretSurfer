use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn write_schema(dir: &TempDir, secrets: &str) {
    fs::write(
        dir.path().join("secretweaver.yaml"),
        format!(
            r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
{}
"#,
            secrets
        ),
    )
    .unwrap();
}

#[test]
fn generate_random_length_64() {
    let dir = TempDir::new().unwrap();
    write_schema(
        &dir,
        r#"  MY_KEY:
    required: [local]
    generate:
      type: random
      length: 64
"#,
    );

    let output = sw()
        .arg("generate")
        .arg("--key")
        .arg("MY_KEY")
        .arg("--stdout")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    assert!(output.status.success());
    let val = String::from_utf8_lossy(&output.stdout);
    assert_eq!(val.len(), 64, "expected 64 chars, got {:?}", val);
}

#[test]
fn generate_uuid() {
    let dir = TempDir::new().unwrap();
    write_schema(
        &dir,
        r#"  MY_UUID:
    required: [local]
    generate:
      type: uuid
"#,
    );

    let output = sw()
        .arg("generate")
        .arg("--key")
        .arg("MY_UUID")
        .arg("--stdout")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    let val = String::from_utf8_lossy(&output.stdout);
    assert_eq!(val.len(), 36, "UUID should be 36 chars, got {:?}", val);
    assert!(val.contains('-'), "UUID should contain hyphens");
}

#[test]
fn generate_hex_charset() {
    let dir = TempDir::new().unwrap();
    write_schema(
        &dir,
        r#"  MY_HEX:
    required: [local]
    generate:
      type: hex
      length: 32
"#,
    );

    let output = sw()
        .arg("generate")
        .arg("--key")
        .arg("MY_HEX")
        .arg("--stdout")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    let val = String::from_utf8_lossy(&output.stdout);
    assert_eq!(val.len(), 32);
    assert!(val.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn generate_unknown_key_fails() {
    let dir = TempDir::new().unwrap();
    write_schema(
        &dir,
        r#"  A:
    required: [local]
"#,
    );

    sw()
        .arg("generate")
        .arg("--key")
        .arg("NONEXISTENT")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure();
}
