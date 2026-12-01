use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

const SCHEMA: &str = r#"
version: "1"
project: {name: demo}
stages:
  base:
    providers:
      - {type: env_file, path: .env.target}
  prod:
    inherits_from: base
    providers:
      - {type: github_actions, repository: owner/repo, token_env_var: NEVER_SET}
      - {type: shell, name: helper, push_command: 'touch executed', pull_command: 'touch executed', list_command: 'touch executed'}
secrets:
  SAME: {required: [base]}
  DIFFERENT: {optional: [prod]}
  NEW: {required: [prod]}
  CONDITIONAL:
    required_when:
      - {condition: "SAME exists", stages: [prod]}
"#;

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), SCHEMA).unwrap();
    dir
}

fn sw(dir: &TempDir) -> Command {
    let mut cmd = Command::cargo_bin("secretweaver").unwrap();
    cmd.current_dir(dir.path())
        .env_remove("NEVER_SET")
        .env_remove("CI");
    cmd
}

#[test]
fn compares_selected_inherited_local_provider_without_leaking_or_writing() {
    let dir = fixture();
    let source = "SAME='synthetic-equal'\nDIFFERENT=synthetic-new\nNEW=synthetic-new-key\nCONDITIONAL=synthetic-condition\n";
    let target = "SAME=synthetic-equal\nDIFFERENT=synthetic-old\nCONDITIONAL=synthetic-condition\nEXTRA=synthetic-extra\n";
    fs::write(dir.path().join("source.env"), source).unwrap();
    fs::write(dir.path().join(".env.target"), target).unwrap();
    let out = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("synthetic-"));
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["provider_id"], "base:1");
    assert_eq!(report["complete"], true);
    assert_eq!(report["values_compared"], true);
    assert_eq!(report["created"], serde_json::json!(["NEW"]));
    assert_eq!(report["updated"], serde_json::json!(["DIFFERENT"]));
    assert_eq!(
        report["unchanged"],
        serde_json::json!(["SAME", "CONDITIONAL"])
    );
    assert_eq!(report["missing"], serde_json::json!(["NEW"]));
    assert_eq!(report["extra"], serde_json::json!(["EXTRA"]));
    assert_eq!(report["missing_from_source"], serde_json::json!([]));
    assert!(!dir.path().join("executed").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("source.env")).unwrap(),
        source
    );
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.target")).unwrap(),
        target
    );
    sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("created"))
        .stdout(predicate::str::contains("DIFFERENT"))
        .stdout(predicate::str::contains("synthetic-").not());
}

#[test]
fn masked_empty_and_missing_source_are_incomplete_not_unchanged() {
    let dir = fixture();
    fs::write(
        dir.path().join("source.env"),
        "SAME=****\nDIFFERENT=real-synthetic\nNEW=\n",
    )
    .unwrap();
    fs::write(dir.path().join(".env.target"), "SAME=****\nDIFFERENT=***\n").unwrap();
    let output = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
            "--format",
            "json",
        ])
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(output).unwrap();
    assert!(!text.contains("****"));
    assert!(!text.contains("real-synthetic"));
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(report["values_compared"], false);
    assert_eq!(
        report["unknown"],
        serde_json::json!(["SAME", "DIFFERENT", "NEW"])
    );
    assert_eq!(report["unchanged"], serde_json::json!([]));
    assert_eq!(report["created"], serde_json::json!([]));
    assert_eq!(
        report["missing_from_source"],
        serde_json::json!(["CONDITIONAL"])
    );
}

#[test]
fn invalid_or_undeclared_input_and_unselected_destinations_fail_closed() {
    let dir = fixture();
    fs::write(dir.path().join(".env.target"), "SAME=synthetic-secret\n").unwrap();
    fs::write(dir.path().join("other.env"), "SAME=synthetic-secret\n").unwrap();
    for input in [
        "UNDECLARED=synthetic-secret\n",
        "SAME=synthetic-secret\nSAME=other\n",
        "SAME=\"unterminated synthetic-secret\n",
    ] {
        fs::write(dir.path().join("source.env"), input).unwrap();
        sw(&dir)
            .args([
                "diff",
                "--stage",
                "prod",
                "--compare-from",
                "source.env",
                "--compare-to",
                ".env.target",
            ])
            .assert()
            .failure()
            .stderr(predicate::str::contains("synthetic-secret").not());
    }
    fs::write(dir.path().join("source.env"), "SAME=synthetic-secret\n").unwrap();
    for to in ["other.env", "source.env", "missing.env"] {
        sw(&dir)
            .args([
                "diff",
                "--stage",
                "prod",
                "--compare-from",
                "source.env",
                "--compare-to",
                to,
            ])
            .assert()
            .failure()
            .stderr(predicate::str::contains("synthetic-secret").not());
    }
    assert!(!dir.path().join("executed").exists());
}

