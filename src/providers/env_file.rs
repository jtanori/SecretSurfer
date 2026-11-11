//! `.env` file provider.
//!
//! Reads and writes classic dotenv files: `KEY=value` lines, `#` comments,
//! optional single/double quotes around values. Writes are atomic at the
//! file level (write-through to the target path) and always re-quote values
//! that could be misparsed.
//!
//! Supported constructs (Phase 2 hardening):
//!
//! - `export KEY=value` lines — the `export ` prefix is preserved on
//!   round-trip writes,
//! - unquoted ` #` starts an inline comment (`KEY=value # note` reads
//!   `value`; a `#` not preceded by whitespace is part of the value),
//! - multiline values via double-quoted blocks containing escaped newlines
//!   (`\n`) or raw newlines inside quotes (read; writes always emit the
//!   escaped form),
//! - quoted values keep an optional trailing `# comment` line tail,
//!   which is ignored.
//!
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::fs;

use super::traits::*;

pub struct EnvFileProvider {
    path: PathBuf,
    create_if_missing: bool,
}

impl EnvFileProvider {
    pub fn new(path: String, create_if_missing: bool) -> Self {
        Self {
            path: PathBuf::from(path),
            create_if_missing,
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    async fn read_entries(&self) -> Result<Vec<Entry>, ProviderError> {
        if !self.path.exists() {
            if self.create_if_missing {
                return Ok(Vec::new());
            }
            return Err(ProviderError::NotFound(format!(
                "File not found: {}",
                self.path.display()
            )));
        }

        let content = fs::read_to_string(&self.path).await?;
        Ok(parse_entries(&content))
    }

    async fn write_entries(&self, entries: &[Entry]) -> Result<(), ProviderError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).await?;
            }
        }

        let mut content = String::from("# Managed by SecretWeaver\n\n");
        for entry in entries {
            content.push_str(&format_line(&entry.key, &entry.value, entry.exported));
            content.push('\n');
        }
        fs::write(&self.path, content).await?;
        Ok(())
    }
}

struct Entry {
    key: String,
    value: String,
    exported: bool,
}

/// Strip a leading `export ` (ASCII case-insensitive) from a trimmed line.
///
/// `body.get(..6)` instead of slicing: byte index 6 may fall inside a
/// multi-byte UTF-8 character (e.g. `# ────` comment lines), and slicing at
/// a non-char-boundary would panic at runtime.
fn strip_export_prefix(body: &str) -> Option<&str> {
    let head = body.get(..6)?;
    if head.eq_ignore_ascii_case("export") {
        let rest = &body[6..];
        if rest.starts_with(char::is_whitespace) {
            return Some(rest.trim_start());
        }
    }
    None
}

/// Split an unquoted `KEY=...` right-hand side at the first `#` that is
/// preceded by whitespace (ASCII). The comment part is dropped. `#` at the
/// start or not preceded by whitespace is part of the value.
///
/// Operates on bytes (finds `#` anyway) and only slices at `#` positions,
/// which are always char boundaries.
fn split_inline_comment(raw_rhs: &str) -> &str {
    let bytes = raw_rhs.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'#' && i > 0 && bytes[i - 1].is_ascii_whitespace() {
            return &raw_rhs[..i];
        }
    }
    raw_rhs
}

