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
        parse_entries(&content, &self.path)
    }

    async fn write_entries(&self, entries: &[Entry]) -> Result<(), ProviderError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).await?;
            }
        }

        if self.path.exists() {
            let existing = fs::read_to_string(&self.path).await?;
            let content = merge_rewrite(&existing, entries)?;
            // A rewrite that changes nothing must not touch the file: mtime
            // churn on every `pull` makes build tools and watchers rebuild.
            if content == existing {
                return Ok(());
            }
            write_atomic(&self.path, content.as_bytes())?;
            return Ok(());
        }
        let mut content = String::from("# Managed by SecretWeaver\n\n");
        for entry in entries {
            content.push_str(&format_line(&entry.key, &entry.value, entry.exported));
            content.push('\n');
        }
        write_atomic(&self.path, content.as_bytes())?;
        Ok(())
    }
}

#[derive(Debug)]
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

/// The user's trailing ` # comment` on a single-line entry, as written
/// (leading `#` included, trailing whitespace trimmed). `None` when the line
/// has none or the value is quoted (a quoted value's tail comment is handled
/// separately and is not safe to reattach blindly).
fn trailing_comment(raw_line: &str) -> Option<&str> {
    let bytes = raw_line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' && i > 0 && bytes[i - 1].is_ascii_whitespace() {
            // Only for entries whose value is not opened by a quote.
            let line = raw_line.trim_start();
            let body = match strip_export_prefix(line) {
                Some(rest) => rest,
                None => line,
            };
            let eq = body.find('=')?;
            if opening_quote_of(body[eq + 1..].trim()).is_some() {
                return None;
            }
            return Some(raw_line[i..].trim_end());
        }
        i += 1;
    }
    None
}

/// In-place merge (SW-07): rewrite an existing file so that user comments,
/// blank lines and any unrecognized lines keep their order; an existing
/// key's own line is rewritten via `format_line` (preserving `export`);
/// lines of deleted keys are removed; new keys are appended at the end;
/// `# Managed by SecretWeaver` is first, exactly once (inserted if absent).
fn merge_rewrite(existing: &str, entries: &[Entry]) -> Result<String, ProviderError> {
    // A duplicate key inside `entries` cannot be written faithfully: the
    // first occurrence would win and the rest would vanish silently.
    let mut keys = std::collections::HashSet::new();
    for e in entries {
        if !keys.insert(e.key.as_str()) {
            return Err(ProviderError::Validation(format!(
                "duplicate key '{}' in the entries to write; refusing to write a partial state",
                e.key
            )));
        }
    }
    let spans = parse_spans(existing);
    reject_duplicates(&spans, std::path::Path::new("<rewrite>"))?;
    // Preserve line endings: a CRLF file must not silently become LF on a
    // no-op rewrite (`git diff` noise on Windows checkouts).
    let eol = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let raw: Vec<&str> = existing.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut written: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut cursor = 0usize;
    let mut si = 0usize;
    while cursor < raw.len() {
        if si < spans.len() && spans[si].0 == cursor {
            let (start, end, e) = &spans[si];
            if let Some(new_e) = entries.iter().find(|n| n.key == e.key) {
                if written.insert(e.key.clone()) {
                    // Preserve the user's own inline ` # comment` on a
                    // single-line unquoted entry: it is a comment, not a
                    // value, so rewriting the value must not delete it.
                    let trailing = if start == end {
                        trailing_comment(raw[*start])
                    } else {
                        None
                    };
                    let line = format_line(&e.key, &new_e.value, e.exported);
                    out.push(match trailing {
                        Some(c) => format!("{line} {c}"),
                        None => line,
                    });
                }
            }
            cursor = end + 1;
            si += 1;
            continue;
        }
        let line = raw[cursor];
        if line.trim() == "# Managed by SecretWeaver" {
            cursor += 1;
            continue;
        }
        out.push(line.to_string());
        cursor += 1;
    }
    for e in entries {
        if written.insert(e.key.clone()) {
            out.push(format_line(&e.key, &e.value, e.exported));
        }
    }
    let mut all = Vec::with_capacity(out.len() + 1);
    all.push(String::from("# Managed by SecretWeaver"));
    all.extend(out);
    Ok(all.join(eol) + eol)
}

/// Parse dotenv content into ordered (start, end, entry) spans, where the
/// line indices are 0-based into `content.lines()` and `end` is inclusive
/// (multi-line quoted values span several lines).
///
/// Recognized constructs: `KEY=value`, `export KEY=value`, `# comments`,
/// single/double-quoted values (spanning multiple lines, raw), inline
/// ` # comment` after unquoted values, and `\n`-escapes inside double
/// quotes. An unterminated quote consumes the rest of the input as the
/// value (best effort).
fn parse_spans(content: &str) -> Vec<(usize, usize, Entry)> {
    let raw: Vec<&str> = content.lines().collect();
    let mut entries: Vec<(usize, usize, Entry)> = Vec::new();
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
            entries.push((
                i,
                j,
                Entry {
                    key: key.to_string(),
                    value,
                    exported,
                },
            ));
            i = j + 1;
        } else {
            // Unquoted value: a `#` preceded by whitespace starts an inline
            // comment (empty values included: `KEY= # note` → value "").
            let rhs = &body[eq + 1..];
            let value = split_inline_comment(rhs).trim().to_string();
            entries.push((
                i,
                i,
                Entry {
                    key: key.to_string(),
                    value,
                    exported,
                },
            ));
            i += 1;
        }
    }

    entries
}

