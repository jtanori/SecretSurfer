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
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  A:
    required: [local]
  B:
    required: [local]
"#;

#[test]
fn push_creates_target_file() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join("source.env"), "A=val_a\nB=val_b\n").unwrap();

    sw().arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("pushed"));

    let target = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(target.contains("A="));
    assert!(target.contains("B="));
}

#[test]
fn push_dry_run_does_not_write() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join("source.env"), "A=val\n").unwrap();

    sw().arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("--dry-run")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("DRY RUN"));

    assert!(!dir.path().join(".env.local").exists());
}

#[test]
fn explicit_destination_push_fails_closed_for_dry_run_and_real_push() {
    let dir = TempDir::new().unwrap();
    let schema = r#"
version: "1"
project:
  name: "routed"
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: ".env.local"
      - type: env_file
        id: backup-file
        path: ".env.backup"
secrets:
  TOKEN:
    required: [local]
    destinations:
      local: backup-file
"#;
    let config = dir.path().join("secretweaver.yaml");
    fs::write(&config, schema).unwrap();
    fs::write(dir.path().join("source.env"), "TOKEN=synthetic\n").unwrap();

    for (dry_run, allow_undeclared) in [(true, false), (false, false), (false, true)] {
        let mut cmd = sw();
        cmd.arg("push")
            .arg("--stage")
            .arg("local")
            .arg("--from")
            .arg(dir.path().join("source.env"))
            .arg("--config")
            .arg(&config);
        if dry_run {
            cmd.arg("--dry-run");
        }
        if allow_undeclared {
            cmd.arg("--allow-undeclared");
        }
        cmd.assert()
            .failure()
            .code(1)
            .stderr(predicate::str::contains("routed push is not enabled"))
            .stderr(predicate::str::contains("no provider was contacted"));
    }

    assert!(!dir.path().join(".env.local").exists());
    assert!(!dir.path().join(".env.backup").exists());

    sw().arg("validate")
        .arg("--stage")
        .arg("local")
        .arg("--config")
        .arg(&config)
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("no provider was contacted"));
}

#[test]
fn push_updates_existing_file() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "A=old\n").unwrap();
    fs::write(dir.path().join("source.env"), "A=new\nB=brand_new\n").unwrap();

    sw().arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--from")
        .arg(dir.path().join("source.env"))
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    let target = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(
        target.contains("new"),
        "A should be updated to 'new': {target}"
    );
    assert!(target.contains("B="));
    assert!(!target.contains("old"));
}

#[test]
fn pull_writes_output_file() {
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
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=secret_val\n").unwrap();

    let out = dir.path().join("output.env");
    sw().arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("--output")
        .arg(&out)
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    let content = fs::read_to_string(&out).unwrap();
    assert!(content.contains("KEY=secret_val"));
}

#[test]
fn pull_default_output_lands_next_to_schema() {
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
        path: ".env.local"
secrets:
  KEY:
    required: [local]
"#,
    )
    .unwrap();
    fs::write(dir.path().join(".env.local"), "KEY=secret_val\n").unwrap();

    // No --output: should write .env.local-style default next to the schema.
    // (The default name is .env.<stage>, so we expect .env.local-pull target.)
    sw().arg("pull")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();

    // Default output is ".env.<stage>" next to the schema: ".env.local" —
    // same path as the provider. It must still exist and contain the key.
    let content = fs::read_to_string(dir.path().join(".env.local")).unwrap();
    assert!(content.contains("KEY=secret_val"));
}

#[test]
fn push_writes_empty_values_on_an_env_file_only_stage() {
    // Review 6946064618, L2: the empty half of the write guard applies
    // where a value is being protected. An env_file supports empty
    // values (pull writes KEY="") and a file never held a secret to
    // destroy — an env_file-only stage must write them, all-empty
    // sources included. Mask text is refused everywhere.
    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "A_KEY=hello\nEMPTY_OK=\nB_KEY=****\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "env-file-only-test"
stages:
  local:
    providers:
      - type: env_file
        path: "target.env"
secrets:
  A_KEY:
    required: [local]
  EMPTY_OK:
    required: [local]
  B_KEY:
    required: [local]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "local",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout(predicate::str::contains("B_KEY (placeholder)"));

    let target = dir.path().join("target.env");
    let content = fs::read_to_string(&target).unwrap();
    assert!(content.contains("A_KEY=hello"), "{content}");
    assert!(
        content.contains("EMPTY_OK="),
        "empty value dropped on an env_file-only stage: {content}"
    );
    assert!(!content.contains("B_KEY"), "mask text written: {content}");

    // An all-empty source is a supported state here, not a broken one.
    fs::write(&from_file, "EMPTY_OK=\n").unwrap();
    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "local",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .assert()
    .success()
    .stdout(predicate::str::contains("Pushing"));
    let content = fs::read_to_string(&target).unwrap();
    assert!(content.contains("EMPTY_OK="), "{content}");
}

