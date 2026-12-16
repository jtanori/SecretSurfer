//! Shell provider (#14, FR-PRV-1/FR-PRV-5): user-defined commands run
//! through `sh -c` with `{{key}}` placeholders and the value on stdin.
//!
//! # Substitution safety
//!
//! Each placeholder is replaced by a **complete, single-quoted shell word**
//! (embedded quotes escaped as `'\''`), so neither the key nor the value can
//! inject shell syntax — this replaces the proposal's partial escape (it
//! escaped the value only, and only for quote-free values). Templates
//! should use the placeholders bare (e.g. `printf '%s=' {{key}}; cat >> f`),
//! without adding their own quotes; a simple value still works inside
//! template single quotes.
//!
//! # Exit-code contract (issue #14)
//!
//! - a failing `pull_command` means **not present** (`get` → `Ok(None)`);
//! - a failing `push_command` or `check_command` is an **error** that
//!   reports the exit code;
//! - a command that hangs is stopped by a timeout ([`COMMAND_TIMEOUT`])
//!   and reported as an error — including on `pull_command`, where a hang
//!   is not a normal "absent" answer.
//!
//! Secret values are redacted from every error message: the substituted
//! value never appears in error output.

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use tokio::process::Command;

use super::traits::*;

/// How long a command may run before it is killed and reported.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ShellProvider {
    display_name: String,
    push_command: String,
    pull_command: String,
    check_command: Option<String>,
    list_command: String,
    exists_command: Option<String>,
    timeout: Duration,
}

impl ShellProvider {
    pub fn new(
        name: String,
        push_command: String,
        pull_command: String,
        check_command: Option<String>,
        list_command: String,
        exists_command: Option<String>,
    ) -> Self {
        Self {
            display_name: name,
            push_command,
            pull_command,
            check_command,
            list_command,
            exists_command,
            timeout: COMMAND_TIMEOUT,
        }
    }

