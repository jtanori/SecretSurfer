//! Integration tests for the local dotenv workflows (`example`, `import-env`)
//! — issue #140: values-free example output, names-only import preview,
//! keep/merge/overwrite and keep/overwrite-selected/cancel semantics, strict
//! parsing, filesystem-safety refusals, and Git exposure warnings.
//!
//! Temp dirs are canonicalized: macOS `/var` → `/private/var` is a symlink
//! component that the no-follow filesystem contract under test must (and
//! does) refuse, which would otherwise fail every test on a macOS host.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

/// Canonicalized temp dir so no path component is a symlink.
fn tmp() -> (TempDir, PathBuf) {
    let d = TempDir::new().unwrap();
    let base = d.path().canonicalize().unwrap();
    (d, base)
}

fn write_schema(base: &std::path::Path) -> PathBuf {
    let schema = base.join("secretweaver.yaml");
    fs::write(
        &schema,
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
  API_KEY:
    required: [local]
    sensitive: true
  LOG_LEVEL:
    required: [local]
    sensitive: false
    format: enum
    enum_values: [debug, info, warn, error]
  PEM_CERT:
    required: [local]
    sensitive: false
    format: pem
"#,
    )
    .unwrap();
    schema
}

fn example_cmd(schema: &std::path::Path) -> Command {
    let mut c = sw();
    c.arg("example").arg("-c").arg(schema);
    c
}

fn import_cmd(schema: &std::path::Path) -> Command {
    let mut c = sw();
    c.arg("import-env").arg("-c").arg(schema);
    c
}

// ── example ─────────────────────────────────────────────────────────

#[test]
fn example_creates_placeholders_that_round_trip() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);

    example_cmd(&schema).assert().success();

    let text = fs::read_to_string(base.join(".env.example")).unwrap();
    assert!(text.contains("API_KEY=<redacted>"), "{text}");
    assert!(text.contains("LOG_LEVEL=debug"), "{text}");
    // The multiline PEM placeholder stays one logical quoted value.
    assert!(
        text.contains("PEM_CERT=\"-----BEGIN CERTIFICATE-----\\n...\\n-----END CERTIFICATE-----\""),
        "{text}"
    );
    // Round-trips through the dotenv parser with values intact.
    let parsed =
        secretweaver::providers::env_file::parse_entries(&text, std::path::Path::new("t")).unwrap();
    let pem = parsed.iter().find(|e| e.key == "PEM_CERT").unwrap();
    assert_eq!(
        pem.value,
        "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----"
    );
    assert!(!text.contains("supersecret"));
}

#[test]
fn example_preview_writes_nothing() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);

    example_cmd(&schema)
        .arg("--preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("API_KEY=<redacted>"));

    assert!(
        !base.join(".env.example").exists(),
        "preview must not write the destination"
    );
}

#[test]
fn example_keep_leaves_existing_unchanged() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env.example"), "# user file\nAPI_KEY=existing\n").unwrap();

    example_cmd(&schema)
        .assert()
        .success()
        .stdout(predicate::str::contains("keeping unchanged"));

    assert_eq!(
        fs::read_to_string(base.join(".env.example")).unwrap(),
        "# user file\nAPI_KEY=existing\n"
    );
}

#[test]
fn example_merge_preserves_existing_content_and_appends_new_keys() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(
        base.join(".env.example"),
        "# my hand-written comment\n\nLOG_LEVEL=info # keep me\n",
    )
    .unwrap();

    example_cmd(&schema)
        .arg("--if-exists")
        .arg("merge")
        .assert()
        .success();

    let text = fs::read_to_string(base.join(".env.example")).unwrap();
    assert!(text.contains("# my hand-written comment"), "{text}");
    assert!(text.contains("LOG_LEVEL=info # keep me"), "{text}");
    assert!(text.contains("API_KEY=<redacted>"), "{text}");
    assert!(text.contains("PEM_CERT="), "{text}");
}

#[test]
fn example_merge_with_no_new_keys_is_a_no_op() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(
        base.join(".env.example"),
        "API_KEY=<redacted>\nLOG_LEVEL=debug\nPEM_CERT=x\n",
    )
    .unwrap();

    example_cmd(&schema)
        .arg("--if-exists")
        .arg("merge")
        .assert()
        .success()
        .stdout(predicate::str::contains("No new keys to merge"));

    assert_eq!(
        fs::read_to_string(base.join(".env.example")).unwrap(),
        "API_KEY=<redacted>\nLOG_LEVEL=debug\nPEM_CERT=x\n"
    );
}

