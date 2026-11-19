//! Stage inheritance (`inherits_from`) wired through the CLI.
//!
//! `validate --stage X`, `list` and `diff` must apply the requirements of
//! ancestor stages base-first; a missing secret required by a parent stage
//! is an error in the child too.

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
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  BASE_ONLY:
    required: [base]
  LEAF_ONLY:
    required: [staging]
"#;

#[test]
fn validate_child_enforces_parent_requirements() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    // Child env has the child-only secret but NOT the parent's required one.
    fs::write(dir.path().join(".env.staging"), "LEAF_ONLY=x\n").unwrap();

    sw().arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains("BASE_ONLY"))
        .stdout(predicate::str::contains("FAIL"));
}

#[test]
fn validate_child_passes_when_parent_requirements_met() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(
        dir.path().join(".env.staging"),
        "LEAF_ONLY=x\nBASE_ONLY=y\n",
    )
    .unwrap();

    sw().arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PASS"));
}

#[test]
fn diff_reports_missing_inherited_secret() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.staging"), "LEAF_ONLY=x\n").unwrap();

    sw().arg("diff")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("BASE_ONLY"));
}

#[test]
fn list_includes_inherited_requirements() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    fs::write(dir.path().join(".env.staging"), "LEAF_ONLY=x\n").unwrap();

    sw().arg("list")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("BASE_ONLY"));
}

#[test]
fn info_prints_effective_provider_options() {
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: github_actions
        repository: "org/repo"
secrets:
  PROD_DATABASE_URL:
    required: [local]
    provider_options:
      github_actions:
        scope: environment
        key_name: PROD_DB_URL
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PROD_DB_URL"))
        .stdout(predicate::str::contains("scope=environment"));
}

#[test]
fn info_shows_display_names_and_parent() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        // display_name() per provider (FR-SCH-7), not the bare type name
        .stdout(predicate::str::contains("env_file (.env.base)"))
        .stdout(predicate::str::contains("env_file (.env.staging)"))
        // the parent stage is shown next to the inheriting stage
        .stdout(predicate::str::contains("← base"));
}

#[test]
fn child_without_providers_uses_inherited_provider() {
    // FR-SCH-7: `staging` omits `providers` entirely; validate must read
    // through the inherited provider (.env.base), not error out.
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
secrets:
  KEY:
    required: [staging]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    fs::write(dir.path().join(".env.base"), "KEY=x\n").unwrap();

    sw().arg("validate")
        .arg("--stage")
        .arg("staging")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("PASS"));
}

#[test]
fn check_rejects_stage_chain_without_providers() {
    // A chain without any provider is an error that names the stage.
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  empty: {}
secrets: {}
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("check")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .failure()
        .code(1)
        .stdout(predicate::str::contains(
            "no providers (including inherited)",
        ))
        .stdout(predicate::str::contains("'empty'"));
}

#[test]
fn info_shows_inherited_provider_when_stage_omits_providers() {
    // FR-SCH-7: `info` must show the chain-supplied provider for a stage
    // that omits `providers` — never an empty `[]` (review finding on #88).
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
secrets:
  KEY:
    required: [staging]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "staging [env_file (.env.base) (inherited)]",
        ))
        .stdout(predicate::str::contains("← base"));
}

#[test]
fn info_shows_all_inherited_providers_from_multi_provider_ancestor() {
    // FR-SCH-7 (review F1 on #90): the inherited display lists every
    // effective provider of the chain — not just the single-provider pick.
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
      - type: vercel
        project_id: "prj_x"
  staging:
    inherits_from: base
secrets:
  KEY:
    required: [staging]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "staging [env_file (.env.base) (inherited), vercel (prj_x) (inherited)]",
        ));
}

#[test]
fn info_shows_inherited_providers_through_multi_level_chain() {
    // FR-SCH-7 (review F1 on #90): a 3-level chain where both children
    // omit `providers` — each line shows the chain-supplied providers,
    // marked `(inherited)`, and the parent marker names the next hop.
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  mid:
    inherits_from: base
  leaf:
    inherits_from: mid
secrets:
  KEY:
    required: [leaf]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "mid [env_file (.env.base) (inherited)] ← base",
        ))
        .stdout(predicate::str::contains(
            "leaf [env_file (.env.base) (inherited)] ← mid",
        ));
}

#[test]
fn info_shows_full_effective_set_for_omitting_leaf_in_mixed_chain() {
    // FR-SCH-7 (review F5 on #90): the composed shape — a multi-provider
    // ancestor AND a declaring intermediate stage — an omitting leaf must
    // list every effective provider of the chain (the exact probe shape).
    let schema = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
      - type: vercel
        project_id: "prj_base"
  mid:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.mid"
  leaf:
    inherits_from: mid
secrets:
  KEY:
    required: [leaf]
"#;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();

    sw().arg("info")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"))
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "leaf [env_file (.env.base) (inherited), vercel (prj_base) (inherited), \
             env_file (.env.mid) (inherited)] ← mid",
        ));
}

// ─── SW-02: sensitive defaults must display like values (#103) ──
// Red-first: without --show-values a sensitive default must show ****;
// non-sensitive defaults keep showing (value).

const SW02_SCHEMA: &str = r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  SENSITIVE_WITH_DEFAULT:
    optional: [local]
    sensitive: true
    default:
      local: "SENTINEL_SENSITIVE_DEFAULT_7q"
  PLAIN_WITH_DEFAULT:
    optional: [local]
    sensitive: false
    default:
      local: "sentinel-plain-default"
"#;

fn sw02_run(show_values: bool) -> String {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SW02_SCHEMA).unwrap();
    fs::write(dir.path().join(".env.local"), "").unwrap();
    let mut cmd = sw();
    cmd.arg("list")
        .arg("--stage")
        .arg("local")
        .arg("-c")
        .arg(dir.path().join("secretweaver.yaml"));
    if show_values {
        cmd.arg("--show-values");
    }
    let out = cmd.output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn list_masks_a_sensitive_default_without_show_values() {
    let stdout = sw02_run(false);
    assert!(
        !stdout.contains("SENTINEL_SENSITIVE_DEFAULT_7q"),
        "sensitive default leaked without --show-values: {stdout}"
    );
    assert!(stdout.contains("****"), "mask missing: {stdout}");
}

#[test]
fn list_shows_a_sensitive_default_with_show_values() {
    let stdout = sw02_run(true);
    assert!(
        stdout.contains("(SENTINEL_SENSITIVE_DEFAULT_7q)"),
        "sensitive default not shown with --show-values: {stdout}"
    );
}

#[test]
fn list_still_shows_a_nonsensitive_default() {
    let stdout = sw02_run(false);
    assert!(
        stdout.contains("(sentinel-plain-default)"),
        "non-sensitive default must keep showing: {stdout}"
    );
}
