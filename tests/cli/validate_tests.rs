use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

fn setup(schema: &str, env_name: &str, env_content: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(env_name), env_content).unwrap();
    dir
}

const SCHEMA: &str = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  DB_URL:
    required: [local]
    format: url
  API_KEY:
    required: [local]
    min_length: 8
  LOG_LEVEL:
    required: [local]
    format: enum
    enum_values: [debug, info, warn, error]
  OPTIONAL_KEY:
    optional: [local]
"#;

#[test]
fn validate_all_pass() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PASS"));
}

#[test]
fn validate_missing_required_fails() {
    let env = "DB_URL=postgresql://localhost/db\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("FAIL"))
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn validate_invalid_url_format() {
    let env = "DB_URL=not-a-url\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("DB_URL"));
}

#[test]
fn validate_invalid_enum() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=verbose\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("LOG_LEVEL"));
}

#[test]
fn validate_too_short() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=short\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .stdout(predicate::str::contains("API_KEY"));
}

#[test]
fn validate_optional_missing_still_passes() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=info\n";
    let dir = setup(SCHEMA, ".env.local", env);

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();
}

#[test]
fn validate_unknown_stage_fails() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets: {}
"#,
    )
    .unwrap();

    sw().arg("validate")
        .arg("--stage")
        .arg("nonexistent")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn validate_ci_json_output() {
    let env = "DB_URL=postgresql://localhost/db\nAPI_KEY=long-enough-key\nLOG_LEVEL=debug\n";
    let dir = setup(SCHEMA, ".env.local", env);

    let output = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--ci")
        .arg("--format")
        .arg("json")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["passed"].as_bool(), Some(true));
    assert_eq!(json["errors"].as_i64(), Some(0));
    assert_eq!(json["stage"].as_str(), Some("local"));
}

#[test]
fn validate_github_actions_format_emits_annotations() {
    let env = "LOG_LEVEL=debug\n"; // DB_URL and API_KEY missing
    let dir = setup(SCHEMA, ".env.local", env);

    let output = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--format")
        .arg("github-actions")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("::error"),
        "expected GitHub Actions error annotations, got: {stdout}"
    );
    assert!(!output.status.success());
}

#[test]
fn strict_mode_fails_on_warnings_too() {
    // PARENT is optional and absent, so REQUIRED CHILD is only *skipped*,
    // which is a warning — not an error. --strict must turn it into a
    // failure while a normal run passes.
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
  PARENT:
    optional: [local]
  CHILD:
    required: [local]
    depends_on: [PARENT]
"#;
    let env = ""; // nothing set: CHILD skipped (warning), no errors
    let dir = setup(schema, ".env.local", env);

    // Without --strict: passes (warnings allowed).
    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    // With --strict: fails (warnings treated as errors).
    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--strict")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1);
}

// ─── SW-01: rejected values must never be echoed (#102) ─────
// Red-first: each asserts the sentinel value is absent from stdout AND
// stderr while the secret name and issue class survive.

const SW01_SCHEMA: &str = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  BAD_URL:
    required: [local]
    format: url
    sensitive: true
  LOG_LEVEL:
    required: [local]
    format: enum
    enum_values: [debug, info, warn, error]
    sensitive: true
"#;

