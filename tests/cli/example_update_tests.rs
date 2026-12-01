use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("secretweaver.yaml"),
        r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, path: .env.local}
      - {type: github_actions, repository: owner/repo}
secrets:
  FIRST: {required: [local], default: {local: "synthetic-schema-secret"}}
  SECOND: {optional: [local]}
"#,
    )
    .unwrap();
    dir
}

fn sw(dir: &TempDir) -> Command {
    let mut cmd = Command::cargo_bin("secretweaver").unwrap();
    cmd.current_dir(dir.path()).env_remove("GITHUB_TOKEN");
    cmd
}

#[cfg(unix)]
#[test]
fn merge_previews_names_then_preserves_comments_and_crlf() {
    let dir = fixture();
    let output = dir.path().join(".env.example");
    let initial = "# user comment\r\nexport FIRST=\"\" # existing\r\nEXTRA=";
    fs::write(&output, initial).unwrap();
    sw(&dir)
        .args(["example", "--stage", "local", "--existing", "merge"])
        .assert()
        .success()
        .stdout(predicate::str::contains("SECOND: add"))
        .stdout(predicate::str::contains("synthetic-schema-secret").not());
    assert_eq!(fs::read_to_string(&output).unwrap(), initial);
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--existing",
            "merge",
            "--write",
        ])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(&output).unwrap(),
        format!("{initial}\r\nSECOND=\r\n")
    );
    let unchanged = fs::read_to_string(&output).unwrap();
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--existing",
            "merge",
            "--write",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("No changes needed"));
    assert_eq!(fs::read_to_string(&output).unwrap(), unchanged);
}

#[cfg(unix)]
#[test]
fn overwrite_requires_explicit_action_and_write() {
    let dir = fixture();
    let output = dir.path().join(".env.example");
    let initial = "# existing comment\nEXTRA=\nFIRST=\"\"\n";
    fs::write(&output, initial).unwrap();
    sw(&dir)
        .args(["example", "--stage", "local", "--existing", "overwrite"])
        .assert()
        .success()
        .stdout(predicate::str::contains("EXTRA: remove"))
        .stdout(predicate::str::contains(
            "comments and formatting will be replaced",
        ));
    assert_eq!(fs::read_to_string(&output).unwrap(), initial);
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--existing",
            "overwrite",
            "--write",
        ])
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&output).unwrap(), "FIRST=\nSECOND=\n");
}

#[test]
fn nonempty_and_ambiguous_examples_are_never_rewritten_or_echoed() {
    let dir = fixture();
    let output = dir.path().join(".env.example");
    for existing in [
        "FIRST=synthetic-private-value\n",
        "FIRST=\" \"\n",
        "FIRST=****\n",
        "FIRST=\nFIRST=\n",
        "bad non-dotenv text\n",
    ] {
        fs::write(&output, existing).unwrap();
        for action in ["merge", "overwrite"] {
            sw(&dir)
                .args([
                    "example",
                    "--stage",
                    "local",
                    "--existing",
                    action,
                    "--write",
                ])
                .assert()
                .failure()
                .stdout(predicate::str::contains("synthetic-private-value").not())
                .stderr(predicate::str::contains("synthetic-private-value").not());
            assert_eq!(fs::read_to_string(&output).unwrap(), existing);
        }
    }
    let existing = "FIRST=synthetic-private-value\n";
    fs::write(&output, existing).unwrap();
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--existing",
            "keep",
            "--write",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("synthetic-private-value").not());
    assert_eq!(fs::read_to_string(&output).unwrap(), existing);
}

#[test]
fn explicit_merge_can_create_a_missing_example_without_writing_on_preview() {
    let dir = fixture();
    sw(&dir)
        .args(["example", "--stage", "local", "--existing", "merge"])
        .assert()
        .success()
        .stdout("FIRST=\nSECOND=\n");
    assert!(!dir.path().join(".env.example").exists());
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--existing",
            "merge",
            "--write",
        ])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.example")).unwrap(),
        "FIRST=\nSECOND=\n"
    );
}

#[cfg(not(unix))]
#[test]
fn existing_example_updates_are_preview_only_on_non_unix() {
    let dir = fixture();
    let output = dir.path().join(".env.example");
    fs::write(&output, "FIRST=\n").unwrap();
    sw(&dir)
        .args(["example", "--stage", "local", "--existing", "merge"])
        .assert()
        .success();
    sw(&dir)
        .args([
            "example",
            "--stage",
            "local",
            "--existing",
            "merge",
            "--write",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not supported on this platform"));
    assert_eq!(fs::read_to_string(output).unwrap(), "FIRST=\n");
}

#[cfg(unix)]
#[test]
fn existing_file_mode_refuses_symlinks_and_hardlinks_to_protected_files() {
    use std::os::unix::fs::symlink;
    let dir = fixture();
    fs::write(
        dir.path().join(".env.local"),
        "FIRST=synthetic-private-value\n",
    )
    .unwrap();
    fs::hard_link(
        dir.path().join(".env.local"),
        dir.path().join("secret-link"),
    )
    .unwrap();
    fs::hard_link(
        dir.path().join("secretweaver.yaml"),
        dir.path().join("schema-link"),
    )
    .unwrap();
    symlink(".env.local", dir.path().join("sym-link")).unwrap();
    for path in [
        "secret-link",
        "schema-link",
        "sym-link",
        ".env.local",
        "secretweaver.yaml",
    ] {
        sw(&dir)
            .args([
                "example",
                "--stage",
                "local",
                "--output",
                path,
                "--existing",
                "overwrite",
                "--write",
            ])
            .assert()
            .failure()
            .stdout(predicate::str::contains("synthetic-private-value").not());
    }
    assert_eq!(
        fs::read_to_string(dir.path().join(".env.local")).unwrap(),
        "FIRST=synthetic-private-value\n"
    );
}
