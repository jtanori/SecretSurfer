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

fn check_import(dir: &TempDir, path: &str) -> (bool, serde_json::Value, String) {
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env_remove("CI")
        .args([
            "doctor",
            "--stage",
            "local",
            "--import-output",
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

#[test]
fn import_diagnostic_handles_new_and_configured_existing_destinations_without_io() {
    let dir = fixture();
    let (success, report, _) = check_import(&dir, "new.env");
    assert!(success);
    assert_eq!(status(&report, "import output path"), Some("pass"));
    #[cfg(unix)]
    assert_eq!(status(&report, "import output access"), Some("pass"));
    #[cfg(not(unix))]
    assert_eq!(status(&report, "import output access"), Some("unknown"));
    assert!(!dir.path().join("new.env").exists());
    let (success, report, _) = check_import(&dir, ".env.local");
    assert!(success);
    assert_eq!(status(&report, "import output path"), Some("warning"));
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.local")).unwrap(),
        "KEY=synthetic_value\n"
    );
    assert!(!dir.path().join("executed").exists());
}

#[test]
fn import_diagnostic_refuses_schema_and_unsafe_paths() {
    let dir = fixture();
    fs::create_dir(dir.path().join("directory")).unwrap();
    for path in [
        "secretweaver.yaml",
        "missing/out.env",
        "../other.env",
        "directory",
    ] {
        let (success, report, _) = check_import(&dir, path);
        assert!(!success, "path {path} should fail");
        assert_eq!(status(&report, "import output path"), Some("fail"));
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        SCHEMA
    );
}

#[cfg(unix)]
#[test]
fn import_diagnostic_refuses_schema_hard_links_and_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    fs::hard_link(
        dir.path().join("secretweaver.yaml"),
        dir.path().join("schema-alias"),
    )
    .unwrap();
    fs::create_dir(dir.path().join("real")).unwrap();
    symlink("real", dir.path().join("link-dir")).unwrap();
    symlink(".env.local", dir.path().join("link-file")).unwrap();
    for path in ["schema-alias", "link-dir/out", "link-file"] {
        let (success, report, _) = check_import(&dir, path);
        assert!(!success);
        assert_eq!(status(&report, "import output path"), Some("fail"));
    }
}

#[test]
fn import_and_example_diagnostics_can_be_requested_together() {
    let dir = fixture();
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .args([
            "doctor",
            "--stage",
            "local",
            "--import-output",
            ".env.local",
            "--example-output",
            "new.example",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(status(&report, "import output path"), Some("warning"));
    assert_eq!(status(&report, "example output path"), Some("pass"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("synthetic_"));
    assert!(!dir.path().join("new.example").exists());
    assert!(!dir.path().join("executed").exists());
}

#[cfg(unix)]
#[test]
fn import_diagnostic_checks_directory_access_without_probe_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture();
    let readonly = dir.path().join("readonly-import");
    fs::create_dir(&readonly).unwrap();
    fs::set_permissions(&readonly, fs::Permissions::from_mode(0o555)).unwrap();
    let (success, report, _) = check_import(&dir, "readonly-import/output.env");
    if status(&report, "import output access") == Some("fail") {
        assert!(!success);
    }
    assert_eq!(fs::read_dir(&readonly).unwrap().count(), 0);
    fs::set_permissions(&readonly, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn import_diagnostic_is_offline_and_human_output_is_value_free() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(wiremock::MockServer::start());
    let dir = fixture();
    let schema = SCHEMA.replace(
        "- {type: shell, name: helper,",
        "- {type: github_actions, repository: owner/repo, token_env_var: TEST_DOCTOR_TOKEN}\n      - {type: shell, name: helper,",
    );
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    let output = Command::cargo_bin("secretweaver")
        .unwrap()
        .current_dir(dir.path())
        .env("TEST_DOCTOR_TOKEN", "synthetic_token")
        .env("SW_GITHUB_API_URL", server.uri())
        .args([
            "doctor",
            "--stage",
            "local",
            "--import-output",
            ".env.local",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success());
    assert!(stdout.contains("import output path"));
    assert!(!stdout.contains("synthetic_"));
    assert!(!stderr.contains("synthetic_"));
    assert!(runtime
        .block_on(server.received_requests())
        .unwrap()
        .is_empty());
    assert!(!dir.path().join("executed").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.local")).unwrap(),
        "KEY=synthetic_value\n"
    );
}

#[cfg(not(unix))]
#[test]
fn import_diagnostic_does_not_promise_non_unix_hard_link_safety() {
    let dir = fixture();
    fs::hard_link(
        dir.path().join("secretweaver.yaml"),
        dir.path().join("schema-alias"),
    )
    .unwrap();
    let (success, report, _) = check_import(&dir, "schema-alias");
    match status(&report, "import output path") {
        Some("fail") => assert!(!success),
        Some("warning") => {
            assert!(success);
            let check = report["checks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["check"] == "import output path")
                .unwrap();
            assert!(check["detail"].as_str().unwrap().contains("preview-only"));
        }
        other => panic!("unexpected path status {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        SCHEMA
    );
}
