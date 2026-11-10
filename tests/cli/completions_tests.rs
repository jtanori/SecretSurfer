//! `secretweaver completions <SHELL>` — script generation for every supported shell.
//!
//! The scripts come from `clap_complete` at runtime, so these tests assert the
//! *contract* (exit code, non-empty stdout, shell-specific load markers, coverage
//! of the CLI surface) rather than the exact script text, which clap_complete
//! owns. CI additionally syntax-checks the bash/zsh output with `bash -n`/`zsh -n`.

use assert_cmd::Command;
use predicates::prelude::*;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

/// Run `completions <shell>` and return its stdout, asserting success.
fn script_for(shell: &str) -> String {
    let out = sw().arg("completions").arg(shell).output().unwrap();
    assert!(
        out.status.success(),
        "completions {} failed: {}",
        shell,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        !stdout.trim().is_empty(),
        "completions {} produced empty stdout",
        shell
    );
    stdout
}

#[test]
fn zsh_emits_valid_script() {
    let s = script_for("zsh");
    // A zsh completion file must declare itself to compinit and define the function.
    assert!(
        s.starts_with("#compdef secretweaver"),
        "missing #compdef header:\n{s}"
    );
    assert!(s.contains("_secretweaver()"), "missing completion function");
    assert!(s.contains("autoload -U is-at-least"));
    assert!(s.contains("compdef _secretweaver secretweaver"));
}

#[test]
fn bash_emits_valid_script() {
    let s = script_for("bash");
    assert!(s.contains("_secretweaver()"), "missing completion function");
    assert!(
        s.contains("complete -F _secretweaver"),
        "missing `complete -F` registration"
    );
    assert!(s.contains("COMPREPLY"), "missing COMPREPLY-driven completion");
}

#[test]
fn fish_emits_valid_script() {
    let s = script_for("fish");
    assert!(
        s.contains("complete -c secretweaver"),
        "missing fish `complete -c` lines"
    );
}

#[test]
fn powershell_emits_valid_script() {
    let s = script_for("powershell");
    assert!(
        s.contains("Register-ArgumentCompleter"),
        "missing Register-ArgumentCompleter"
    );
    assert!(s.contains("'secretweaver'"));
}

#[test]
fn elvish_emits_valid_script() {
    let s = script_for("elvish");
    assert!(
        s.contains("set edit:completion:arg-completer[secretweaver]"),
        "missing elvish arg-completer registration"
    );
}

/// Every subcommand must appear in the script, or completions silently drift
/// from the CLI when a command is added.
#[test]
fn scripts_cover_all_subcommands() {
    let subcommands = [
        "init",
        "check",
        "validate",
        "push",
        "pull",
        "list",
        "generate",
        "diff",
        "info",
        "completions",
    ];
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let s = script_for(shell);
        for sub in subcommands {
            assert!(s.contains(sub), "{shell} script is missing `{sub}`");
        }
    }
}

/// Global flags must be completable too. clap_complete renders long flags as
/// `--flag` everywhere except fish, which uses `-l flag`.
#[test]
fn scripts_cover_global_flags() {
    for shell in ["bash", "zsh", "powershell"] {
        let s = script_for(shell);
        for flag in ["--config", "--format", "--ci", "--verbose"] {
            assert!(s.contains(flag), "{shell} script is missing `{flag}`");
        }
    }
    let fish = script_for("fish");
    for flag in ["config", "format", "ci", "verbose"] {
        assert!(
            fish.contains(&format!("-l {flag}")),
            "fish script is missing `-l {flag}`"
        );
    }
}

#[test]
fn unknown_shell_exits_two() {
    sw().args(["completions", "tcsh"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("tcsh"));
}

#[test]
fn missing_shell_argument_exits_two() {
    sw().arg("completions").assert().code(2);
}