/// Reject duplicate keys with the frozen SW-07 error (1-based lines).
/// Shared by the reader and the rewriter: `parse_entries` guards every read,
/// and `merge_rewrite` re-checks because `write_entries` can be handed
/// entries that did not come from this provider's reader.
fn reject_duplicates(
    spans: &[(usize, usize, Entry)],
    path: &std::path::Path,
) -> Result<(), ProviderError> {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (start, _end, e) in spans {
        if let Some(first) = seen.get(e.key.as_str()) {
            return Err(ProviderError::Validation(format!(
                "duplicate key '{}' in {} (lines {} and {}); remove the stale line",
                e.key,
                path.display(),
                first + 1,
                start + 1
            )));
        }
        seen.insert(e.key.as_str(), *start);
    }
    Ok(())
}

/// Parse dotenv content into ordered entries, rejecting duplicate keys
/// with the frozen SW-07 error (1-based line numbers).
fn parse_entries(content: &str, path: &std::path::Path) -> Result<Vec<Entry>, ProviderError> {
    let spans = parse_spans(content);
    reject_duplicates(&spans, path)?;
    Ok(spans.into_iter().map(|(_, _, e)| e).collect())
}

/// Parse a bounded, strictly validated snapshot for internal routed planning.
/// The returned strings contain secrets and must not be logged or serialized.
pub(crate) fn parse_routed_source(content: &str) -> Result<Vec<(String, String)>, ProviderError> {
    const MAX_BYTES: usize = 1_048_576;
    const MAX_KEYS: usize = 4_096;
    if content.len() > MAX_BYTES {
        return Err(ProviderError::Validation(
            "Source exceeds planning limits".into(),
        ));
    }
    let names = inspect_dotenv_names(content)?;
    if names.len() > MAX_KEYS {
        return Err(ProviderError::Validation(
            "Source exceeds planning limits".into(),
        ));
    }
    let entries = parse_entries(content, std::path::Path::new("<source>"))?;
    Ok(entries
        .into_iter()
        .map(|entry| (entry.key, entry.value))
        .collect())
}

/// Extract names for an onboarding preview, rejecting malformed or ambiguous
/// input rather than silently ignoring CLI progress output or broken quotes.
/// Values are parsed only to recognize multiline spans and are never returned.
pub fn inspect_dotenv_names(content: &str) -> Result<Vec<String>, ProviderError> {
    if content.contains('\0') {
        return Err(ProviderError::Validation(
            "dotenv input contains a NUL byte".into(),
        ));
    }
    let spans = parse_spans(content);
    let raw: Vec<&str> = content.lines().collect();
    reject_duplicates(&spans, std::path::Path::new("<selected dotenv>"))?;
    let mut covered = vec![false; raw.len()];
    let mut names = Vec::new();
    for (start, end, entry) in &spans {
        if *end >= raw.len() {
            return Err(ProviderError::Validation(
                "unterminated quoted value".into(),
            ));
        }
        let mut chars = entry.key.chars();
        if !matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(ProviderError::Validation(
                "invalid dotenv identifier".into(),
            ));
        }
        for line in &mut covered[*start..=*end] {
            *line = true;
        }
        let mut body = raw[*start].trim();
        if let Some(rest) = strip_export_prefix(body) {
            body = rest;
        }
        let rhs = body
            .split_once('=')
            .expect("span has equals")
            .1
            .trim_start();
        if let Some(quote) = opening_quote_of(rhs) {
            let last = if start == end { &rhs[1..] } else { raw[*end] };
            let pos = find_closing_quote(last, quote, quote == '"')
                .ok_or_else(|| ProviderError::Validation("unterminated quoted value".into()))?;
            let tail = last[pos + 1..].trim();
            if !tail.is_empty() && !tail.starts_with('#') {
                return Err(ProviderError::Validation(
                    "unexpected text after quoted value".into(),
                ));
            }
        }
        names.push(entry.key.clone());
    }
    for (line, covered) in raw.iter().zip(covered) {
        let text = line.trim();
        if !covered && !text.is_empty() && !text.starts_with('#') {
            return Err(ProviderError::Validation(
                "unexpected non-dotenv input".into(),
            ));
        }
    }
    Ok(names)
}

/// Inspect an existing example without returning its values. Only entirely
/// empty assignments are safe for automated merge/replacement; even whitespace
/// or masked placeholders might be user data, so refuse them without echoing.
pub fn inspect_empty_example(content: &str) -> Result<Vec<String>, ProviderError> {
    let names = inspect_dotenv_names(content)?;
    let entries = parse_entries(content, std::path::Path::new("<example>"))?;
    if entries.iter().any(|entry| !entry.value.is_empty()) {
        return Err(ProviderError::Validation(
            "The existing example contains a non-empty value".into(),
        ));
    }
    Ok(names)
}