fn sw01_run(env_content: &str, format_arg: Option<&str>) -> (String, String) {
    let dir = setup(SW01_SCHEMA, ".env.local", env_content);
    let mut cmd = sw();
    cmd.arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"));
    if let Some(f) = format_arg {
        cmd.arg("--format").arg(f);
    }
    let out = cmd.output().unwrap();
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn validate_never_echoes_a_rejected_value_in_human_output() {
    const SENTINEL: &str = "SENTINEL_REJECTED_VALUE_9x";
    let (stdout, stderr) = sw01_run(&format!("BAD_URL={SENTINEL}\nLOG_LEVEL=debug\n"), None);
    assert!(
        !stdout.contains(SENTINEL),
        "human stdout echoed the rejected value: {stdout}"
    );
    assert!(
        !stderr.contains(SENTINEL),
        "human stderr echoed the rejected value: {stderr}"
    );
    assert!(stdout.contains("BAD_URL"), "secret name lost: {stdout}");
    assert!(
        stdout.contains("invalid format"),
        "issue class lost: {stdout}"
    );
}

#[test]
fn validate_never_echoes_a_rejected_value_in_json_output() {
    const SENTINEL: &str = "SENTINEL_REJECTED_VALUE_9x";
    let (stdout, stderr) = sw01_run(
        &format!("BAD_URL={SENTINEL}\nLOG_LEVEL=debug\n"),
        Some("json"),
    );
    assert!(
        !stdout.contains(SENTINEL),
        "json stdout echoed the rejected value: {stdout}"
    );
    assert!(
        !stderr.contains(SENTINEL),
        "json stderr echoed the rejected value: {stderr}"
    );
    assert!(stdout.contains("BAD_URL"), "secret name lost: {stdout}");
    assert!(
        stdout.contains("invalid format"),
        "issue class lost: {stdout}"
    );
}

#[test]
fn validate_never_echoes_a_rejected_value_in_github_actions_output() {
    const SENTINEL: &str = "SENTINEL_REJECTED_VALUE_9x";
    let (stdout, stderr) = sw01_run(
        &format!("BAD_URL={SENTINEL}\nLOG_LEVEL=debug\n"),
        Some("github-actions"),
    );
    assert!(
        !stdout.contains(SENTINEL),
        "gha stdout echoed the rejected value: {stdout}"
    );
    assert!(
        !stderr.contains(SENTINEL),
        "gha stderr echoed the rejected value: {stderr}"
    );
    assert!(stdout.contains("BAD_URL"), "secret name lost: {stdout}");
    assert!(
        stdout.contains("invalid format"),
        "issue class lost: {stdout}"
    );
}

#[test]
fn validate_reports_the_value_length_for_a_rejected_value() {
    const SENTINEL: &str = "SENTINEL_REJECTED_VALUE_9x";
    let (stdout, _stderr) = sw01_run(&format!("BAD_URL={SENTINEL}\nLOG_LEVEL=debug\n"), None);
    assert!(
        stdout.contains(&format!("len={}", SENTINEL.len())),
        "length descriptor missing (want len={}): {stdout}",
        SENTINEL.len()
    );
}

#[test]
fn enum_rejection_names_allowed_values_but_not_the_value() {
    const SENTINEL: &str = "SENTINEL_BAD_ENUM_42";
    let (stdout, stderr) = sw01_run(
        &format!("BAD_URL=https://ok.example\nLOG_LEVEL={SENTINEL}\n"),
        None,
    );
    assert!(
        !stdout.contains(SENTINEL),
        "stdout echoed the rejected enum value: {stdout}"
    );
    assert!(
        !stderr.contains(SENTINEL),
        "stderr echoed the rejected enum value: {stderr}"
    );
    for allowed in ["debug", "info", "warn", "error"] {
        assert!(
            stdout.contains(allowed),
            "allowed value {allowed} not named: {stdout}"
        );
    }
    assert!(stdout.contains("LOG_LEVEL"), "secret name lost: {stdout}");
    assert!(
        stdout.contains("invalid enum"),
        "issue class lost: {stdout}"
    );
}

#[test]
fn human_output_contains_no_escape_bytes_for_a_hostile_key() {
    let schema = "
version: \"1\"
project:
  name: \"test\"
stages:
  local:
    providers:
      - type: env_file
        path: \".env.local\"
secrets:
  \"A\\u001bB:C,D%E\\r\\nF\":
    required: [local]
";
    let dir = setup(schema, ".env.local", "");
    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let all: String = (stdout.to_string() + &stderr)
        .chars()
        .filter(|c| *c != '\n')
        .collect();
    assert!(
        !all.chars().any(|c| c.is_control()),
        "control bytes in human output: {all:?}"
    );
    assert!(
        all.contains("A?B"),
        "hostile name not displayed in sanitized form: {all:?}"
    );
}

// ─── #117: the per-key listing must report real presence ─────────────────
// Repro from https://github.com/jtanori/SecretSurfer/issues/117: absent
// optional secrets must not render a green `✓ … present`, and a conditional
// secret that does not apply must render `absent (conditional)` instead of
// being hidden or claimed present.

const ISSUE_117_SCHEMA: &str = r#"
version: "1"
project:
  name: "repro"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  DATABASE_URL:
    required: [local]
    format: url
  STRIPE_SECRET_KEY:
    optional: [local]
  CSP_MODE:
    optional: [local]
    format: enum
    enum_values: [report-only, enforce]
"#;

#[test]
fn validate_absent_optional_keys_render_absent_issue_117() {
    let dir = setup(
        ISSUE_117_SCHEMA,
        ".env",
        "DATABASE_URL=postgresql://localhost/db\n",
    );

    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);

    // The pass/fail gate is unchanged: absent optional keys pass.
    assert_eq!(out.status.code(), Some(0), "gate must stay green: {stdout}");
    assert!(stdout.contains("PASS"), "missing PASS: {stdout}");

    // The present key is still reported present.
    assert!(
        stdout.contains("DATABASE_URL") && stdout.contains("present (required)"),
        "required present key lost: {stdout}"
    );

    // The absent optional keys must not claim presence (#117).
    assert!(
        !stdout.contains("present (optional)"),
        "absent optional keys still read 'present': {stdout}"
    );
    assert!(
        !stdout.contains("✓ STRIPE_SECRET_KEY"),
        "absent optional key got a green tick: {stdout}"
    );
    assert!(
        !stdout.contains("✓ CSP_MODE"),
        "absent optional key got a green tick: {stdout}"
    );
    assert!(
        stdout.contains("absent (optional)"),
        "absent optional keys must render 'absent (optional)': {stdout}"
    );
}

