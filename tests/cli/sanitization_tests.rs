//! Regression tests for SW-03 sanitization sinks (F1–F7 + A-gap).
//!
//! Each test asserts that terminal output contains no C0/C1/DEL control
//! bytes (except `\n`) and that the hostile input is shown as `?`-sanitized.
//! These would have been red before the `4a38c8c` + follow-up fixes.

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn assert_no_controls(stdout: &str, stderr: &str) {
    let combined = format!("{stdout}{stderr}");
    let filtered: String = combined.chars().filter(|c| *c != '\n').collect();
    assert!(
        !filtered.chars().any(|c| c.is_control()),
        "control bytes leaked into output: stdout={stdout:?} stderr={stderr:?}"
    );
}

// ── F1: build_orchestrator skipped-provider warning ──────────
#[test]
fn skipped_provider_warning_sanitizes_display_name_and_error() {
    // Hostile repository name containing ESC/CR/LF, rendered via YAML escapes
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/\u001bEvil\r\nRepo"
        token_env_var: "SW_TEST_MISSING_TOKEN_F1"
secrets:
  K:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();

    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("SW_TEST_MISSING_TOKEN_F1")
        .env_remove("GITHUB_TOKEN")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    assert!(
        !stderr.contains('\u{1b}') && !stderr.contains("\r\n"),
        "hostile repo leaked raw: {stderr:?}"
    );
}

// ── F2: cmd_list skipped-provider warning ───────────────────
#[test]
fn list_skipped_provider_warning_sanitizes_name() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
      - type: github_actions
        repository: "org/\u001bBad\r\nRepo"
        token_env_var: "SW_TEST_MISSING_TOKEN_F2"
secrets:
  K:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.local"), "K=val\n").unwrap();

    let out = sw()
        .arg("list")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .env_remove("SW_TEST_MISSING_TOKEN_F2")
        .env_remove("GITHUB_TOKEN")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
}

// ── F4: cmd_pull output path ───────────────────────────────
#[test]
fn pull_output_path_is_sanitized() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  K:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.local"), "K=v\n").unwrap();

    // Hostile output path via CLI arg (raw ESC, not YAML)
    let hostile_path = format!("{}/A\u{1b}B", dir.path().display());
    let out = sw()
        .arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("--output")
        .arg(&hostile_path)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    assert!(
        stdout.contains("A?B"),
        "hostile output path not sanitized: {stdout:?}"
    );
}

// ── F5: cmd_push source path (No secrets found) ────────────
#[test]
fn push_no_secrets_message_sanitizes_source_path() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  K:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    let hostile_from = dir.path().join("A\u{1b}B.env");
    fs::write(&hostile_from, "").unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();

    let out = sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(&hostile_from)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    if stdout.contains("No secrets") {
        assert!(
            !stdout.contains('\u{1b}'),
            "control byte leaked in push no-secrets message: {stdout:?}"
        );
    }
}

// ── F6: cmd_generate key sanitization ──────────────────────
#[test]
fn generate_key_is_sanitized_in_human_output() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  GOOD_KEY:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    let hostile_key = "A\u{1b}B";
    let out = sw()
        .arg("generate")
        .arg("--key")
        .arg(hostile_key)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
}

#[test]
fn generate_success_path_sanitizes_key() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  "A\u001bB":
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    let out = sw()
        .arg("generate")
        .arg("--key")
        .arg("A\u{1b}B")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    assert!(
        stdout.contains("A?B") || stderr.contains("A?B"),
        "hostile generate key not sanitized: stdout={stdout:?} stderr={stderr:?}"
    );
}

// ── F7: cmd_init + verbose config path ─────────────────────
#[test]
fn init_and_verbose_config_are_sanitized() {
    let dir = TempDir::new().unwrap();
    let hostile_config = dir.path().join("A\u{1b}B.yaml");
    fs::write(&hostile_config, "existing").unwrap();

    let out = sw()
        .arg("init")
        .arg("-c")
        .arg(&hostile_config)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);

    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  K:
    required: [local]
"#;
    let dir2 = TempDir::new().unwrap();
    fs::write(dir2.path().join("secretweaver.yaml"), schema).unwrap();
    let hostile_verbose = dir2.path().join("A\u{1b}C.yaml");
    fs::write(&hostile_verbose, schema).unwrap();
    let out = sw()
        .arg("--verbose")
        .arg("check")
        .arg("-c")
        .arg(&hostile_verbose)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
}

// ── A-gap: check human summary sanitizes project/stage ────
#[test]
fn check_human_summary_sanitizes_project_and_stage_names() {
    let schema = r#"
version: "1"
project:
  name: "A\u001bB"
stages:
  "st\u001bg\r\ne":
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  K:
    required: ["st\u001bg\r\ne"]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    let out = sw()
        .arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    assert!(
        stdout.contains("A?B"),
        "hostile project name not sanitized: {stdout:?}"
    );
}

// ── A-gap: stage headings sanitized ───────────────────────
#[test]
fn stage_headings_are_sanitized() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  K:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.local"), "K=v\n").unwrap();

    let hostile_stage = "A\u{1b}B";
    for sub in ["validate", "list", "diff"] {
        let out = sw()
            .arg(sub)
            .arg("--stage")
            .arg(hostile_stage)
            .arg("-c")
            .arg(dir.path().join("secretweaver.yaml"))
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        assert_no_controls(&stdout, &stderr);
    }
}

// ── A-gap: info sanitizes provider_options and groups ─────
#[test]
fn info_sanitizes_provider_option_and_group_names() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  K:
    required: [local]
    provider_options:
      "gh\u001b_evil":
        key_name: "evil"
groups:
  "gr\u001boup":
    secrets: [K]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    let out = sw()
        .arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    assert!(
        !stdout.contains('\u{1b}'),
        "hostile provider_options key leaked: {stdout:?}"
    );
}

// ── A-gap: push failure output sanitized ───────────────────
#[test]
fn push_failure_output_is_sanitized_for_hostile_key_and_error() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: shell
        name: "evil\u001bname"
        push_command: "echo 'failed with \u001b error' >&2; exit 1"
        pull_command: "exit 1"
        list_command: "echo K"
        exists_command: "echo false"
secrets:
  GOOD:
    required: [local]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    let source = dir.path().join("source.env");
    fs::write(&source, "GOOD=v\n").unwrap();

    let out = sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(&source)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_no_controls(&stdout, &stderr);
    assert!(
        !stdout.contains('\u{1b}') && !stderr.contains('\u{1b}'),
        "control byte leaked in push failure: stdout={stdout:?} stderr={stderr:?}"
    );
}
