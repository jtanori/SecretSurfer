//! Shell provider (#14, FR-PRV-1/FR-PRV-5): user-defined commands run
//! through `sh -c` with `{{key}}` and `{{value}}` placeholders.
//!
//! # Substitution safety
//!
//! Each placeholder is replaced by a **complete, single-quoted shell word**
//! (embedded quotes escaped as `'\''`), so neither the key nor the value can
//! inject shell syntax — this replaces the proposal's partial escape (it
//! escaped the value only, and only for quote-free values). Templates
//! should use the placeholders bare (e.g. `echo {{key}}={{value}} >> f`),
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
    list_command: Option<String>,
    exists_command: Option<String>,
    timeout: Duration,
}

impl ShellProvider {
    pub fn new(
        name: String,
        push_command: String,
        pull_command: String,
        check_command: Option<String>,
        list_command: Option<String>,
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

    /// Render a template: `{{key}}` and `{{value}}` are each replaced by a
    /// complete single-quoted shell word, so substitution cannot inject
    /// shell syntax through either of them.
    fn render(template: &str, key: Option<&str>, value: Option<&str>) -> String {
        let mut cmd = template.to_string();
        if let Some(k) = key {
            cmd = cmd.replace("{{key}}", &sh_quote(k));
        }
        if let Some(v) = value {
            cmd = cmd.replace("{{value}}", &sh_quote(v));
        }
        cmd
    }

    /// Run a rendered command with `sh -c`, capturing stdout.
    ///
    /// `secret` (when set — only `push_command` ever sees the value) is
    /// redacted from any captured stderr before it can reach an error.
    async fn exec(&self, command: &str, secret: Option<&str>) -> Result<String, ExecFailure> {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(command);
        // Killing on drop turns a timed-out `output()` future into a killed
        // child instead of an orphan that keeps running.
        cmd.kill_on_drop(true);

        let output = match tokio::time::timeout(self.timeout, cmd.output()).await {
            Ok(result) => result.map_err(|e| ExecFailure::Spawn(e.to_string()))?,
            Err(_) => return Err(ExecFailure::Timeout),
        };

        if !output.status.success() {
            let mut stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if let Some(v) = secret {
                stderr = stderr.replace(v, "[redacted]");
            }
            return Err(ExecFailure::Exit {
                code: output.status.code().unwrap_or(-1),
                stderr,
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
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
        }
    }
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
}

#[async_trait]
impl SecretProvider for ShellProvider {
    fn name(&self) -> &str {
        &self.display_name
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: self.list_command.is_some(),
            can_delete: false,
            supports_scoping: false,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        let Some(cmd) = &self.check_command else {
            return Ok(());
        };
        let rendered = Self::render(cmd, Some("__health__"), None);
        self.exec(&rendered, None)
            .await
            .map(|_| ())
            .map_err(|e| Self::failure_to_error("check", e, self.timeout))
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let rendered = Self::render(&self.pull_command, Some(key), None);
        match self.exec(&rendered, None).await {
            Ok(v) if !v.is_empty() => Ok(Some(SecretValue {
                key: key.to_string(),
                value: v,
                metadata: HashMap::new(),
            })),
            // Empty stdout or a failing pull_command both mean "not
            // present" (issue #14). A hang is NOT a normal failure: it is
            // reported rather than answered with None.
            Ok(_) => Ok(None),
            Err(ExecFailure::Exit { .. }) => Ok(None),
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
        let rendered = Self::render(&self.push_command, Some(key), Some(value));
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
            let rendered = Self::render(cmd, Some(key), None);
            match self.exec(&rendered, None).await {
                Ok(out) => Ok(out == "true" || out == "1" || out == "yes"),
                // A failing exists_command answers "absent" (proposal
                // semantics); a hang is reported.
                Err(ExecFailure::Exit { .. }) => Ok(false),
                Err(e) => Err(Self::failure_to_error("exists", e, self.timeout)),
            }
        } else {
            Ok(self.get(key).await?.is_some())
        }
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let Some(cmd) = &self.list_command else {
            return Err(ProviderError::Unsupported(
                "no list_command configured".into(),
            ));
        };
        let rendered = Self::render(cmd, None, None);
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
                "grep -v ^{{{{key}}}}= {f} > {f}.tmp; echo {{{{key}}}}={{{{value}}}} >> {f}.tmp; mv {f}.tmp {f}"
            ),
            format!("grep ^{{{{key}}}}= {f} | head -1 | cut -d= -f2-"),
            Some("true".into()),
            Some(format!("cut -d= -f1 {f}")),
            Some(format!(
                "grep -q ^{{{{key}}}}= {f} && echo true || echo false"
            )),
        )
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
            format!("echo {{{{key}}}}={{{{value}}}} >> {sf}"),
            format!("grep ^{{{{key}}}}= {sf} | head -1 | cut -d= -f2-"),
            None,
            None,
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
            None,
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
        let p = ShellProvider::new(
            "fails".into(),
            "exit 7".into(),
            "exit 3".into(),
            None,
            None,
            None,
        );
        assert!(p.get("K").await.unwrap().is_none());
        let err = p.set("K", "v").await.unwrap_err().to_string();
        assert!(err.contains("exit code 7"), "{err}");
        // A failing check_command is an error reporting the exit code.
        let p2 = ShellProvider::new(
            "fails2".into(),
            "exit 7".into(),
            "exit 3".into(),
            Some("exit 9".into()),
            None,
            None,
        );
        let err = p2.health_check().await.unwrap_err().to_string();
        assert!(err.contains("exit code 9"), "{err}");
    }

    #[tokio::test]
    async fn secret_values_never_appear_in_errors() {
        let p = ShellProvider::new(
            "leaky".into(),
            // The command itself echoes the value to stderr before failing.
            "echo '{{value}}' >&2; exit 7".into(),
            "exit 3".into(),
            None,
            None,
            None,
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
                format!("echo {{{{key}}}}={{{{value}}}} >> {sf}"),
                format!("grep ^{{{{key}}}}= {sf} | head -1 | cut -d= -f2-"),
                None,
                None,
                Some(format!("echo {out}")),
            );
            assert_eq!(p.exists("K").await.unwrap(), expected, "echo {out}");
        }
        // Without exists_command, existence falls back to get.
        let p = ShellProvider::new(
            "ex-fallback".into(),
            format!("echo {{{{key}}}}={{{{value}}}} >> {sf}"),
            format!("grep ^{{{{key}}}}= {sf} | head -1 | cut -d= -f2-"),
            None,
            None,
            None,
        );
        assert!(!p.exists("MISSING").await.unwrap());
        p.set("PRESENT", "v").await.unwrap();
        assert!(p.exists("PRESENT").await.unwrap());
    }

    #[tokio::test]
    async fn conformance_suite_passes_for_declared_capabilities() {
        let dir = tmp_file();
        let p = file_store(&dir.path().join("store.txt"));
        let failures = run_suite(&p).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