#[test]
fn validate_absent_conditional_key_renders_absent_issue_117() {
    // Repro shape from #119 (a `required_when`-only secret) rendered through
    // validate's listing: the tabled `○ … absent (conditional)` case.
    let schema = r#"
version: "1"
project:
  name: "repro"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  ALLOW_LOCAL_SEED:
    optional: [local]
    format: boolean
  LOCAL_SEED_PASSWORD:
    required_when:
      - condition: "ALLOW_LOCAL_SEED == true"
        stages: [local]
    min_length: 12
"#;
    let dir = setup(schema, ".env", "");

    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);

    // Condition false and key absent: no issue, gate stays green.
    assert_eq!(out.status.code(), Some(0), "gate must stay green: {stdout}");
    assert!(
        stdout.contains("LOCAL_SEED_PASSWORD") && stdout.contains("absent (conditional)"),
        "conditional key must render 'absent (conditional)': {stdout}"
    );
    assert!(
        !stdout.contains("present (conditional)"),
        "absent conditional key must not read 'present': {stdout}"
    );
    assert!(
        !stdout.contains("✓ LOCAL_SEED_PASSWORD"),
        "absent conditional key got a green tick: {stdout}"
    );
}
// ─── Review #122 F2: inherited conditional secrets must be listed ────────

#[test]
fn validate_lists_an_inherited_conditional_key_that_is_present() {
    // stages: base (.env.base), prod (inherits_from base). COND_IN_BASE is
    // required_when [base]; via the chain it applies to prod, and when it is
    // present it must appear in the presence listing (tag `conditional`).
    let schema = r#"
version: "1"
project:
  name: "repro"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  prod:
    inherits_from: base
secrets:
  BASE_KEY:
    required: [base]
  COND_IN_BASE:
    required_when:
      - condition: "BASE_KEY == yes"
        stages: [base]
"#;
    let dir = setup(schema, ".env.base", "BASE_KEY=yes\nCOND_IN_BASE=secret1\n");

    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("prod")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);

    assert_eq!(out.status.code(), Some(0), "gate must stay green: {stdout}");
    assert!(
        stdout.contains("COND_IN_BASE") && stdout.contains("present (conditional)"),
        "inherited conditional key present but missing from the listing: {stdout}"
    );
}

// ─── Review #122 F3: every issue of a secret renders, one line each ─────

#[test]
fn validate_renders_every_issue_for_a_secret() {
    // DBL has two applicable required_when rules whose conditions both hold
    // and the key is absent: two ConditionalMissing issues. The header count
    // must match the number of ✗ lines and both conditions must be shown.
    let schema = r#"
version: "1"
project:
  name: "repro"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  DEP:
    optional: [local]
  OTHER:
    optional: [local]
  DBL:
    required_when:
      - condition: "DEP == on"
        stages: [local]
      - condition: "OTHER == x"
        stages: [local]
"#;
    let dir = setup(schema, ".env", "DEP=on\nOTHER=x\n");

    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);

    assert_eq!(
        out.status.code(),
        Some(1),
        "two unmet rules must fail: {stdout}"
    );
    assert!(
        stdout.contains("DEP == on") && stdout.contains("OTHER == x"),
        "both conditions must be shown: {stdout}"
    );
    assert_eq!(
        stdout
            .lines()
            .filter(|l| l.trim_start().starts_with('✗'))
            .count(),
        2,
        "one ✗ line per issue so the header count matches: {stdout}"
    );
    assert!(
        stdout.contains("(2 errors, 0 warnings)"),
        "header must count both errors: {stdout}"
    );
}

// ─── Review #122 F8: the dependency-skip warning path, end to end ───────

#[test]
fn validate_dependency_skip_renders_a_warning_not_an_error() {
    // A is required but its dependency DB is absent: SkippedDueToDependency
    // is a warning (is_error() == false) — the only state keeping ○ and ✗
    // distinct. Expect a ○ line, "0 errors, 1 warnings", PASS, exit 0.
    let schema = r#"
version: "1"
project:
  name: "repro"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
  DB:
    optional: [local]
  A:
    required: [local]
    depends_on: [DB]
"#;
    let dir = setup(schema, ".env", "");

    let out = sw()
        .arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);

    assert_eq!(
        out.status.code(),
        Some(0),
        "warnings pass without --strict: {stdout}"
    );
    assert!(
        stdout.contains("skipped (DB not set)"),
        "the skip must render its reason: {stdout}"
    );
    assert!(
        stdout.contains('○'),
        "a warning renders ○, never ✗ or ✓: {stdout}"
    );
    assert!(
        stdout.contains("(0 errors, 1 warnings)") && stdout.contains("PASS"),
        "must be a warning, not an error: {stdout}"
    );
}