/// Names-only comparison of a selected source against one local destination.
/// Values are never returned, formatted, fingerprinted, or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalComparison {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub unchanged: Vec<String>,
    pub unknown: Vec<String>,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    pub missing_from_source: Vec<String>,
}

/// Compare already-read dotenv snapshots. `relevant` includes unconditional and
/// conditional stage names, but conditions are not evaluated here. Every source
/// name must be declared; malformed or duplicate input fails as a whole.
/// Empty and masked values are unknown, never equal or proposed for creation.
pub fn compare_local_dotenv(
    source: &str,
    destination: &str,
    declared: &[String],
    relevant: &[String],
) -> Result<LocalComparison, ProviderError> {
    use std::collections::{HashMap, HashSet};
    inspect_dotenv_names(source)?;
    inspect_dotenv_names(destination)?;
    let source = parse_entries(source, std::path::Path::new("<source>"))?;
    let destination = parse_entries(destination, std::path::Path::new("<destination>"))?;
    let declared: HashSet<_> = declared.iter().map(String::as_str).collect();
    if source
        .iter()
        .any(|entry| !declared.contains(entry.key.as_str()))
    {
        return Err(ProviderError::Validation(
            "Source contains an undeclared key".into(),
        ));
    }
    if relevant
        .iter()
        .any(|name| !declared.contains(name.as_str()))
    {
        return Err(ProviderError::Validation(
            "Invalid comparison requirements".into(),
        ));
    }
    let source_by_name: HashMap<_, _> = source
        .iter()
        .map(|entry| (entry.key.as_str(), entry))
        .collect();
    let dest_by_name: HashMap<_, _> = destination
        .iter()
        .map(|entry| (entry.key.as_str(), entry))
        .collect();
    let mut report = LocalComparison {
        created: Vec::new(),
        updated: Vec::new(),
        unchanged: Vec::new(),
        unknown: Vec::new(),
        missing: Vec::new(),
        extra: Vec::new(),
        missing_from_source: Vec::new(),
    };
    for entry in &source {
        let key = entry.key.clone();
        if super::unwritable_value_reason(&entry.value).is_some() {
            report.unknown.push(key);
        } else if let Some(other) = dest_by_name.get(entry.key.as_str()) {
            if super::unwritable_value_reason(&other.value).is_some() {
                report.unknown.push(key);
            } else if entry.value == other.value {
                report.unchanged.push(key);
            } else {
                report.updated.push(key);
            }
        } else {
            report.created.push(key);
        }
    }
    for name in relevant {
        if !dest_by_name.contains_key(name.as_str()) {
            report.missing.push(name.clone());
        }
        if !source_by_name.contains_key(name.as_str()) {
            report.missing_from_source.push(name.clone());
        }
    }
    for entry in &destination {
        if !declared.contains(entry.key.as_str()) {
            report.extra.push(entry.key.clone());
        }
    }
    Ok(report)
}

/// The names-only action for one entry in a prepared dotenv import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportAction {
    pub name: String,
    pub action: &'static str,
}

/// A prepared merge. `content` can contain secrets; callers must never log it.
pub struct DotenvImportPlan {
    pub actions: Vec<ImportAction>,
    pub content: String,
    pub changed: bool,
}