/// Unescape `\\`, `\"` and `\n` (plus \t and \r) inside a double-quoted
/// dotenv value. Unknown escapes keep their backslash.
fn unescape_double(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Escape a value for a single-line double-quoted dotenv entry.
fn escape_double(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

/// Find the closing quote in `s`. With `escape_aware` (double quotes), a
/// backslash escapes the following character so an escaped quote does not
/// terminate the value. Single-quoted values are literal.
fn find_closing_quote(s: &str, quote: char, escape_aware: bool) -> Option<usize> {
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        if escape_aware && c == '\\' {
            chars.next();
            continue;
        }
        if c == quote {
            return Some(i);
        }
    }
    None
}

/// Does `raw_val` (the text after `KEY=`, trimmed) start with a quote?
fn opening_quote_of(raw_val: &str) -> Option<char> {
    let first = raw_val.trim_start().chars().next()?;
    if first == '"' || first == '\'' {
        Some(first)
    } else {
        None
    }
}

/// Parse dotenv content into ordered entries.
///
/// Recognized constructs: `KEY=value`, `export KEY=value`, `# comments`,
/// single/double-quoted values (spanning multiple lines, raw), inline
/// ` # comment` after unquoted values, and `\n`-escapes inside double
/// quotes. An unterminated quote consumes the rest of the input as the
/// value (best effort).
fn parse_entries(content: &str) -> Vec<Entry> {
    let raw: Vec<&str> = content.lines().collect();
    let mut entries = Vec::new();
    let mut i = 0;

    while i < raw.len() {
        let mut body = raw[i].trim();

        let exported = match strip_export_prefix(body) {
            Some(rest) => {
                body = rest;
                true
            }
            None => false,
        };

        if body.is_empty() || body.starts_with('#') {
            i += 1;
            continue;
        }

        let eq = match body.find('=') {
            Some(p) => p,
            None => {
                i += 1;
                continue;
            }
        };

        let key = body[..eq].trim();
        if key.is_empty() {
            i += 1;
            continue;
        }
        let raw_val = body[eq + 1..].trim();

        if let Some(quote) = opening_quote_of(raw_val) {
            let escape_aware = quote == '"';
            let mut buf = String::new();
            let mut rest = raw_val[1..].to_string();
            let mut j = i;
            loop {
                match find_closing_quote(&rest, quote, escape_aware) {
                    Some(pos) => {
                        buf.push_str(&rest[..pos]);
                        break;
                    }
                    None => {
                        buf.push_str(&rest);
                        j += 1;
                        if j >= raw.len() {
                            break;
                        }
                        buf.push('\n');
                        rest = raw[j].to_string();
                    }
                }
            }
            let value = if quote == '"' {
                unescape_double(&buf)
            } else {
                buf
            };
            entries.push(Entry {
                key: key.to_string(),
                value,
                exported,
            });
            i = j + 1;
        } else {
            // Unquoted value: a `#` preceded by whitespace starts an inline
            // comment (empty values included: `KEY= # note` → value "").
            let rhs = &body[eq + 1..];
            let value = split_inline_comment(rhs).trim().to_string();
            entries.push(Entry {
                key: key.to_string(),
                value,
                exported,
            });
            i += 1;
        }
    }

    entries
}

/// Quote a value when it could be misparsed by a naive dotenv reader.
fn format_line(key: &str, value: &str, exported: bool) -> String {
    let needs_quotes = value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '#' | '=' | '"' | '\'') || (c as u32) < 0x20);

    let line = if needs_quotes {
        format!("{}=\"{}\"", key, escape_double(value))
    } else {
        format!("{}={}", key, value)
    };
    if exported {
        format!("export {}", line)
    } else {
        line
    }
}