#[test]
fn conflicting_flags_and_partial_selection_are_refused() {
    let dir = fixture();
    for args in [
        vec!["diff", "--stage", "prod", "--compare-from", "source.env"],
        vec!["diff", "--stage", "prod", "--compare-to", ".env.target"],
        vec![
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
            "--per-provider",
        ],
        vec![
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
            "--include-remote",
        ],
    ] {
        sw(&dir).args(args).assert().failure();
    }
}

#[cfg(unix)]
#[test]
fn refuses_symlinks_hardlinked_self_comparison_and_ambiguous_provider_aliases() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    fs::write(dir.path().join(".env.target"), "SAME=value\n").unwrap();
    fs::hard_link(dir.path().join(".env.target"), dir.path().join("hard.env")).unwrap();
    symlink(".env.target", dir.path().join("sym.env")).unwrap();
    for from in ["hard.env", "sym.env"] {
        sw(&dir)
            .args([
                "diff",
                "--stage",
                "prod",
                "--compare-from",
                from,
                "--compare-to",
                ".env.target",
            ])
            .assert()
            .failure();
    }
    fs::write(dir.path().join("source.env"), "SAME=value\n").unwrap();
    let schema = SCHEMA.replace(
        "- {type: env_file, path: .env.target}",
        "- {type: env_file, path: .env.target}\n      - {type: env_file, path: hard.env}",
    );
    fs::write(dir.path().join("secretweaver.yaml"), schema).unwrap();
    sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("exactly one"));
}

#[test]
fn escaped_multiline_crlf_and_missing_newline_compare_by_parsed_value() {
    let dir = fixture();
    fs::write(
        dir.path().join("source.env"),
        "SAME=\"line1\\nline2\"\r\nDIFFERENT='x y'\r\nNEW=new\r\nCONDITIONAL=ok",
    )
    .unwrap();
    fs::write(
        dir.path().join(".env.target"),
        "SAME=\"line1\nline2\"\nDIFFERENT=\"x y\"\nNEW=new\nCONDITIONAL=ok\n",
    )
    .unwrap();
    let out = sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("line1"));
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        result["unchanged"],
        serde_json::json!(["SAME", "DIFFERENT", "NEW", "CONDITIONAL"])
    );
    assert_eq!(result["conditional_requirements_evaluated"], false);
}

#[test]
fn non_utf8_nul_and_oversized_files_are_rejected_without_contents() {
    let dir = fixture();
    fs::write(dir.path().join(".env.target"), "SAME=synthetic-private\n").unwrap();
    for input in [
        b"SAME=synthetic-private\0\n".to_vec(),
        b"SAME=\xff\n".to_vec(),
        vec![b'x'; 1_048_577],
    ] {
        fs::write(dir.path().join("source.env"), input).unwrap();
        sw(&dir)
            .args([
                "diff",
                "--stage",
                "prod",
                "--compare-from",
                "source.env",
                "--compare-to",
                ".env.target",
            ])
            .assert()
            .failure()
            .stderr(predicate::str::contains("synthetic-private").not())
            .stdout(predicate::str::contains("synthetic-private").not());
    }
}

#[test]
fn comparison_never_contacts_remote_and_rejects_routed_schema() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(wiremock::MockServer::start());
    let dir = fixture();
    fs::write(
        dir.path().join("source.env"),
        "SAME=v\nDIFFERENT=v\nNEW=v\nCONDITIONAL=v\n",
    )
    .unwrap();
    fs::write(
        dir.path().join(".env.target"),
        "SAME=v\nDIFFERENT=v\nNEW=v\nCONDITIONAL=v\n",
    )
    .unwrap();
    sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
        ])
        .env("NEVER_SET", "synthetic-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .assert()
        .success();
    let routed = SCHEMA.replace(
        "type: env_file, path: .env.target",
        "type: env_file, id: local, path: .env.target",
    ) + "\nrouting: {version: \"1\", stages: {base: {}, prod: {}}}\n";
    fs::write(dir.path().join("secretweaver.yaml"), routed).unwrap();
    sw(&dir)
        .args([
            "diff",
            "--stage",
            "prod",
            "--compare-from",
            "source.env",
            "--compare-to",
            ".env.target",
        ])
        .env("NEVER_SET", "synthetic-token")
        .env("SW_GITHUB_API_URL", server.uri())
        .assert()
        .failure()
        .stderr(predicate::str::contains("synthetic-token").not());
    assert!(runtime
        .block_on(server.received_requests())
        .unwrap()
        .is_empty());
    assert!(!dir.path().join("executed").exists());
}