/// Prepare a strict dotenv merge in memory. Unrecognized input, duplicate
/// names and incomplete quoted values fail before any writes. Empty and mask
/// placeholders are always skipped rather than replacing a real value.
pub fn plan_dotenv_import(
    source: &str,
    destination: &str,
    overwrite: bool,
    overwrite_keys: &[String],
) -> Result<DotenvImportPlan, ProviderError> {
    inspect_dotenv_names(source)?;
    inspect_dotenv_names(destination)?;
    let incoming = parse_entries(source, std::path::Path::new("<source>"))?;
    if overwrite_keys
        .iter()
        .any(|key| !incoming.iter().any(|entry| &entry.key == key))
    {
        return Err(ProviderError::Validation(
            "selected overwrite key is absent from the source".into(),
        ));
    }
    let existing = parse_spans(destination);
    let lookup: HashMap<&str, &Entry> = existing
        .iter()
        .map(|(_, _, e)| (e.key.as_str(), e))
        .collect();
    let mut changes = HashMap::new();
    let mut additions = Vec::new();
    let mut actions = Vec::new();
    for entry in &incoming {
        let action = if super::is_unwritable_value(&entry.value) {
            "skipped empty or masked"
        } else if let Some(old) = lookup.get(entry.key.as_str()) {
            if old.value == entry.value {
                "unchanged"
            } else if overwrite || overwrite_keys.contains(&entry.key) {
                changes.insert(entry.key.as_str(), entry.value.as_str());
                "update"
            } else {
                "keep existing"
            }
        } else {
            additions.push(entry);
            "add"
        };
        actions.push(ImportAction {
            name: entry.key.clone(),
            action,
        });
    }
    let changed = !changes.is_empty() || !additions.is_empty();
    if !changed {
        return Ok(DotenvImportPlan {
            actions,
            content: destination.to_string(),
            changed,
        });
    }

    let raw: Vec<&str> = destination.split_inclusive('\n').collect();
    let lines: Vec<&str> = destination.lines().collect();
    let eol = if destination.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut content = String::new();
    let mut cursor = 0;
    for (start, end, entry) in &existing {
        if let Some(value) = changes.get(entry.key.as_str()) {
            for line in &raw[cursor..*start] {
                content.push_str(line);
            }
            content.push_str(&format_line(&entry.key, value, entry.exported));
            // Retain a trailing comment even after a multiline quoted value.
            let start_line = lines[*start].trim_start();
            let body = strip_export_prefix(start_line).unwrap_or(start_line);
            let rhs = body
                .split_once('=')
                .expect("span has equals")
                .1
                .trim_start();
            if let Some(quote) = opening_quote_of(rhs) {
                let last = if start == end { &rhs[1..] } else { lines[*end] };
                if let Some(pos) = find_closing_quote(last, quote, quote == '"') {
                    let tail = &last[pos + 1..];
                    if tail.trim_start().starts_with('#') {
                        // Without a separator, an unquoted replacement would
                        // absorb the comment into the new value.
                        if !tail.starts_with(char::is_whitespace) {
                            content.push(' ');
                        }
                        content.push_str(tail);
                    }
                }
            } else if let Some(comment) = trailing_comment(lines[*start]) {
                content.push(' ');
                content.push_str(comment);
            }
            if raw[*end].ends_with('\n') {
                content.push_str(if raw[*end].ends_with("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                });
            }
            cursor = end + 1;
        }
    }
    for line in &raw[cursor..] {
        content.push_str(line);
    }
    for entry in additions {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push_str(eol);
        }
        content.push_str(&format_line(&entry.key, &entry.value, entry.exported));
        content.push_str(eol);
    }
    Ok(DotenvImportPlan {
        actions,
        content,
        changed,
    })
}

/// Replace an existing dotenv file using the env-file provider's protected
/// write path. The caller must coordinate concurrent writers and verify the
/// intended target before calling; this is not an atomic compare-and-swap.
pub fn replace_existing_dotenv(path: &std::path::Path, content: &str) -> Result<(), ProviderError> {
    write_atomic(path, content.as_bytes())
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

    async fn inspect_presence(&self, key: &str) -> Result<Vec<ScopedPresence>, ProviderError> {
        match std::fs::symlink_metadata(&self.path) {
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err(ProviderError::Validation(
                    "dotenv path is not a regular file".into(),
                ))
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && self.create_if_missing => {}
            Err(err) => return Err(err.into()),
        }
        let entries = self.read_entries().await?;
        Ok(vec![ScopedPresence {
            scope: "local file".into(),
            presence: if entries.iter().any(|entry| entry.key == key) {
                Presence::Present
            } else {
                Presence::Missing
            },
            value_status: "not compared",
        }])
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

// Test-only fault hook: when armed, the parent-directory fsync step fails
// with a simulated error. Thread-local (PR #114 review F2): parallel tests
// cannot observe each other's arming, so no test can spuriously fail.
// (Ordinary comments: rustdoc ignores macro invocations.)
#[cfg(test)]
thread_local! {
    static FORCE_PARENT_FSYNC_FAILURE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn force_parent_fsync_failure_for_tests(armed: bool) {
    FORCE_PARENT_FSYNC_FAILURE.with(|f| f.set(armed));
}

/// Atomically replace `path` with `content` (SW-06, #107).
///
/// On Unix this is a **directory-fd walk from a trusted root**: every path
/// component is opened with `O_NOFOLLOW` relative to the previous fd (so a
/// symlink planted anywhere — before or during the write — cannot redirect
/// the write outside the pinned directories), and the leaf operations run
/// relative to the verified parent fd. The successful `renameat` is the
/// commit point: failures before it leave the target untouched; a failure
/// after it (the parent `fsync`) reports a durability error and never
/// claims the file was unchanged.
#[cfg(unix)]
pub(crate) fn write_atomic(path: &std::path::Path, content: &[u8]) -> Result<(), ProviderError> {
    use std::os::unix::ffi::OsStrExt;

    let path_display = path.display().to_string();
    let symlink_refusal = |component: &str, target: &std::path::Path| -> ProviderError {
        let target_display = std::fs::read_link(target)
            .map(|t| t.display().to_string())
            .unwrap_or_else(|_| "?".to_string());
        ProviderError::Validation(format!(
            "refusing to write {path_display}: path component {component} is a symbolic link -> {target_display}; pass the real path"
        ))
    };

    // The final `Normal` component is the leaf; anything else (root,
    // trailing `..`, trailing `.`) is refused.
    let mut components: Vec<std::path::Component> = path.components().collect();
    let leaf = match components.pop() {
        Some(std::path::Component::Normal(name)) => name.to_owned(),
        _ => {
            return Err(ProviderError::Validation(format!(
                "refusing to write {path_display}: no file name"
            )))
        }
    };

    // Trusted root: a fd on `/` for absolute paths, on `.` for relative
    // paths (pinning the cwd).
    let mut dir_fd = unsafe {
        let root = if path.is_absolute() { c"/" } else { c"." };
        libc::open(root.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY)
    };
    if dir_fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    // Walk: each component opened relative to the pinned parent fd.
    let mut partial: std::path::PathBuf = if path.is_absolute() {
        std::path::PathBuf::from("/")
    } else {
        std::path::PathBuf::from("")
    };
    for comp in &components {
        let (name_os, name_c): (&std::ffi::OsStr, std::ffi::CString) = match comp {
            std::path::Component::CurDir => continue,
            std::path::Component::RootDir => continue,
            std::path::Component::Prefix(_) => continue,
            std::path::Component::ParentDir => (
                std::ffi::OsStr::new(".."),
                std::ffi::CString::new("..").unwrap(),
            ),
            std::path::Component::Normal(n) => {
                let c = match std::ffi::CString::new(n.as_bytes()) {
                    Ok(c) => c,
                    Err(_) => {
                        unsafe { libc::close(dir_fd) };
                        return Err(ProviderError::Validation(format!(
                            "refusing to write {path_display}: path component contains a NUL byte"
                        )));
                    }
                };
                (n, c)
            }
        };
        partial.push(name_os);
        let next = unsafe {
            libc::openat(
                dir_fd,
                name_c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            )
        };
        if next < 0 {
            let err = std::io::Error::last_os_error();
            // A failing component may be a symlink (O_NOFOLLOW reports
            // ELOOP on some kernels, O_DIRECTORY turns it into ENOTDIR on
            // others) — ask fstatat rather than trusting the errno.
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            let is_symlink = unsafe {
                libc::fstatat(dir_fd, name_c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW)
            } == 0
                && (st.st_mode & libc::S_IFMT) == libc::S_IFLNK;
            if is_symlink {
                unsafe { libc::close(dir_fd) };
                let name = name_os.to_string_lossy().into_owned();
                return Err(symlink_refusal(&name, &partial));
            }
            match err.raw_os_error() {
                Some(libc::ENOENT) => {
                    // Create missing components fd-relatively (0755): a
                    // symlink further up already failed the walk, so this
                    // cannot be redirected into a victim tree.
                    if unsafe { libc::mkdirat(dir_fd, name_c.as_ptr(), 0o755) } < 0 {
                        let e = std::io::Error::last_os_error();
                        unsafe { libc::close(dir_fd) };
                        return Err(e.into());
                    }
                    let retry = unsafe {
                        libc::openat(
                            dir_fd,
                            name_c.as_ptr(),
                            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
                        )
                    };
                    if retry < 0 {
                        let e = std::io::Error::last_os_error();
                        unsafe { libc::close(dir_fd) };
                        return Err(e.into());
                    }
                    unsafe { libc::close(dir_fd) };
                    dir_fd = retry;
                }
                _ => {
                    unsafe { libc::close(dir_fd) };
                    return Err(err.into());
                }
            }
        } else {
            unsafe { libc::close(dir_fd) };
            dir_fd = next;
        }
    }

    let leaf_c = match std::ffi::CString::new(leaf.as_bytes()) {
        Ok(c) => c,
        Err(_) => {
            unsafe { libc::close(dir_fd) };
            return Err(ProviderError::Validation(format!(
                "refusing to write {path_display}: file name contains a NUL byte"
            )));
        }
    };

    // Leaf inspection via the pinned parent fd (never follows a symlink).
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    let have_target = unsafe {
        libc::fstatat(
            dir_fd,
            leaf_c.as_ptr(),
            &mut stat,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } == 0;
    if have_target && (stat.st_mode & libc::S_IFMT) == libc::S_IFLNK {
        unsafe { libc::close(dir_fd) };
        let name = leaf.to_string_lossy().into_owned();
        return Err(symlink_refusal(&name, path));
    }

    // Temp file in the pinned directory: .swtmp-{pid}-{nonce}. The name
    // is SHORT and independent of the destination basename so a valid
    // destination near NAME_MAX still fits (review finding 2).
    let nonce = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed)
            ^ (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0))
    };
    let temp_name = format!(".swtmp-{}-{}", std::process::id(), nonce);
    let temp_c = std::ffi::CString::new(temp_name.as_bytes()).unwrap();
    let tfd = unsafe {
        libc::openat(
            dir_fd,
            temp_c.as_ptr(),
            libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_WRONLY,
            0o600,
        )
    };
    if tfd < 0 {
        let e = std::io::Error::last_os_error();
        unsafe { libc::close(dir_fd) };
        return Err(e.into());
    }

    // Any failure before renameat removes the temp and leaves the target
    // untouched.
    let fail_before_commit =
        |tfd: i32, dir_fd: i32, temp_c: &std::ffi::CString, e: std::io::Error| -> ProviderError {
            unsafe {
                libc::close(tfd);
                libc::unlinkat(dir_fd, temp_c.as_ptr(), 0);
                libc::close(dir_fd);
            }
            e.into()
        };

    // Write, fsync the temp, restore the replaced target's mode.
    let mut written = 0usize;
    while written < content.len() {
        let n = unsafe {
            libc::write(
                tfd,
                content[written..].as_ptr() as *const libc::c_void,
                content.len() - written,
            )
        };
        if n <= 0 {
            let e = std::io::Error::last_os_error();
            return Err(fail_before_commit(tfd, dir_fd, &temp_c, e));
        }
        written += n as usize;
    }
    if unsafe { libc::fsync(tfd) } < 0 {
        let e = std::io::Error::last_os_error();
        return Err(fail_before_commit(tfd, dir_fd, &temp_c, e));
    }
    if have_target && unsafe { libc::fchmod(tfd, stat.st_mode & 0o777) } < 0 {
        let e = std::io::Error::last_os_error();
        return Err(fail_before_commit(tfd, dir_fd, &temp_c, e));
    }
    unsafe { libc::close(tfd) };

    // COMMIT POINT: rename replaces a swapped-in symlink rather than
    // following it. A failure here is pre-commit: temp removed, target
    // untouched.
    if unsafe { libc::renameat(dir_fd, temp_c.as_ptr(), dir_fd, leaf_c.as_ptr()) } < 0 {
        let e = std::io::Error::last_os_error();
        unsafe {
            libc::unlinkat(dir_fd, temp_c.as_ptr(), 0);
            libc::close(dir_fd);
        }
        return Err(e.into());
    }

    // Post-commit: fsync the parent directory. A failure here is a
    // durability error — the write IS committed and we never claim
    // 'unchanged'.
    #[cfg(test)]
    if FORCE_PARENT_FSYNC_FAILURE.with(|f| f.get()) {
        unsafe { libc::close(dir_fd) };
        let e = std::io::Error::other("simulated fault");
        return Err(ProviderError::Validation(format!(
            "write of {path_display} committed but durability is unconfirmed (fsync failed: {e})"
        )));
    }
    if unsafe { libc::fsync(dir_fd) } < 0 {
        let e = std::io::Error::last_os_error();
        unsafe { libc::close(dir_fd) };
        return Err(ProviderError::Validation(format!(
            "write of {path_display} committed but durability is unconfirmed (fsync failed: {e})"
        )));
    }
    unsafe { libc::close(dir_fd) };
    Ok(())
}

/// Non-Unix fallback (SW-06): check-then-write with a documented TOCTOU
/// residual. The component-swap guarantee is narrowed here (see the
/// provider reference).
#[cfg(not(unix))]
pub(crate) fn write_atomic(path: &std::path::Path, content: &[u8]) -> Result<(), ProviderError> {
    let path_display = path.display().to_string();
    let mut components: Vec<std::path::Component> = path.components().collect();
    let _leaf = match components.pop() {
        Some(std::path::Component::Normal(name)) => name.to_owned(),
        _ => {
            return Err(ProviderError::Validation(format!(
                "refusing to write {path_display}: no file name"
            )))
        }
    };
    // Check every prefix we can see for symlinks.
    let mut probe = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(n) => probe.push(n),
            std::path::Component::RootDir => probe.push("/"),
            _ => {}
        }
        if probe.as_os_str().is_empty() {
            continue;
        }
        if let Ok(md) = std::fs::symlink_metadata(&probe) {
            if md.file_type().is_symlink() {
                let target = std::fs::read_link(&probe)
                    .map(|t| t.display().to_string())
                    .unwrap_or_else(|_| "?".to_string());
                return Err(ProviderError::Validation(format!(
                    "refusing to write {path_display}: path component {} is a symbolic link -> {target}; pass the real path",
                    n_display(comp)
                )));
            }
        }
    }
    std::fs::write(path, content)?;
    Ok(())
}