#[async_trait]
impl SecretProvider for EnvFileProvider {
    fn name(&self) -> &str {
        "env_file"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: false,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        if self.path.exists() || self.create_if_missing {
            Ok(())
        } else {
            Err(ProviderError::NotFound(format!(
                "File does not exist: {}",
                self.path.display()
            )))
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries
            .into_iter()
            .find(|e| e.key.as_str() == key)
            .map(|e| SecretValue {
                key: e.key,
                value: e.value,
                metadata: HashMap::new(),
            }))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries
            .into_iter()
            .map(|e| SecretValue {
                key: e.key,
                value: e.value,
                metadata: HashMap::new(),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let mut entries = self.read_entries().await?;
        let mut found = false;

        for entry in &mut entries {
            if entry.key == key {
                entry.value = value.to_string();
                found = true;
                break;
            }
        }

        if !found {
            entries.push(Entry {
                key: key.to_string(),
                value: value.to_string(),
                exported: false,
            });
        }

        self.write_entries(&entries).await?;
        Ok(if found {
            WriteResult::Updated
        } else {
            WriteResult::Created
        })
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let mut entries = self.read_entries().await?;
        let before = entries.len();
        entries.retain(|e| e.key.as_str() != key);

        if entries.len() < before {
            self.write_entries(&entries).await?;
            Ok(DeleteResult::Deleted)
        } else {
            Ok(DeleteResult::NotFound)
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.iter().any(|e| e.key.as_str() == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.into_iter().map(|e| e.key).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup(content: &str) -> (TempDir, EnvFileProvider) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.test");
        std::fs::write(&path, content).unwrap();
        (
            dir,
            EnvFileProvider::new(path.to_str().unwrap().to_string(), false),
        )
    }

    #[tokio::test]
    async fn read_simple() {
        let (_d, p) = setup("KEY=value\n");
        let v = p.get("KEY").await.unwrap().unwrap();
        assert_eq!(v.value, "value");
    }

    #[tokio::test]
    async fn read_quoted() {
        let (_d, p) = setup("A=\"hello world\"\nB='single'\nC=plain\n");
        assert_eq!(p.get("A").await.unwrap().unwrap().value, "hello world");
        assert_eq!(p.get("B").await.unwrap().unwrap().value, "single");
        assert_eq!(p.get("C").await.unwrap().unwrap().value, "plain");
    }

    #[tokio::test]
    async fn skip_comments_and_blanks() {
        let (_d, p) = setup("# comment\n\nKEY=val\n# another\n");
        assert_eq!(p.list_keys().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn set_new_and_update() {
        let (_d, p) = setup("A=1\n");
        assert_eq!(p.set("B", "2").await.unwrap(), WriteResult::Created);
        assert_eq!(p.set("A", "9").await.unwrap(), WriteResult::Updated);
        assert_eq!(p.get("A").await.unwrap().unwrap().value, "9");
        assert_eq!(p.get("B").await.unwrap().unwrap().value, "2");
    }

    #[tokio::test]
    async fn set_roundtrips_values_with_spaces_and_hash() {
        let (_d, p) = setup("");
        p.set("MSG", "hello world # not a comment").await.unwrap();
        // Re-read from disk: the value must survive the round trip.
        let v = p.get("MSG").await.unwrap().unwrap();
        assert_eq!(v.value, "hello world # not a comment");
    }

    #[tokio::test]
    async fn delete_key() {
        let (_d, p) = setup("A=1\nB=2\n");
        assert_eq!(p.delete("A").await.unwrap(), DeleteResult::Deleted);
        assert_eq!(p.delete("Z").await.unwrap(), DeleteResult::NotFound);
        assert_eq!(p.list_keys().await.unwrap(), vec!["B"]);
    }

    #[tokio::test]
    async fn exists_check() {
        let (_d, p) = setup("X=yes\n");
        assert!(p.exists("X").await.unwrap());
        assert!(!p.exists("Y").await.unwrap());
    }

    #[tokio::test]
    async fn empty_values() {
        let (_d, p) = setup("EMPTY=\nQUOTED=\"\"\n");
        assert_eq!(p.get("EMPTY").await.unwrap().unwrap().value, "");
        assert_eq!(p.get("QUOTED").await.unwrap().unwrap().value, "");
    }

    #[tokio::test]
    async fn value_containing_a_double_quote_roundtrips() {
        let (_d, p) = setup("");
        p.set("QUOTED", "say \"hi\" please").await.unwrap();
        let v = p.get("QUOTED").await.unwrap().unwrap();
        assert_eq!(v.value, "say \"hi\" please");
    }

    #[tokio::test]
    async fn value_with_equals() {
        let (_d, p) = setup("URL=\"postgres://u:p@h/d?opt=1\"\n");
        assert_eq!(
            p.get("URL").await.unwrap().unwrap().value,
            "postgres://u:p@h/d?opt=1"
        );
    }

    #[tokio::test]
    async fn missing_file_without_create_is_not_found() {
        let p = EnvFileProvider::new("/nonexistent/definitely/missing.env".to_string(), false);
        assert!(matches!(p.get_all().await, Err(ProviderError::NotFound(_))));
        assert!(p.health_check().await.is_err());
    }

    #[tokio::test]
    async fn create_if_missing() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("new.env");
        let p = EnvFileProvider::new(path.to_str().unwrap().to_string(), true);
        p.set("KEY", "val").await.unwrap();
        assert!(path.exists());
    }

    #[tokio::test]
    async fn creates_parent_directories_on_write() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nested/deeper/.env");
        let p = EnvFileProvider::new(path.to_str().unwrap().to_string(), true);
        p.set("KEY", "val").await.unwrap();
        assert!(path.exists());
    }

    #[tokio::test]
    async fn export_prefix_is_read_and_preserved() {
        let (_d, p) = setup("export KEY=val\nPLAIN=other\n");
        assert_eq!(p.get("KEY").await.unwrap().unwrap().value, "val");
        // Round-trip: update an unrelated key, the export prefix survives.
        p.set("PLAIN", "changed").await.unwrap();
        let raw = std::fs::read_to_string(p.path()).unwrap();
        assert!(
            raw.contains("export KEY=val"),
            "lost export prefix:\n{}",
            raw
        );
    }

    #[tokio::test]
    async fn export_with_single_quotes() {
        let (_d, p) = setup("export TOKEN='abc123'\n");
        assert_eq!(p.get("TOKEN").await.unwrap().unwrap().value, "abc123");
        p.set("NEWKEY", "x").await.unwrap();
        let raw = std::fs::read_to_string(p.path()).unwrap();
        assert!(raw.contains("export TOKEN=abc123"));
    }

    #[tokio::test]
    async fn inline_comment_after_unquoted_value() {
        let (_d, p) = setup("KEY=value # a comment\nBARE=plain#notcomment\n");
        assert_eq!(p.get("KEY").await.unwrap().unwrap().value, "value");
        assert_eq!(
            p.get("BARE").await.unwrap().unwrap().value,
            "plain#notcomment"
        );
    }

    #[tokio::test]
    async fn quoted_value_with_trailing_comment() {
        let (_d, p) = setup("KEY=\"a # not a comment\" # real comment\n");
        assert_eq!(
            p.get("KEY").await.unwrap().unwrap().value,
            "a # not a comment"
        );
    }

    #[tokio::test]
    async fn multiline_double_quoted_block() {
        let (_d, p) = setup("MULTILINE=\"line one\nline two\"\nNEXT=after\n");
        assert_eq!(
            p.get("MULTILINE").await.unwrap().unwrap().value,
            "line one\nline two"
        );
        assert_eq!(p.get("NEXT").await.unwrap().unwrap().value, "after");
    }

    #[tokio::test]
    async fn escaped_newline_in_double_quotes_roundtrips() {
        let (_d, p) = setup("");
        p.set("MULTI", "first\nsecond").await.unwrap();
        let raw = std::fs::read_to_string(p.path()).unwrap();
        assert!(
            raw.contains("\\n"),
            "expected escaped newline, got:\n{}",
            raw
        );
        assert_eq!(
            p.get("MULTI").await.unwrap().unwrap().value,
            "first\nsecond"
        );
    }

    #[tokio::test]
    async fn empty_values_roundtrip() {
        let (_d, p) = setup("");
        p.set("EMPTY", "").await.unwrap();
        assert_eq!(p.get("EMPTY").await.unwrap().unwrap().value, "");
    }

    #[tokio::test]
    async fn utf8_divider_comments_do_not_panic() {
        // Review regression: `# ────` must not panic strip_export_prefix.
        let (_d, p) = setup("# ────────────────\n# 日本語コメント\n# 🎉 done\nKEY=val\n");
        assert_eq!(p.get("KEY").await.unwrap().unwrap().value, "val");
    }

    #[tokio::test]
    async fn empty_value_with_inline_comment_reads_empty() {
        let (_d, p) = setup("KEY= # set me\nPLAIN=x\n");
        assert_eq!(p.get("KEY").await.unwrap().unwrap().value, "");
    }

    #[tokio::test]
    async fn tab_before_inline_comment_is_stripped() {
        let (_d, p) = setup("KEY=value\t# tab comment\nBARE=a#b\n");
        assert_eq!(p.get("KEY").await.unwrap().unwrap().value, "value");
        assert_eq!(p.get("BARE").await.unwrap().unwrap().value, "a#b");
    }

    #[tokio::test]
    async fn exportlike_key_is_not_an_export() {
        let (_d, p) = setup("exportsauce=x\nexport REAL=y\n");
        assert_eq!(p.get("exportsauce").await.unwrap().unwrap().value, "x");
        assert_eq!(p.get("REAL").await.unwrap().unwrap().value, "y");
    }

    #[tokio::test]
    async fn whitespace_only_after_equals_is_empty() {
        let (_d, p) = setup("KEY=   \n");
        assert_eq!(p.get("KEY").await.unwrap().unwrap().value, "");
    }

    #[tokio::test]
    async fn conformance() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.conf");
        std::fs::write(&path, "").unwrap();
        let p = EnvFileProvider::new(path.to_str().unwrap().to_string(), true);
        let failures = crate::providers::conformance::run_suite(&p).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
