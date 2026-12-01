use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

const SCHEMA: &str = r#"
version: "1"
project: {name: test}
stages:
  base:
    providers:
      - {type: env_file, path: .env.local}
  local:
    inherits_from: base
    providers:
      - {type: shell, name: helper, list_command: 'touch executed', pull_command: 'touch executed', push_command: 'touch executed'}
  other:
    providers:
      - {type: env_file, path: .env.other}
secrets:
  KEY: {required: [local], default: {local: synthetic_secret}}
"#;

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=synthetic_value\n").unwrap();
    dir
}

fn check(dir: &TempDir, path: &str) -> (bool, serde_json::Value, String) {
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("CI")
        .args([
            "doctor",
            "--stage",
            "local",
            "--example-output",
            path,
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stdout.contains("synthetic_") && !stderr.contains("synthetic_"));
    (
        output.status.success(),
        serde_json::from_str(&stdout).unwrap(),
        stderr,
    )
}

fn status<'a>(report: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["check"] == key)
        .and_then(|r| r["status"].as_str())
}

#[test]
fn checks_new_and_existing_example_without_reading_or_writing() {
    let dir = fixture();
    let (success, report, _) = check(&dir, "example.env");
    assert!(success);
    assert_eq!(status(&report, "example output path"), Some("pass"));
    #[cfg(unix)]
    assert_eq!(status(&report, "example output access"), Some("pass"));
    #[cfg(not(unix))]
    assert_eq!(status(&report, "example output access"), Some("unknown"));
    assert!(!dir.path().join("example.env").exists());
    fs::write(dir.path().join("example.env"), "synthetic_private_unread\n").unwrap();
    let (success, report, _) = check(&dir, "example.env");
    assert!(success);
    assert_eq!(status(&report, "example output path"), Some("warning"));
    assert_eq!(
        fs::read_to_string(dir.path().join("example.env")).unwrap(),
        "synthetic_private_unread\n"
    );
    assert!(!dir.path().join("executed").exists());
}

#[test]
fn refuses_schema_all_stage_secret_files_and_bad_paths() {
    let dir = fixture();
    fs::create_dir(dir.path().join("directory")).unwrap();
    for path in [
        "secretweaver.yaml",
        ".env.local",
        ".env.other",
        "missing/output.env",
        "../other.env",
        "directory",
    ] {
        let (success, report, _) = check(&dir, path);
        assert!(!success, "path {path} should fail");
        assert_eq!(status(&report, "example output path"), Some("fail"));
    }
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.local")).unwrap(),
        "KEY=synthetic_value\n"
    );
    assert!(!dir.path().join(".env.other").exists());
}

#[cfg(unix)]
#[test]
fn refuses_symlinks_and_hard_linked_protected_files() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    fs::hard_link(
        dir.path().join("secretweaver.yaml"),
        dir.path().join("schema-alias"),
    )
    .unwrap();
    fs::hard_link(
        dir.path().join(".env.local"),
        dir.path().join("secret-alias"),
    )
    .unwrap();
    fs::create_dir(dir.path().join("real")).unwrap();
    symlink("real", dir.path().join("link-dir")).unwrap();
    symlink(".env.local", dir.path().join("link-file")).unwrap();
    for path in ["schema-alias", "secret-alias", "link-dir/out", "link-file"] {
        let (success, report, _) = check(&dir, path);
        assert!(!success);
        assert_eq!(status(&report, "example output path"), Some("fail"));
    }
}

#[cfg(unix)]
#[test]
fn reports_denied_directory_access_without_creating_probe_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture();
    let readonly = dir.path().join("readonly");
    fs::create_dir(&readonly).unwrap();
    fs::set_permissions(&readonly, fs::Permissions::from_mode(0o555)).unwrap();
    let (success, report, _) = check(&dir, "readonly/output.env");
    // Privileged processes may bypass mode bits; only assert denial when the
    // OS says so, and always verify no probe was created.
    if status(&report, "example output access") == Some("fail") {
        assert!(!success);
    }
    assert_eq!(fs::read_dir(&readonly).unwrap().count(), 0);
    fs::set_permissions(&readonly, fs::Permissions::from_mode(0o755)).unwrap();
}
