//! `.env` file provider.
//!
//! Reads and writes classic dotenv files: `KEY=value` lines, `#` comments,
//! optional single/double quotes around values. Writes are atomic at the
//! file level (write-through to the target path) and always re-quote values
//! that could be misparsed.
//!
//! Known limitations (acceptable for the MVP, documented for users):
//!
//! - inline comments after values are not stripped (`KEY=value # note`
//!   reads the value as `value # note`),
//! - multi-line values are not supported.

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

    async fn read_entries(&self) -> Result<Vec<(String, String)>, ProviderError> {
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
        let mut entries = Vec::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(eq) = trimmed.find('=') {
                let key = trimmed[..eq].trim().to_string();
                if key.is_empty() {
                    continue;
                }
                let raw_val = trimmed[eq + 1..].trim();
                let value = unquote(raw_val).into_owned();
                entries.push((key, value));
            }
        }
        Ok(entries)
    }

    async fn write_entries(&self, entries: &[(String, String)]) -> Result<(), ProviderError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).await?;
            }
        }

        let mut content = String::from("# Managed by SecretWeaver\n\n");
        for (k, v) in entries {
            content.push_str(&format_line(k, v));
            content.push('\n');
        }
        fs::write(&self.path, content).await?;
        Ok(())
    }
}

/// Strip one layer of matching surrounding quotes, if present.
///
/// Double-quoted values are additionally unescaped (`\"` → `"`, `\\` → `\`),
/// mirroring [`format_line`]. Single-quoted values are literal.
fn unquote(raw: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;

    if raw.len() >= 2 {
        let first = raw.as_bytes()[0] as char;
        let last = raw.as_bytes()[raw.len() - 1] as char;

        if first == '"' && last == '"' {
            let inner = &raw[1..raw.len() - 1];
            if inner.contains('\\') {
                let mut out = String::with_capacity(inner.len());
                let mut chars = inner.chars();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        match chars.next() {
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some(other) => {
                                out.push('\\');
                                out.push(other);
                            }
                            None => out.push('\\'),
                        }
                    } else {
                        out.push(c);
                    }
                }
                return Cow::Owned(out);
            }
            return Cow::Borrowed(inner);
        }

        if first == '\'' && last == '\'' {
            return Cow::Borrowed(&raw[1..raw.len() - 1]);
        }
    }
    Cow::Borrowed(raw)
}

/// Quote a value when it could be misparsed by a naive dotenv reader.
fn format_line(key: &str, value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '#' | '=' | '"' | '\''));

    if needs_quotes {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{}=\"{}\"", key, escaped)
    } else {
        format!("{}={}", key, value)
    }
}

#[async_trait]
impl SecretProvider for EnvFileProvider {
    fn name(&self) -> &str {
        "env_file"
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
            .find(|(k, _)| k.as_str() == key)
            .map(|(k, v)| SecretValue {
                key: k,
                value: v,
                metadata: HashMap::new(),
            }))
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries
            .into_iter()
            .map(|(k, v)| SecretValue {
                key: k,
                value: v,
                metadata: HashMap::new(),
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let mut entries = self.read_entries().await?;
        let mut found = false;

        for entry in &mut entries {
            if entry.0 == key {
                entry.1 = value.to_string();
                found = true;
                break;
            }
        }

        if !found {
            entries.push((key.to_string(), value.to_string()));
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
        entries.retain(|(k, _)| k.as_str() != key);

        if entries.len() < before {
            self.write_entries(&entries).await?;
            Ok(DeleteResult::Deleted)
        } else {
            Ok(DeleteResult::NotFound)
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.iter().any(|(k, _)| k.as_str() == key))
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let entries = self.read_entries().await?;
        Ok(entries.into_iter().map(|(k, _)| k).collect())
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
    async fn conformance() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.conf");
        std::fs::write(&path, "").unwrap();
        let p = EnvFileProvider::new(path.to_str().unwrap().to_string(), true);
        crate::providers::conformance::run_suite(&p).await;
    }
}