#[test]
fn example_overwrite_replaces_and_warns() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env.example"), "API_KEY=old-content\n").unwrap();

    example_cmd(&schema)
        .arg("--if-exists")
        .arg("overwrite")
        .assert()
        .success()
        .stderr(predicate::str::contains("overwriting existing"));

    let text = fs::read_to_string(base.join(".env.example")).unwrap();
    assert!(text.contains("API_KEY=<redacted>"), "{text}");
    assert!(!text.contains("old-content"), "{text}");
}

#[test]
fn example_output_without_a_filename_is_an_error_not_a_panic() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);

    example_cmd(&schema)
        .arg("--output")
        .arg("/")
        .arg("--if-exists")
        .arg("overwrite")
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("no file name"));
}

#[test]
fn example_works_with_a_bare_relative_schema_path() {
    let (_d, base) = tmp();
    write_schema(&base);

    sw().arg("example")
        .arg("-c")
        .arg("secretweaver.yaml")
        .current_dir(&base)
        .assert()
        .success();

    assert!(base.join(".env.example").exists());
}

#[cfg(unix)]
#[test]
fn example_refuses_a_symlink_destination() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    let target = base.join("real.txt");
    fs::write(&target, "untouched\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, base.join(".env.example")).unwrap();

    example_cmd(&schema)
        .arg("--if-exists")
        .arg("merge")
        .assert()
        .failure()
        .stderr(predicate::str::contains("symbolic link"));

    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "untouched\n",
        "the symlink target must be unchanged"
    );
}

// ── import-env ──────────────────────────────────────────────────────

const SOURCE_WITH_NEW_KEYS: &str =
    "API_KEY=supersecretvalue\nNEW_KEY=hiddenvalue\nlower_key=alsohidden\n";

#[test]
fn import_preview_lists_names_without_values() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "API_KEY=oldvalue\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, SOURCE_WITH_NEW_KEYS).unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--preview")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("New keys (2): NEW_KEY, lower_key")
                .and(predicate::str::contains("Conflicting keys (1): API_KEY")),
        )
        .stdout(
            predicate::str::contains("supersecretvalue")
                .not()
                .and(predicate::str::contains("hiddenvalue").not())
                .and(predicate::str::contains("oldvalue").not()),
        );
}

#[test]
fn import_keep_adds_new_keys_and_keeps_existing_values() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(
        base.join(".env"),
        "# user comment\n\nAPI_KEY=oldvalue # keep this line\n",
    )
    .unwrap();
    let src = base.join("source.env");
    fs::write(&src, SOURCE_WITH_NEW_KEYS).unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Import complete: 2 added, 0 updated",
        ));

    let text = fs::read_to_string(base.join(".env")).unwrap();
    assert!(text.contains("# user comment"), "{text}");
    assert!(text.contains("API_KEY=oldvalue # keep this line"), "{text}");
    assert!(text.contains("NEW_KEY=hiddenvalue"), "{text}");
    assert!(text.contains("lower_key=alsohidden"), "{text}");
}

#[test]
fn import_overwrite_selected_updates_only_selected_keys() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "API_KEY=old\nKEEPME=untouched\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "API_KEY=new1\nKEEPME=new2\nADDED=new3\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .arg("--on-conflict")
        .arg("overwrite-selected")
        .arg("--overwrite-keys")
        .arg("API_KEY")
        .assert()
        .success()
        .stdout(predicate::str::contains("1 added, 1 updated"));

    let text = fs::read_to_string(base.join(".env")).unwrap();
    assert!(text.contains("API_KEY=new1"), "{text}");
    assert!(text.contains("KEEPME=untouched"), "{text}");
    assert!(text.contains("ADDED=new3"), "{text}");
}

#[test]
fn import_cancel_writes_nothing() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "API_KEY=old\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "NEW_KEY=value\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .arg("--on-conflict")
        .arg("cancel")
        .assert()
        .success()
        .stdout(predicate::str::contains("Cancelled"));

    assert_eq!(
        fs::read_to_string(base.join(".env")).unwrap(),
        "API_KEY=old\n",
        "cancel must leave the destination unchanged"
    );
}

#[test]
fn import_requires_overwrite_keys_for_overwrite_selected() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    let src = base.join("source.env");
    fs::write(&src, "A=1\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .arg("--on-conflict")
        .arg("overwrite-selected")
        .assert()
        .failure()
        .stderr(predicate::str::contains("--overwrite-keys required"));
}