    /// Override the command timeout (tests).
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Render a template: `{{key}}` is replaced by a complete single-quoted
    /// shell word, so substitution cannot inject shell syntax through it,
    /// and reports whether every `{{key}}` the caller had a key for was
    /// replaced. Substitution is a single pass over the template: text that
    /// came from a substituted key is never scanned again, so a key
    /// containing `{{key}}` is not re-expanded.
    ///
    /// `{{value}}` in any template is a configuration error (SW-04, #105):
    /// no expansion of the secret into the command string can keep it out
    /// of a forked external command's argv. The value is delivered on the
    /// child's standard input instead (see `exec`).
    fn render_inner(template: &str, key: Option<&str>) -> Result<(String, bool), ProviderError> {
        if template.contains("{{value}}") {
            return Err(ProviderError::Validation(
                "{{value}} is no longer substituted inline: the secret is delivered on standard input \u{2014} read it in the command (for example with cat, or a program that accepts stdin); see the shell provider reference"
                    .to_string(),
            ));
        }
        let mut out = String::with_capacity(template.len());
        let mut complete = true;
        let mut rest = template;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let tail = &rest[start..];
            // Only `{{key}}` is a SecretWeaver placeholder. Any other
            // `{{...}}` belongs to another template engine (docker
            // `--format '{{.Names}}'`, Helm, kubectl) and is copied through
            // untouched, so such commands keep working without escaping.
            let (replacement, consumed) = if tail.starts_with("{{key}}") {
                match key {
                    Some(k) => (Some(sh_quote(k)), 7),
                    None => {
                        complete = false;
                        (None, 7)
                    }
                }
            } else {
                (None, 0)
            };
            match replacement {
                Some(r) => out.push_str(&r),
                None => out.push_str("{{"),
            }
            rest = &tail[if consumed == 0 { 2 } else { consumed }.min(tail.len())..];
        }
        out.push_str(rest);
        Ok((out, complete))
    }

    /// Render a command that must be fully substituted for the operation it
    /// belongs to. A `{{key}}` in a command that has no key would otherwise
    /// reach the shell literally and act as a path/argument, which fails in
    /// a confusing way much later. (`{{value}}` is rejected by
    /// `render_inner` before this check.)
    fn render_complete(
        op: &str,
        template: &str,
        key: Option<&str>,
    ) -> Result<String, ProviderError> {
        let (rendered, complete) = Self::render_inner(template, key)?;
        if complete {
            return Ok(rendered);
        }
        Err(ProviderError::Validation(format!(
            "{op} command left a placeholder this command did not fill in its template: {template}"
        )))
    }

    /// Run a rendered command with `sh -c`, capturing stdout.
    ///
    /// `secret` (when set — only `push_command` ever sees the value) is
    /// redacted from any captured stderr before it can reach an error.
    async fn exec(&self, command: &str, secret: Option<&str>) -> Result<String, ExecFailure> {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(command);
        // The command runs in its own process group so a timeout can stop
        // everything it started. Without the group, `kill_on_drop` signals
        // only the shell: `cmd & wait` (or any script that backgrounds work)
        // leaves the background process running after the timeout is
        // reported — verified, a `sleep 120` outlived the 30s timeout.
        #[cfg(unix)]
        {
            // SAFETY: `pre_exec` runs in the child between fork and exec and
            // only calls the async-signal-safe `setpgid`.
            unsafe {
                cmd.pre_exec(|| {
                    // Raw syscall number instead of a `libc` dependency: the
                    // crate is not a direct dependency of this build.
                    extern "C" {
                        fn setpgid(pid: i32, pgid: i32) -> i32;
                    }
                    if setpgid(0, 0) == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        cmd.kill_on_drop(true);
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());
        // SW-04 (#105): the secret is delivered on the child's standard
        // input and never in the command string/argv. Piped when a value
        // exists (written and closed below so the consumer sees EOF),
        // null otherwise.
        if secret.is_some() {
            cmd.stdin(std::process::Stdio::piped());
        } else {
            cmd.stdin(std::process::Stdio::null());
        }

        let mut child = cmd.spawn().map_err(|e| ExecFailure::Spawn(e.to_string()))?;
        let pid = child.id();

        // Write stdin and read both pipes concurrently with the wait: a
        // command that writes more than a pipe buffer to stderr would
        // otherwise deadlock, and a consumer that writes before reading
        // stdin would deadlock against a synchronous stdin write.
        let mut stdin = child.stdin.take();
        let mut stdout = child.stdout.take().expect("stdout piped");
        let mut stderr = child.stderr.take().expect("stderr piped");
        let collected = async {
            let (write_res, out, err, status) = tokio::join!(
                async {
                    let mut res: std::io::Result<()> = Ok(());
                    if let Some(mut si) = stdin.take() {
                        if let Some(v) = secret {
                            use tokio::io::AsyncWriteExt;
                            res = si.write_all(v.as_bytes()).await;
                        }
                        drop(si); // close: the consumer sees EOF
                    }
                    res
                },
                async {
                    let mut buf = Vec::new();
                    use tokio::io::AsyncReadExt;
                    let _ = stdout.read_to_end(&mut buf).await;
                    buf
                },
                async {
                    let mut buf = Vec::new();
                    use tokio::io::AsyncReadExt;
                    let _ = stderr.read_to_end(&mut buf).await;
                    buf
                },
                child.wait(),
            );
            (write_res, out, err, status)
        };

        let (write_res, out, err, status) =
            match tokio::time::timeout(self.timeout, collected).await {
                Ok((write_res, out, err, status)) => {
                    let status = status.map_err(|e| ExecFailure::Spawn(e.to_string()))?;
                    (write_res, out, err, status)
                }
                Err(_) => {
                    #[cfg(unix)]
                    Self::kill_process_group(pid);
                    // Dropping the child (below) also reaps it; the group kill is
                    // what reaches the descendants.
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    return Err(ExecFailure::Timeout);
                }
            };

        // A nonzero command status is the primary failure contract. The
        // command may exit before consuming stdin, making the concurrent write
        // fail with BrokenPipe; do not let that race mask its exit code.
        if !status.success() {
            // If delivery failed, stderr may contain only a fragment of the
            // secret, which full-value redaction cannot safely remove.
            let stderr = if write_res.is_err() {
                String::new()
            } else {
                String::from_utf8_lossy(&err)
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_string()
            };
            // An empty value must not become an empty needle: `replace("")`
            // would insert the marker between every character.
            let stderr = match secret.filter(|v| !v.is_empty()) {
                Some(v) => stderr.replace(v, "[redacted]"),
                None => stderr,
            };
            return Err(ExecFailure::Exit {
                code: status.code().unwrap_or(-1),
                stderr,
            });
        }
        // The write result is retained (PR #114 review finding 1): a
        // command that closes stdin early but exits successfully must not let
        // the operation report success when the secret was never delivered.
        if let Err(e) = write_res {
            return Err(ExecFailure::Stdin(e.to_string()));
        }
        Ok(decode_stdout(&out))
    }

    /// Kill a timed-out command's whole process group.
    ///
    /// The group id is the leader's pid, as established by the `setpgid` in
    /// `exec`; it stays valid while any member is alive.
    #[cfg(unix)]
    fn kill_process_group(pid: Option<u32>) {
        let Some(pid) = pid else { return };
        // The build has no `libc` dependency (it is only a transitive crate),
        // and `std` has no `killpg`: shell out to the `kill` utility, which
        // every POSIX `/bin/sh` host has. `kill -s KILL -- -PID` addresses the
        // process group whose id is the leader's pid. Best effort: ESRCH just
        // means everything already exited.
        let _ = std::process::Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{pid}")])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }

    fn failure_to_error(op: &str, failure: ExecFailure, timeout: Duration) -> ProviderError {
        match failure {
            ExecFailure::Exit { code, stderr } if stderr.is_empty() => {
                ProviderError::Other(format!("{op} command failed with exit code {code}"))
            }
            ExecFailure::Exit { code, stderr } => ProviderError::Other(format!(
                "{op} command failed with exit code {code}: {stderr}"
            )),
            ExecFailure::Timeout => ProviderError::Other(format!(
                "{op} command timed out after {}s",
                timeout.as_secs()
            )),
            ExecFailure::Spawn(msg) => {
                ProviderError::Other(format!("{op} command could not be run: {msg}"))
            }
            ExecFailure::Stdin(msg) => ProviderError::Other(format!(
                "{op}: failed to deliver the secret on stdin: {msg}"
            )),
        }
    }
}

/// Decode a command's stdout into the value it represents.
///
/// Only the newline(s) that end the line are removed: a trailing
/// `\r\n`/`\n` is the shell's line discipline, not part of the secret, but
/// leading and trailing *spaces*, and any further lines, belong to the value
/// and must survive. (Trimming everything silently corrupted values such as
/// `"  padded  "`, and hid extra lines a `pull_command` printed by mistake.)
fn decode_stdout(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    text.to_string()
}

/// Single-quote `s` as one complete `sh` word: `'<escaped>'`.
fn sh_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

enum ExecFailure {
    Exit { code: i32, stderr: String },
    Timeout,
    Spawn(String),
    Stdin(String),
}

#[async_trait]
impl SecretProvider for ShellProvider {
    fn name(&self) -> &str {
        &self.display_name
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            // `list_command` is required (see `new`): the orchestrator's
            // merged views list keys before reading any value, so a shell
            // provider that could not list would break every read command.
            can_list_keys: true,
            can_delete: false,
            supports_scoping: false,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        let Some(cmd) = &self.check_command else {
            return Ok(());
        };
        let rendered = Self::render_complete("check", cmd, Some("__health__"))?;
        self.exec(&rendered, None)
            .await
            .map(|_| ())
            .map_err(|e| Self::failure_to_error("check", e, self.timeout))
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let rendered = Self::render_complete("pull", &self.pull_command, Some(key))?;
        match self.exec(&rendered, None).await {
            Ok(v) if !v.is_empty() => Ok(Some(SecretValue {
                key: key.to_string(),
                value: v,
                metadata: HashMap::new(),
            })),
            // Empty stdout (the command ran and printed nothing) or exit
            // status 1 (the convention for "no such key", `grep`'s included)
            // mean "not present". A hang is NOT a normal failure: it is
            // reported rather than answered with None.
            Ok(_) => Ok(None),
            Err(ExecFailure::Exit { code: 1, .. }) => Ok(None),
            // Any other status is the command being broken — a typo, a
            // missing binary (127), a permission error, a dead backend (2+)
            // — and must not read as "the secret is absent", which would
            // silently skip the value's format checks and mask an outage.
            Err(e) => Err(Self::failure_to_error("pull", e, self.timeout)),
        }
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.list_keys().await?;
        let mut out = Vec::new();
        for k in keys {
            if let Some(v) = self.get(&k).await? {
                out.push(v);
            }
        }
        Ok(out)
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        // WriteResult is decided by prior existence (the conformance
        // contract: first set Created, second Updated).
        let existed = self.exists(key).await?;
        let rendered = Self::render_complete("push", &self.push_command, Some(key))?;
        self.exec(&rendered, Some(value))
            .await
            .map_err(|e| Self::failure_to_error("push", e, self.timeout))?;
        Ok(if existed {
            WriteResult::Updated
        } else {
            WriteResult::Created
        })
    }

    async fn delete(&self, _key: &str) -> Result<DeleteResult, ProviderError> {
        Err(ProviderError::Unsupported(
            "shell provider does not support delete".into(),
        ))
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        if let Some(cmd) = &self.exists_command {
            let rendered = Self::render_complete("exists", cmd, Some(key))?;
            match self.exec(&rendered, None).await {
                // Case- and whitespace-insensitive: `echo TRUE`, `echo " yes "`
                // and a trailing `\r` all mean present. Anything else is absent.
                Ok(out) => Ok(matches!(
                    out.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes"
                )),
                // Exit status 1 is the member's "absent" answer (`grep -q`
                // does this); any other status is the command being broken
                // and is reported, not counted as "absent".
                Err(ExecFailure::Exit { code: 1, .. }) => Ok(false),
                Err(e) => Err(Self::failure_to_error("exists", e, self.timeout)),
            }
        } else {
            Ok(self.get(key).await?.is_some())
        }
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let rendered = Self::render_complete("list", &self.list_command, None)?;
        let out = self
            .exec(&rendered, None)
            .await
            .map_err(|e| Self::failure_to_error("list", e, self.timeout))?;
        Ok(out
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::conformance::run_suite;

    /// A shell provider over a flat `KEY=value` file. Placeholders are bare
    /// (the documented contract — the tool adds the quoting). `push_command`
    /// upserts (the conformance round-trip updates an existing key).
    fn file_store(file: &std::path::Path) -> ShellProvider {
        let f = file.to_str().unwrap();
        ShellProvider::new(
            "file-store".into(),
            format!(
                "grep -v ^{{{{key}}}}= {f} > {f}.tmp; {{ printf '%s=' {{{{key}}}}; cat; printf '\\n'; }} >> {f}.tmp; mv {f}.tmp {f}"
            ),
            format!("grep ^{{{{key}}}}= {f} | head -1 | cut -d= -f2-"),
            Some("true".into()),
            format!("cut -d= -f1 {f}"),
            Some(format!(
                "grep -q ^{{{{key}}}}= {f} && echo true || echo false"
            )))
    }

    fn tmp_file() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("store.txt"), "").unwrap();
        dir
    }

    #[tokio::test]
    async fn round_trip_set_get_exists_list() {
        let dir = tmp_file();
        let p = file_store(&dir.path().join("store.txt"));

        assert!(!p.exists("MY_KEY").await.unwrap());
        assert!(matches!(
            p.set("MY_KEY", "my_value").await.unwrap(),
            WriteResult::Created
        ));
        assert!(matches!(
            p.set("MY_KEY", "my_value2").await.unwrap(),
            WriteResult::Updated
        ));
        let v = p.get("MY_KEY").await.unwrap().unwrap();
        assert_eq!(v.value, "my_value2");
        assert!(p.exists("MY_KEY").await.unwrap());
        assert!(p.list_keys().await.unwrap().contains(&"MY_KEY".to_string()));
    }

    #[tokio::test]
    async fn substitution_cannot_inject_shell_syntax() {
        let dir = tmp_file();
        let marker = dir.path().join("pwned");
        let f = dir.path().join("store.txt");
        let sf = f.to_str().unwrap();
        let mf = marker.to_str().unwrap();
        // Placeholders are bare (the documented contract): each becomes one
        // complete quoted shell word.
        let p = ShellProvider::new(
            "inj".into(),
            format!("{{ printf '%s=' {{{{key}}}}; cat; printf '\\n'; }} >> {sf}"),
            format!("grep ^{{{{key}}}}= {sf} | head -1 | cut -d= -f2-"),
            None,
            "echo K".to_string(),
            None,
        );

        let evil_value = format!("$(touch {mf}); '; touch {mf}; '");
        p.set("K1", &evil_value).await.unwrap();
        assert_eq!(p.get("K1").await.unwrap().unwrap().value, evil_value);

        let evil_key = format!("K2; touch {mf}; '");
        p.set(&evil_key, "v").await.unwrap();
        assert_eq!(p.get(&evil_key).await.unwrap().unwrap().value, "v");

        assert!(
            !marker.exists(),
            "substitution must not execute injected shell syntax"
        );
    }

    #[tokio::test]
    async fn hanging_commands_are_stopped_and_reported() {
        let p = ShellProvider::new(
            "slow".into(),
            "sleep 5".into(),
            "sleep 5".into(),
            None,
            "echo K".to_string(),
            None,
        )
        .with_timeout(Duration::from_millis(100));

        // push: an error that reports the timeout.
        let err = p.set("K", "v").await.unwrap_err().to_string();
        assert!(err.contains("timed out"), "{err}");
        // pull: a hang is reported, not answered with "not present".
        let err = p.get("K").await.unwrap_err().to_string();
        assert!(err.contains("timed out"), "{err}");
    }

    #[tokio::test]
    async fn failing_pull_means_absent_and_failing_push_reports_exit_code() {
        // Exit 1 is the "no such key" convention (`grep`, `test`, `[`).
        let absent = ShellProvider::new(
            "absent".into(),
            "exit 7".into(),
            "exit 1".into(),
            None,
            "echo K".to_string(),
            None,
        );
        assert!(absent.get("K").await.unwrap().is_none());
        // Any other status is a broken command, not an absent secret.
        let broken = ShellProvider::new(
            "broken".into(),
            "exit 7".into(),
            "exit 3".into(),
            None,
            "echo K".to_string(),
            None,
        );
        let err = broken.get("K").await.unwrap_err().to_string();
        assert!(err.contains("exit code 3"), "{err}");
        let p = ShellProvider::new(
            "fails".into(),
            "exit 7".into(),
            "exit 1".into(),
            None,
            "echo K".to_string(),
            Some("echo false".into()),
        );
        let err = p.set("K", "v").await.unwrap_err().to_string();
        assert!(err.contains("exit code 7"), "{err}");
        // A failing check_command is an error reporting the exit code.
        let p2 = ShellProvider::new(
            "fails2".into(),
            "exit 7".into(),
            "exit 3".into(),
            Some("exit 9".into()),
            "echo K".to_string(),
            None,
        );
        let err = p2.health_check().await.unwrap_err().to_string();
        assert!(err.contains("exit code 9"), "{err}");
    }

    #[tokio::test]
    async fn partial_secret_on_stderr_is_suppressed_when_stdin_write_fails() {
        let prefix = "TOPSECRET1234";
        let secret = format!("{prefix}{}", "X".repeat(200_000));
        // Read and echo only a prefix, then close stdin and fail. The
        // remaining large write must fail while the exit status stays 7.
        let p = ShellProvider::new(
            "partial-leak".into(),
            "dd bs=1 count=13 1>&2 2>/dev/null; exec 0<&-; exit 7".into(),
            "exit 1".into(),
            None,
            "echo K".into(),
            Some("echo false".into()),
        );
        let err = p.set("K", &secret).await.unwrap_err().to_string();
        assert!(err.contains("exit code 7"), "{err}");
        assert!(
            !err.contains(prefix),
            "partial secret leaked in error: {err}"
        );
    }

    #[tokio::test]
    async fn secret_values_never_appear_in_errors() {
        let p = ShellProvider::new(
            "leaky".into(),
            // The command itself echoes the value to stderr before failing.
            "cat >&2; exit 7".into(),
            "exit 1".into(),
            None,
            "echo K".to_string(),
            // `set` probes existence first; a broken pull must not be that probe.
            Some("echo false".into()),
        );
        let err = p.set("K", "SUPER_SECRET").await.unwrap_err().to_string();
        assert!(err.contains("exit code 7"), "{err}");
        assert!(
            !err.contains("SUPER_SECRET"),
            "the secret value leaked into the error: {err}"
        );
        assert!(err.contains("[redacted]"), "{err}");
    }

    #[tokio::test]
    async fn exists_accepts_true_1_yes_and_falls_back_to_get() {
        let dir = tmp_file();
        let f = dir.path().join("store.txt");
        let sf = f.to_str().unwrap();
        for (out, expected) in [("true", true), ("1", true), ("yes", true), ("no", false)] {
            let p = ShellProvider::new(
                "ex".into(),
                format!("{{ printf '%s=' {{{{key}}}}; cat; printf '\\n'; }} >> {sf}"),
                format!("grep ^{{{{key}}}}= {sf} | head -1 | cut -d= -f2-"),
                None,
                "echo K".to_string(),
                Some(format!("echo {out}")),
            );
            assert_eq!(p.exists("K").await.unwrap(), expected, "echo {out}");
        }
        // Without exists_command, existence falls back to get.
        let p = ShellProvider::new(
            "ex-fallback".into(),
            format!("{{ printf '%s=' {{{{key}}}}; cat; printf '\\n'; }} >> {sf}"),
            format!("grep ^{{{{key}}}}= {sf} | head -1 | cut -d= -f2-"),
            None,
            "echo K".to_string(),
            None,
        );
        assert!(!p.exists("MISSING").await.unwrap());
        p.set("PRESENT", "v").await.unwrap();
        assert!(p.exists("PRESENT").await.unwrap());
    }

    /// A key containing `{{value}}` must not be expanded into the secret
    /// during a second substitution pass.
    #[tokio::test]
    async fn a_key_containing_a_placeholder_is_not_re_expanded() {
        let dir = tmp_file();
        let f = dir.path().join("store.txt").to_str().unwrap().to_string();
        let p = ShellProvider::new(
            "nested".into(),
            format!("printf '%s\\n' {{{{key}}}} > {f}.key; cat > {f}.val"),
            "echo x".into(),
            None,
            "true".into(),
            None,
        );
        p.set("A{{value}}B", "THE_SECRET").await.unwrap();
        let received_key = std::fs::read_to_string(format!("{f}.key")).unwrap();
        assert_eq!(
            received_key.trim_end(),
            "A{{value}}B",
            "key was re-expanded"
        );
        let received_value = std::fs::read_to_string(format!("{f}.val")).unwrap();
        assert_eq!(received_value.trim_end(), "THE_SECRET");
    }

    /// Stdout decoding must keep the value's own leading/trailing spaces and
    /// any extra line, removing only the command's line terminator.
    #[tokio::test]
    async fn stdout_keeps_the_values_own_whitespace_and_lines() {
        let p = ShellProvider::new(
            "pad".into(),
            "true".into(),
            "printf '  padded  \\n'".into(),
            None,
            "echo K".into(),
            None,
        );
        assert_eq!(p.get("K").await.unwrap().unwrap().value, "  padded  ");

        let multi = ShellProvider::new(
            "multi".into(),
            "true".into(),
            "printf 'line1\\nline2\\n'".into(),
            None,
            "echo K".into(),
            None,
        );
        assert_eq!(multi.get("K").await.unwrap().unwrap().value, "line1\nline2");

        assert_eq!(decode_stdout(b"v\r\n"), "v");
        assert_eq!(decode_stdout(b"v"), "v");
        assert_eq!(decode_stdout(b""), "");
    }

    /// A command that could not even run (127) or failed hard (2+) is broken,
    /// not evidence that the secret is absent — exit 1 is the "absent" answer.
    #[tokio::test]
    async fn a_broken_pull_command_is_an_error_not_an_absent_secret() {
        let p = ShellProvider::new(
            "typo".into(),
            "true".into(),
            "definitely-not-installed get {{key}}".into(),
            None,
            "echo K".into(),
            None,
        );
        let err = p.get("K").await.unwrap_err().to_string();
        assert!(err.contains("exit code 127"), "{err}");

        let hard = ShellProvider::new(
            "dead-backend".into(),
            "true".into(),
            "exit 2".into(),
            None,
            "echo K".into(),
            None,
        );
        let err = hard.get("K").await.unwrap_err().to_string();
        assert!(err.contains("exit code 2"), "{err}");

        // The documented "not present" answer is still exit 1 / empty stdout.
        let absent = ShellProvider::new(
            "absent".into(),
            "true".into(),
            "exit 1".into(),
            None,
            "echo K".into(),
            None,
        );
        assert!(absent.get("K").await.unwrap().is_none());
    }

    /// `exists_command` output is matched case-insensitively and without
    /// surrounding whitespace.
    #[tokio::test]
    async fn exists_accepts_affirmative_output_variants() {
        for out in ["true", "TRUE", "Yes", " yes ", "1"] {
            let p = ShellProvider::new(
                "ex".into(),
                "true".into(),
                "exit 1".into(),
                None,
                "echo K".into(),
                Some(format!("printf '%s\\n' '{out}'")),
            );
            assert!(p.exists("K").await.unwrap(), "should be present: {out:?}");
        }
        for out in ["no", "false", "", "0", "yes please"] {
            let p = ShellProvider::new(
                "ex".into(),
                "true".into(),
                "exit 1".into(),
                None,
                "echo K".into(),
                Some(format!("printf '%s\\n' '{out}'")),
            );
            assert!(!p.exists("K").await.unwrap(), "should be absent: {out:?}");
        }
    }

    /// A template that cannot be fully substituted is a configuration error,
    /// not a command that silently receives a literal `{{value}}`.
    #[tokio::test]
    async fn an_unsubstituted_placeholder_is_a_validation_error() {
        let p = ShellProvider::new(
            "bad".into(),
            "true".into(),
            "echo {{value}} {{key}}".into(),
            None,
            "echo {{value}}".into(),
            Some("echo {{value}}".into()),
        );
        for err in [
            p.get("K").await.unwrap_err().to_string(),
            p.list_keys().await.unwrap_err().to_string(),
            p.exists("K").await.unwrap_err().to_string(),
        ] {
            assert!(err.contains("{{value}}"), "{err}");
        }
    }

    /// Another template engine's `{{...}}` (docker/kubectl `--format`) is not
    /// a SecretWeaver placeholder and must pass through untouched.
    #[tokio::test]
    async fn foreign_template_braces_pass_through() {
        let dir = tmp_file();
        let lit = dir.path().join("lit");
        let p = ShellProvider::new(
            "dockerish".into(),
            format!("printf '%s' '{{{{.Names}}}}' > {}", lit.display()),
            "printf '%s' '{{.Names}}'; exit 1".into(),
            Some("echo '{{.State}}'".into()),
            "echo '{{.Names}}'".into(),
            Some("echo '{{.Names}}'".into()),
        );
        p.set("K", "v").await.unwrap();
        assert_eq!(std::fs::read_to_string(&lit).unwrap(), "{{.Names}}");
        // No placeholder was left unfilled, so the template is legal.
        assert!(p.health_check().await.is_ok());
        assert!(p.list_keys().await.unwrap().contains(&"{{.Names}}".into()));
        assert!(!p.exists("K").await.unwrap());
    }

    /// An empty secret value must not become an empty redaction needle
    /// (`replace("")` would insert the marker between every character).
    #[tokio::test]
    async fn an_empty_secret_does_not_garble_error_output() {
        let p = ShellProvider::new(
            "empty".into(),
            "echo 'storage rejected the write' >&2; exit 7".into(),
            "exit 1".into(),
            None,
            "echo K".into(),
            Some("echo false".into()),
        );
        let err = p.set("K", "").await.unwrap_err().to_string();
        assert_eq!(
            err,
            "push command failed with exit code 7: storage rejected the write"
        );
    }

    /// A timeout must stop descendants too: `kill_on_drop` reaches only the
    /// shell, so a backgrounded child used to outlive the reported timeout.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_timeout_kills_the_commands_process_group() {
        let dir = tempfile::TempDir::new().unwrap();
        let marker = dir.path().join("survived");
        let p = ShellProvider::new(
            "hang".into(),
            format!("sh -c 'sleep 1; echo yes > {}' & wait", marker.display()),
            "exit 1".into(),
            None,
            "echo K".into(),
            Some("echo false".into()),
        )
        .with_timeout(Duration::from_millis(150));
        let err = p.set("K", "v").await.unwrap_err().to_string();
        assert!(err.contains("timed out"), "{err}");
        // The child would write after its sleep if the group survived.
        tokio::time::sleep(Duration::from_millis(2500)).await;
        assert!(
            !marker.exists(),
            "a backgrounded child outlived the timeout"
        );
    }

    #[tokio::test]
    async fn conformance_suite_passes_for_declared_capabilities() {
        let dir = tmp_file();
        let p = file_store(&dir.path().join("store.txt"));
        let failures = run_suite(&p).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }
}

#[cfg(test)]
mod sw04_tests {
    use super::*;

    /// The write result must be retained: a command that closes stdin and
    /// then exits 0 must not let `set`/`push` report success when the
    /// secret could not be delivered (PR #114 review finding 1, P1).
    #[tokio::test]
    async fn stdin_write_failure_is_an_error_even_when_the_command_exits_zero() {
        let dir = tempfile::TempDir::new().unwrap();
        let f = dir.path().join("store.txt");
        let p = ShellProvider::new(
            "s".into(),
            format!(
                "exec 0<&-; sleep 0.5; echo K=STORED > {}",
                f.to_str().unwrap()
            ),
            "true".into(),
            None,
            "echo K".into(),
            None,
        );
        // Sizeable: larger than a pipe buffer, so the write cannot complete
        // into the buffer after the child closes its read end.
        let big = "S".repeat(200_000);
        let err = p.set("K", &big).await.unwrap_err().to_string();
        assert!(err.contains("stdin"), "wrong error: {err}");
    }

    #[tokio::test]
    async fn template_with_inline_value_is_a_configuration_error() {
        let dir = tempfile::TempDir::new().unwrap();
        let f = dir.path().join("store.txt");
        let p = ShellProvider::new(
            "bad".into(),
            format!("echo K={{{{value}}}} > {}", f.to_str().unwrap()),
            "true".into(),
            None,
            "echo K".into(),
            None,
        );
        let err = p.set("K", "SECRET").await.unwrap_err().to_string();
        assert!(
            err.contains("{{value}} is no longer substituted inline"),
            "wrong error: {err}"
        );
    }

    /// The push_command runs a small external probe executable (compiled
    /// with `cc`) that records its own argv and environ and reads stdin to
    /// EOF. The sentinel must be in neither argv nor env; stdin must hold
    /// the exact value bytes. A `ps`-style shell probe is deliberately not
    /// used: it could inspect the template shell instead of the consumer.
    #[cfg(unix)]
    #[tokio::test]
    async fn probe_executable_sees_no_sentinel_in_argv_or_environ() {
        let dir = tempfile::TempDir::new().unwrap();
        let probe_c = dir.path().join("probe.c");
        let probe_bin = dir.path().join("probe");
        std::fs::write(
            &probe_c,
            r#"#include <stdio.h>
extern char **environ;
int main(int argc, char **argv) {
    FILE *f; int i;
    if (argc >= 2) { f = fopen(argv[1], "w"); for (i = 0; environ[i]; i++) fprintf(f, "%s\n", environ[i]); fclose(f); }
    if (argc >= 3) { f = fopen(argv[2], "w"); for (i = 0; i < argc; i++) fprintf(f, "%s\n", argv[i]); fclose(f); }
    if (argc >= 4) { f = fopen(argv[3], "w"); int c; while ((c = getchar()) != EOF) fputc(c, f); fclose(f); }
    return 0;
}
"#,
        )
        .unwrap();
        let compiled = std::process::Command::new("cc")
            .arg("-o")
            .arg(&probe_bin)
            .arg(&probe_c)
            .status();
        match compiled {
            Ok(s) if s.success() => {}
            _ => {
                eprintln!("skipping probe test: no working cc");
                return;
            }
        }
        let env_file = dir.path().join("env.txt");
        let argv_file = dir.path().join("argv.txt");
        let stdin_file = dir.path().join("stdin.txt");
        let sentinel = "SENTINEL_PROBE_VALUE_9x";
        let p = ShellProvider::new(
            "probe".into(),
            format!(
                "{} {} {} {}",
                probe_bin.to_str().unwrap(),
                env_file.to_str().unwrap(),
                argv_file.to_str().unwrap(),
                stdin_file.to_str().unwrap()
            ),
            "true".into(),
            None,
            "echo K".into(),
            None,
        );
        p.set("K", sentinel).await.unwrap();
        let envs = std::fs::read_to_string(&env_file).unwrap();
        let argv = std::fs::read_to_string(&argv_file).unwrap();
        let stdin = std::fs::read(&stdin_file).unwrap();
        assert!(!envs.contains(sentinel), "sentinel in environ: {envs}");
        assert!(!argv.contains(sentinel), "sentinel in argv: {argv}");
        assert_eq!(stdin, sentinel.as_bytes(), "stdin bytes differ");
    }

    #[tokio::test]
    async fn value_survives_the_stdin_transport_byte_for_byte() {
        let dir = tempfile::TempDir::new().unwrap();
        let out = dir.path().join("value.bin");
        let p = ShellProvider::new(
            "stdin".into(),
            format!("cat > {}", out.to_str().unwrap()),
            "true".into(),
            None,
            "echo K".into(),
            None,
        );
        let value = "sp aced 'quo\"te' \\back\ntrailing\n";
        p.set("K", value).await.unwrap();
        let got = std::fs::read(&out).unwrap();
        assert_eq!(
            got,
            value.as_bytes(),
            "value must survive the stdin transport byte for byte (EOF from the closed pipe)"
        );
    }
}
