use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw(dir: &TempDir) -> Command {
    let mut cmd = Command::cargo_bin("secretweaver").unwrap();
    cmd.current_dir(dir.path()).env_remove("CI");
    cmd
}

#[test]
fn stdin_preview_and_explicit_overwrite_preserve_unrelated_text_and_comments() {
    let dir = TempDir::new().unwrap();
    let dest = dir.path().join(".env.local");
    let initial = "# header\r\nUNCHANGED='keep this exact formatting'\r\nexport KEY=old # keep comment\r\nWITHHELD=existing-secret\r\n";
    fs::write(&dest, initial).unwrap();
    let input = "KEY=new-secret\nNEW='other secret'\nWITHHELD=****\nEMPTY=\n";
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            ".env.local",
            "--conflict",
            "overwrite",
        ])
        .write_stdin(input)
        .assert()
        .success()
        .stdout(predicate::str::contains("KEY: update"))
        .stdout(predicate::str::contains(
            "WITHHELD: skipped empty or masked",
        ))
        .stdout(predicate::str::contains("new-secret").not())
        .stderr(predicate::str::contains("ignored by Git"));
    assert_eq!(fs::read_to_string(&dest).unwrap(), initial);
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            ".env.local",
            "--conflict",
            "overwrite",
            "--write",
        ])
        .write_stdin(input)
        .assert()
        .success()
        .stdout(predicate::str::contains("new-secret").not());
    assert_eq!(fs::read_to_string(&dest).unwrap(), "# header\r\nUNCHANGED='keep this exact formatting'\r\nexport KEY=new-secret # keep comment\r\nWITHHELD=existing-secret\r\nNEW=\"other secret\"\r\n");
}

#[test]
fn multiline_update_keeps_quoted_trailing_comment_and_unrelated_bytes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("target.env");
    fs::write(
        &path,
        "# before\nMULTI=\"old\nvalue\" # note\nKEEP = 'exact'\n# after",
    )
    .unwrap();
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            "target.env",
            "--write",
            "--conflict",
            "overwrite",
        ])
        .write_stdin("MULTI=\"new\\nvalue\"\n")
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "# before\nMULTI=\"new\\nvalue\" # note\nKEEP = 'exact'\n# after"
    );
}

#[test]
fn updating_quoted_value_with_adjacent_comment_keeps_comment_out_of_value() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("target.env");
    fs::write(&path, "KEY=\"old\"#comment\n").unwrap();
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            "target.env",
            "--write",
            "--conflict",
            "overwrite",
        ])
        .write_stdin("KEY=new\n")
        .assert()
        .success();
    assert_eq!(fs::read_to_string(path).unwrap(), "KEY=new #comment\n");
}

#[test]
fn overwrite_key_updates_only_selected_conflicts() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("target.env"), "ONE=before\nTWO=before\n").unwrap();
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            "target.env",
            "--overwrite-key",
            "ONE",
            "--write",
        ])
        .write_stdin("ONE=after\nTWO=after\n")
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("target.env")).unwrap(),
        "ONE=after\nTWO=before\n"
    );
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            "target.env",
            "--overwrite-key",
            "TYPO",
            "--write",
        ])
        .write_stdin("ONE=again\n")
        .assert()
        .failure();
    assert_eq!(
        fs::read_to_string(dir.path().join("target.env")).unwrap(),
        "ONE=after\nTWO=before\n"
    );
}

#[test]
fn file_import_defaults_to_keep_and_creates_only_after_confirmation() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("from.env"), "SAME=incoming\nADDED=next\n").unwrap();
    fs::write(dir.path().join("target.env"), "SAME=original\n").unwrap();
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "from.env",
            "--output",
            "target.env",
            "--write",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("SAME: keep existing"));
    assert_eq!(
        fs::read_to_string(dir.path().join("target.env")).unwrap(),
        "SAME=original\nADDED=next\n"
    );
    sw(&dir)
        .args(["import-env", "--from", "from.env", "--output", "new.env"])
        .assert()
        .success();
    assert!(!dir.path().join("new.env").exists());
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "from.env",
            "--output",
            "new.env",
            "--write",
        ])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("new.env")).unwrap(),
        "SAME=incoming\nADDED=next\n"
    );
}

#[test]
fn malformed_or_duplicate_input_and_destination_are_refused_before_write() {
    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("target.env");
    fs::write(&dest, "KEY=existing\n").unwrap();
    for source in [
        "KEY=one\nKEY=two\n",
        "KEY=\"unfinished\n",
        "provider progress text\nKEY=new\n",
        "KEY=bad\0value\n",
    ] {
        sw(&dir)
            .args([
                "import-env",
                "--from",
                "-",
                "--output",
                "target.env",
                "--write",
                "--conflict",
                "overwrite",
            ])
            .write_stdin(source)
            .assert()
            .failure();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "KEY=existing\n");
    }
    fs::write(&dest, "KEY=one\nKEY=two\n").unwrap();
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            "target.env",
            "--write",
        ])
        .write_stdin("OTHER=real\n")
        .assert()
        .failure();
    assert_eq!(fs::read_to_string(&dest).unwrap(), "KEY=one\nKEY=two\n");
}

#[test]
fn schema_file_cannot_be_selected_as_output() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("secretweaver.yaml"), "SECRET=important\n").unwrap();
    sw(&dir)
        .args([
            "import-env",
            "--from",
            "-",
            "--output",
            "secretweaver.yaml",
            "--write",
            "--conflict",
            "overwrite",
        ])
        .write_stdin("SECRET=replacement\n")
        .assert()
        .failure();
    assert_eq!(
        fs::read_to_string(dir.path().join("secretweaver.yaml")).unwrap(),
        "SECRET=important\n"
    );
}

#[cfg(unix)]
#[test]
fn symlink_destination_or_source_is_never_followed() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("real"), "SAFE=value\n").unwrap();
    symlink("real", dir.path().join("link")).unwrap();
    sw(&dir)
        .args(["import-env", "--from", "-", "--output", "link", "--write"])
        .write_stdin("KEY=value\n")
        .assert()
        .failure();
    sw(&dir)
        .args(["import-env", "--from", "link", "--output", "new", "--write"])
        .assert()
        .failure();
    assert_eq!(
        fs::read_to_string(dir.path().join("real")).unwrap(),
        "SAFE=value\n"
    );
    assert!(!dir.path().join("new").exists());
}