#[test]
fn import_rejects_empty_and_masked_replacement_values() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "API_KEY=old-real-value\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "API_KEY=\nMASKED=****\nGOOD=real\n").unwrap();

    // An explicitly selected key with an empty source value is a hard error.
    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .arg("--on-conflict")
        .arg("overwrite-selected")
        .arg("--overwrite-keys")
        .arg("API_KEY")
        .assert()
        .failure()
        .stderr(predicate::str::contains("empty or masked"));

    // Without the selection the unselected conflicting key is simply left
    // alone, the absent bad value is skipped (by key, no values), and only
    // the real value is added.
    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .success()
        .stderr(
            predicate::str::contains("skipping MASKED").and(
                predicate::str::contains("skipping API_KEY")
                    .not()
                    .and(predicate::str::contains("supersecret").not()),
            ),
        );

    let text = fs::read_to_string(base.join(".env")).unwrap();
    assert!(text.contains("API_KEY=old-real-value"), "{text}");
    assert!(text.contains("GOOD=real"), "{text}");
    assert!(!text.contains("MASKED="), "{text}");
}

#[test]
fn import_rejects_unterminated_quoted_values_without_writing() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "KEEP=original\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "TOKEN=\"unfinished\nKEEP2=x\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .failure()
        .stderr(
            predicate::str::contains("unterminated quoted value")
                .and(predicate::str::contains("TOKEN")),
        );

    assert_eq!(
        fs::read_to_string(base.join(".env")).unwrap(),
        "KEEP=original\n",
        "a parse failure must leave the destination unchanged"
    );
}

#[test]
fn import_handles_multiline_quoted_values_as_one_entry() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    let src = base.join("source.env");
    // One quoted entry whose value spans physical lines, with the sentinel
    // on its own line: a parser that reads physical lines separately would
    // leak `SECRETFRAGMENT== footer` as a key in the preview.
    fs::write(
        &src,
        "TOKEN=\"header\nSECRETFRAGMENT== footer\n\"\nKEEP=original\n",
    )
    .unwrap();

    // The preview must not leak the value content as a key.
    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--preview")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("New keys (2): TOKEN, KEEP")
                .and(predicate::str::contains("SECRETFRAGMENT").not()),
        );

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .success();

    let text = fs::read_to_string(base.join(".env")).unwrap();
    let parsed =
        secretweaver::providers::env_file::parse_entries(&text, std::path::Path::new("t")).unwrap();
    let token = parsed.iter().find(|e| e.key == "TOKEN").unwrap();
    // The parser's frozen multiline semantics join continuation lines with
    // `\n`; the closing quote alone on a line leaves a trailing newline.
    assert_eq!(token.value, "header\nSECRETFRAGMENT== footer\n");
    assert_eq!(parsed.len(), 2, "{text}");
}

#[test]
fn import_rejects_duplicate_source_keys() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    let src = base.join("source.env");
    fs::write(&src, "A=1\nA=2\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .failure()
        .stderr(predicate::str::contains("duplicate key"));

    assert!(!base.join(".env").exists());
}

#[test]
fn import_preserves_crlf_line_endings() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "A=1\r\nB=old\r\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "B=new\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .arg("--on-conflict")
        .arg("overwrite-selected")
        .arg("--overwrite-keys")
        .arg("B")
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(base.join(".env")).unwrap(),
        "A=1\r\nB=new\r\n"
    );
}

#[test]
fn import_into_a_missing_destination_creates_it() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    let src = base.join("source.env");
    fs::write(&src, "A=1\nB=2\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .success()
        .stdout(predicate::str::contains("2 added, 0 updated"));

    assert_eq!(fs::read_to_string(base.join(".env")).unwrap(), "A=1\nB=2\n");
}

#[test]
fn import_from_piped_stdin_applies_with_no_confirm() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);

    sw().arg("import-env")
        .arg("-c")
        .arg(&schema)
        .arg("--no-confirm")
        .write_stdin("A=1\nB=2\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("2 added, 0 updated"));

    assert_eq!(fs::read_to_string(base.join(".env")).unwrap(), "A=1\nB=2\n");
}