#[test]
fn push_defaults_to_the_configured_env_file_in_a_mixed_stage() {
    // Review 6946832606: when a mixed stage lists a write-only provider
    // before its env_file provider, `push` without `--from` must still
    // default to the configured env-file path — not ./.env.
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"version: "1"
project:
  name: "mixed-source-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_MIXED"
      - type: env_file
        path: "mysource.env"
secrets:
  A_KEY:
    required: [production]
  B_KEY:
    required: [production]
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("mysource.env"),
        "A_KEY=hello\nB_KEY=world\n",
    )
    .unwrap();

    // .current_dir: the ./.env fallback would resolve here — and there is
    // none, so only the configured path can satisfy the push.
    sw().args(["push", "--stage", "production", "--dry-run"])
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("Would push 2 secrets"));
}

#[test]
fn push_defaults_to_the_requested_stage_env_file_not_an_ancestors() {
    // Review 6947314774: with env_file configured on both an ancestor
    // and the requested stage, the default push source is the requested
    // stage's file — the search walks from the stage toward its
    // ancestors, not base-first (the base-first walk pushed the parent's
    // value over the child's configured value).
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"version: "1"
project:
  name: "inherit-source-test"
stages:
  parent:
    providers:
      - type: env_file
        path: "parent.env"
  child:
    inherits_from: parent
    providers:
      - type: env_file
        path: "child.env"
secrets:
  KEY:
    required: [child]
"#,
    )
    .unwrap();
    fs::write(dir.path().join("parent.env"), "KEY=parent-value\n").unwrap();
    fs::write(dir.path().join("child.env"), "KEY=child-value\n").unwrap();

    sw().args(["push", "--stage", "child"])
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .current_dir(dir.path())
        .assert()
        .success();

    let child_out = fs::read_to_string(dir.path().join("child.env")).unwrap();
    assert!(
        child_out.contains("child-value"),
        "the ancestor's source overwrote the child's file: {child_out}"
    );
    assert!(!child_out.contains("parent-value"), "{child_out}");
}

#[test]
fn push_sanitizes_a_control_character_key_in_output() {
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
    let hostile = "A\u{1b}B";
    fs::write(
        dir.path().join(".env.local"),
        format!("{hostile}=changeme\nGOOD_KEY=real-secret-value-42\n"),
    )
    .unwrap();

    let out = sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--dry-run")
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
        "control bytes in push output: {all:?}"
    );
    assert!(
        all.contains('A') && all.contains('B'),
        "key name disappeared entirely: {all:?}"
    );
}

// ─── SW-05 part 2: undeclared source keys are refused (#106) ──

const SW05_SCHEMA: &str = r#"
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

fn sw05_setup(env_content: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SW05_SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), env_content).unwrap();
    dir
}

#[test]
fn push_refuses_undeclared_source_keys_by_default() {
    let dir =
        sw05_setup("GOOD_KEY=real-secret-value-42\nZEXTRA=another-secret\nAEXTRA=third-secret\n");
    let out = sw()
        .arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--dry-run")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "undeclared keys must fail the push"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "secret(s) not declared in the schema: AEXTRA, ZEXTRA; declare them in secretweaver.yaml or pass --allow-undeclared"
        ),
        "frozen error text missing: {stderr}"
    );
}

#[test]
fn push_allow_undeclared_opts_in() {
    let dir = sw05_setup("GOOD_KEY=real-secret-value-42\nZEXTRA=another-secret\n");
    sw().arg("push")
        .arg("--stage")
        .arg("local")
        .arg("--dry-run")
        .arg("--allow-undeclared")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success();
}

#[test]
fn push_help_lists_allow_undeclared() {
    sw().arg("push")
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Push source keys that are not declared in the schema (default: refused)",
        ));
}