#[cfg(not(unix))]
fn n_display(comp: std::path::Component) -> String {
    match comp {
        std::path::Component::Normal(n) => n.to_string_lossy().into_owned(),
        other => other.as_os_str().to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
mod sw06_tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::Path;

    fn dir_entries(p: &Path) -> Vec<OsString> {
        let mut v: Vec<OsString> = std::fs::read_dir(p)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        v.sort();
        v
    }

    fn assert_no_temps(p: &Path) {
        for name in dir_entries(p) {
            assert!(
                !name.to_string_lossy().contains(".swtmp"),
                "temp file left behind: {name:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn new_env_files_are_0600() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::TempDir::new().unwrap();
        let p = d.path().join("new.env");
        write_atomic(&p, b"# Managed by SecretWeaver\n\n").unwrap();
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "new env files must be 0600");
    }

    #[cfg(unix)]
    #[test]
    fn overwrite_preserves_the_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::TempDir::new().unwrap();
        let p = d.path().join("f.env");
        std::fs::write(&p, "OLD\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&p, b"NEW\n").unwrap();
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640, "overwrite must preserve the existing mode");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "NEW\n");
    }

    #[cfg(unix)]
    #[test]
    fn pull_refuses_a_symlink_output_and_the_target_is_unchanged() {
        let d = tempfile::TempDir::new().unwrap();
        let target = d.path().join("real.env");
        std::fs::write(&target, "OLD\n").unwrap();
        let link = d.path().join("link.env");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let err = write_atomic(&link, b"NEW\n").unwrap_err().to_string();
        assert!(err.contains("is a symbolic link"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "OLD\n",
            "the symlink target must be unchanged"
        );
        assert_no_temps(d.path());
    }

    #[cfg(unix)]
    #[test]
    fn pull_refuses_a_symlinked_parent_directory() {
        let d = tempfile::TempDir::new().unwrap();
        let victim = d.path().join("victim");
        std::fs::create_dir(&victim).unwrap();
        std::fs::write(victim.join("keep.txt"), "untouched").unwrap();
        let attack = d.path().join("attack");
        std::fs::create_dir(&attack).unwrap();
        std::os::unix::fs::symlink(&victim, attack.join("link")).unwrap();
        let path = attack.join("link").join("out.env");
        let err = write_atomic(&path, b"NEW\n").unwrap_err().to_string();
        assert!(err.contains("is a symbolic link"), "{err}");
        assert_eq!(
            dir_entries(&victim),
            vec![OsString::from("keep.txt")],
            "victim must be unchanged (and no temp created inside it)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_is_component_swap_resistant() {
        let d = tempfile::TempDir::new().unwrap();
        let base = d.path().to_path_buf();
        let swap = base.join("swap");
        std::fs::create_dir(&swap).unwrap();
        let victim = base.join("victim");
        std::fs::create_dir(&victim).unwrap();
        let target = swap.join("out.env");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (swap_c, victim_c, base_c) = (swap.clone(), victim.clone(), base.clone());
        let stop_c = stop.clone();
        let swapper = std::thread::spawn(move || {
            let backup = base_c.join("swap-backup");
            while !stop_c.load(std::sync::atomic::Ordering::Relaxed) {
                // Swap the mid-path directory for a symlink to the victim,
                // then put the real directory back — repeatedly.
                let _ = std::fs::rename(&swap_c, &backup);
                let _ = std::os::unix::fs::symlink(&victim_c, &swap_c);
                let _ = std::fs::remove_dir(&swap_c);
                let _ = std::fs::rename(&backup, &swap_c);
            }
        });
        let mut ok = 0usize;
        let mut refused = 0usize;
        for i in 0..200 {
            match write_atomic(&target, format!("v{i}\n").as_bytes()) {
                Ok(()) => ok += 1,
                Err(_) => refused += 1,
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        swapper.join().unwrap();
        assert!(ok + refused == 200, "every attempt must be accounted for");
        assert!(
            ok > 0,
            "no write ever succeeded — the race test would be vacuous"
        );
        assert!(
            dir_entries(&victim).is_empty(),
            "the victim directory received content or temp files"
        );
        assert!(
            dir_entries(&swap).is_empty() || dir_entries(&swap) == vec![OsString::from("out.env")],
            "writes must land only in the pinned tree: {:?}",
            dir_entries(&swap)
        );
    }

    #[cfg(unix)]
    #[test]
    fn failure_before_rename_leaves_the_previous_file_intact() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::TempDir::new().unwrap();
        let dir = d.path().join("ro");
        std::fs::create_dir(&dir).unwrap();
        let p = dir.join("f.env");
        std::fs::write(&p, "OLD\n").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let res = write_atomic(&p, b"NEW\n");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(res.is_err(), "write must fail in a read-only directory");
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "OLD\n",
            "a pre-commit failure must leave the previous file intact"
        );
        assert_no_temps(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn post_rename_fsync_failure_reports_durability_uncertain() {
        let d = tempfile::TempDir::new().unwrap();
        let p = d.path().join("f.env");
        std::fs::write(&p, "OLD\n").unwrap();
        force_parent_fsync_failure_for_tests(true);
        let err = write_atomic(&p, b"NEW\n").unwrap_err().to_string();
        force_parent_fsync_failure_for_tests(false);
        let want = format!(
            "write of {} committed but durability is unconfirmed (fsync failed: simulated fault)",
            p.display()
        );
        assert!(
            err.contains(&want),
            "the frozen durability message must appear verbatim: {err:?}"
        );
        assert!(!err.contains("unchanged"), "must never claim 'unchanged'");
        // The rename committed — the new content is in place.
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "NEW\n");
    }

    #[cfg(unix)]
    /// A destination basename near NAME_MAX must still be writable: the
    /// temporary entry's name must be independent of the destination name
    /// (PR #114 review finding 2, P2).
    #[test]
    fn write_atomic_accepts_a_destination_basename_near_the_name_limit() {
        let dir = tempfile::TempDir::new().unwrap();
        let name = "n".repeat(250);
        let p = dir.path().join(&name);
        write_atomic(&p, b"content").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"content");
    }

    #[test]
    fn no_temp_files_are_left_behind() {
        let d = tempfile::TempDir::new().unwrap();
        let p = d.path().join("f.env");
        write_atomic(&p, b"ONE\n").unwrap();
        write_atomic(&p, b"TWO\n").unwrap();
        assert_no_temps(d.path());
    }
}

// ─── SW-07: comments, order, duplicates (#108) ─────────────────────────
#[cfg(test)]
mod sw07_tests {
    use super::*;
    use tempfile::TempDir;

    fn sw07_setup(content: &str) -> (TempDir, EnvFileProvider) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.test");
        std::fs::write(&path, content).unwrap();
        (
            dir,
            EnvFileProvider::new(path.to_str().unwrap().to_string(), false),
        )
    }

    fn read(d: &TempDir) -> String {
        std::fs::read_to_string(d.path().join(".env.test")).unwrap()
    }

    /// Golden round-trip: a hand-maintained file with comments, blank
    /// lines, export markers and quoting must survive parse + rewrite
    /// byte-for-byte.
    #[tokio::test]
    async fn env_file_round_trip_preserves_comments_blanks_and_order() {
        let original = "# Managed by SecretWeaver\n\n# first comment\nA=1\n\n# second comment\nexport B=2\nC=\"has space\"\nD=plain\n";
        let (d, p) = sw07_setup(original);
        let entries = p.read_entries().await.unwrap();
        p.write_entries(&entries).await.unwrap();
        assert_eq!(read(&d), original, "round trip changed the file");
    }

    /// Golden rewrite: an existing key is rewritten in place (its position
    /// kept), a new key is appended at the end, and every comment and blank
    /// line survives. The managed header is inserted when absent.
    #[tokio::test]
    async fn env_file_rewrite_updates_keys_in_place_and_appends_new_ones() {
        let original = "# keep me\nFIRST=one\nSECOND=two\n";
        let (d, p) = sw07_setup(original);
        p.set("SECOND", "TWO").await.unwrap();
        p.set("THIRD", "three").await.unwrap();
        assert_eq!(
            read(&d),
            "# Managed by SecretWeaver\n# keep me\nFIRST=one\nSECOND=TWO\nTHIRD=three\n"
        );
    }

    /// Duplicate keys are rejected at parse time with the frozen error,
    /// naming the key, the path and both 1-based line numbers.
    #[tokio::test]
    async fn env_file_duplicate_keys_are_rejected_naming_both_lines() {
        let (_d, p) = sw07_setup("# comment\nA=1\nB=2\nA=3\n");
        let err = p.read_entries().await.unwrap_err().to_string();
        let want = format!(
            "duplicate key 'A' in {} (lines 2 and 4); remove the stale line",
            p.path().display()
        );
        assert!(err.contains(&want), "frozen error text missing: {err}");
    }

    /// A user's inline ` # comment` on an existing key's line is a comment,
    /// not part of the value: rewriting the value keeps it.
    #[tokio::test]
    async fn env_file_rewrite_preserves_an_inline_trailing_comment() {
        let (d, p) = sw07_setup("A=1 # prod only\nB=2\n");
        p.set("A", "9").await.unwrap();
        assert_eq!(
            read(&d),
            "# Managed by SecretWeaver\nA=9 # prod only\nB=2\n"
        );
    }

    /// `set` updates the single occurrence of the key and nothing else.
    #[tokio::test]
    async fn set_still_updates_the_single_occurrence() {
        let (d, p) = sw07_setup("# Managed by SecretWeaver\n\nA=old\nB=keep\n");
        let r = p.set("A", "new").await.unwrap();
        assert!(matches!(r, WriteResult::Updated));
        assert_eq!(read(&d), "# Managed by SecretWeaver\n\nA=new\nB=keep\n");
    }
}

#[cfg(test)]
mod fix_probe_tests {
    use super::*;
    use tempfile::TempDir;
    fn setup(content: &str) -> (TempDir, EnvFileProvider) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(".env.fix");
        std::fs::write(&path, content).unwrap();
        (
            dir,
            EnvFileProvider::new(path.to_str().unwrap().to_string(), false),
        )
    }
    fn read(d: &TempDir) -> String {
        std::fs::read_to_string(d.path().join(".env.fix")).unwrap()
    }

    #[tokio::test]
    async fn rewrite_preserves_crlf_line_endings() {
        let (d, p) = setup("A=1\r\nB=2\r\n");
        let e = p.read_entries().await.unwrap();
        p.write_entries(&e).await.unwrap();
        assert_eq!(read(&d), "# Managed by SecretWeaver\r\nA=1\r\nB=2\r\n");
    }

    #[tokio::test]
    async fn write_entries_refuses_a_duplicate_state() {
        let (d, p) = setup("KEEP=1\n");
        let dup = vec![
            Entry {
                key: "A".into(),
                value: "1".into(),
                exported: false,
            },
            Entry {
                key: "A".into(),
                value: "2".into(),
                exported: false,
            },
        ];
        assert!(
            p.write_entries(&dup).await.is_err(),
            "duplicate state written"
        );
        assert_eq!(read(&d), "KEEP=1\n", "file changed on a refused write");
    }
}