#[test]
fn import_from_piped_stdin_without_no_confirm_never_treats_stdin_as_consent() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);

    // Without a terminal, the command must fail loudly instead of silently
    // reading the (already exhausted) source stdin as a "no". The guard must
    // probe the same terminal path the command opens (/dev/tty on Unix,
    // CONIN$ on Windows); under an interactive terminal it exists and cannot
    // be driven from here, so the assertion is only meaningful when no
    // terminal is attached (CI and non-interactive runs).
    let tty_probe = if cfg!(unix) { "/dev/tty" } else { "CONIN$" };
    if std::fs::File::open(tty_probe).is_ok() {
        eprintln!("skipping: an interactive terminal is attached");
        return;
    }

    sw().arg("import-env")
        .arg("-c")
        .arg(&schema)
        .write_stdin("A=1\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("no terminal available"));

    assert!(
        !base.join(".env").exists(),
        "a missing confirmation must never write"
    );
}

// The symlink fixture and refusal semantics are Unix-only; gate the whole
// test so non-Unix builds neither compile the fixture nor run the test.
#[cfg(unix)]
#[test]
fn import_refuses_a_destination_symlink_and_leaves_the_target_unchanged() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    let target = base.join("real.env");
    fs::write(&target, "SECRET=inside\n").unwrap();
    std::os::unix::fs::symlink(&target, base.join(".env")).unwrap();
    let src = base.join("source.env");
    fs::write(&src, "NEW=1\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .failure()
        .stderr(predicate::str::contains("symbolic link"));

    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "SECRET=inside\n",
        "the referent must never be read and republished"
    );
    assert!(
        !base.join(".env").exists()
            || std::fs::symlink_metadata(base.join(".env"))
                .unwrap()
                .file_type()
                .is_symlink(),
        "the symlink itself must not be replaced by a regular file"
    );
}

#[test]
fn import_warns_when_the_destination_is_exposed_to_git() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "A=old\n").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "B=new\n").unwrap();

    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&base)
        .status()
        .expect("git must be available for this test");
    assert!(init.success(), "git init failed");

    // Untracked and not ignored → warn about the missing ignore.
    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .assert()
        .success()
        .stderr(predicate::str::contains("is not ignored by Git"));

    // Ignored → no warning.
    fs::write(base.join(".gitignore"), ".env\n").unwrap();
    let src2 = base.join("source2.env");
    fs::write(&src2, "C=new\n").unwrap();
    import_cmd(&schema)
        .arg("--from")
        .arg(&src2)
        .arg("--no-confirm")
        .assert()
        .success()
        .stderr(predicate::str::contains("Git").not());

    // Tracked (staged) → warn about tracking. `-f` because the previous step
    // ignored `.env`, and plain `git add` refuses ignored paths.
    let add = std::process::Command::new("git")
        .args(["add", "-f", ".env"])
        .current_dir(&base)
        .status()
        .unwrap();
    assert!(add.success(), "git add -f .env failed");
    let src3 = base.join("source3.env");
    fs::write(&src3, "D=new\n").unwrap();
    import_cmd(&schema)
        .arg("--from")
        .arg(&src3)
        .arg("--no-confirm")
        .assert()
        .success()
        .stderr(predicate::str::contains("is tracked by Git"));

    // .gitignore must never be modified by the command itself.
    assert_eq!(
        fs::read_to_string(base.join(".gitignore")).unwrap(),
        ".env\n"
    );
}

#[test]
fn import_preserves_a_missing_final_newline() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(base.join(".env"), "B=old").unwrap();
    let src = base.join("source.env");
    fs::write(&src, "B=new\n").unwrap();

    import_cmd(&schema)
        .arg("--from")
        .arg(&src)
        .arg("--no-confirm")
        .arg("--on-conflict")
        .arg("overwrite-selected")
        .arg("--overwrite-keys")
        .arg("B")
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(base.join(".env")).unwrap(),
        "B=new",
        "a destination without a final newline must keep it"
    );
}

#[test]
fn example_merge_preview_never_discloses_existing_values() {
    let (_d, base) = tmp();
    let schema = write_schema(&base);
    fs::write(
        base.join(".env.example"),
        "API_KEY=real-credential-value\nLOG_LEVEL=info\n",
    )
    .unwrap();

    // The merge preview shows only what would be appended; the existing
    // content (which may hold real values) is never printed.
    example_cmd(&schema)
        .arg("--if-exists")
        .arg("merge")
        .arg("--preview")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("will be appended")
                .and(predicate::str::contains("PEM_CERT"))
                .and(predicate::str::contains("real-credential-value").not()),
        );

    // Preview still writes nothing.
    assert_eq!(
        fs::read_to_string(base.join(".env.example")).unwrap(),
        "API_KEY=real-credential-value\nLOG_LEVEL=info\n"
    );
}
