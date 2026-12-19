//! Confirmed-preview schema amendments (#141).
//!
//! This module is independent of `init`, `check`, and provider operations: it
//! only prepares a complete canonical rewrite, shows a redacted preview, and
//! replaces an existing schema file after explicit confirmation and safety
//! checks. It never constructs a provider or performs network I/O.
//!
//! A proposed rewrite is parsed with duplicate-key rejection, validated with
//! the strict schema parser, serialized canonically (so comments and original
//! formatting are not preserved), and previewed with secret values and
//! credentials redacted. Apply re-validates the candidate, re-reads the target
//! to detect staleness, and safely replaces the file.
//!
//! # Replacement guarantees and residuals
//!
//! On Unix, path components and the leaf are opened with `O_NOFOLLOW`
//! relative to pinned directory fds, so a symlink planted before or during the
//! operation cannot redirect it. The leaf must be a regular file. Content is
//! written to a `0600` temporary file in the pinned parent, synced, and given
//! the original file's permission bits before the `renameat` commit point.
//! Failures before the rename remove the temporary file and leave the
//! original untouched. A failure after commit (parent `fsync`) reports
//! unconfirmed durability instead of claiming the file is unchanged.
//!
//! The snapshot is re-read immediately before the rename, but this is not an
//! atomic compare-and-swap against another writer with directory access: a
//! concurrent change in the remaining window can be overwritten. Replacement
//! changes the inode; permission bits are preserved, but ownership, ACLs and
//! extended attributes are not copied. On non-Unix platforms the symlink check
//! and replacement degrade to check-then-write with a documented TOCTOU
//! residual and best-effort durability.
//!
//! ## Known residuals (accepted trade-offs for v0.2.0)
//!
//! Two specific scenarios are not prevented by the current design; they
//! require a malicious or buggy co-writer with write access to the schema's
//! parent directory. They are documented here for transparency and tracked in
//! issue #146.
//!
//! 1. **Approval on bytes, not file instance** — The confirmation applies to
//!    a snapshot of the file's bytes. After preparation the library releases
//!    the directory handle and re-resolves the path at apply. If the target
//!    file is replaced by another regular file with *identical schema bytes*
//!    before `apply_confirmed` runs, the replacement succeeds and reports
//!    `Applied`, even though the confirmed file instance is not the one
//!    written. The final byte comparison and `O_NOFOLLOW` checks do not detect
//!    this because the successor has the same content.
//!
//! 2. **Success reporting without atomic compare-and-swap** — The Unix
//!    replacement commits by `renameat` using the destination name. The final
//!    re-read checks the destination path, not that the inode matches the
//!    staged temporary file. A co-writer with directory access could replace
//!    the staged file in the pinned parent after `create_temp` but before
//!    `renameat`, causing the library to install content the confirmer never
//!    saw, while still reporting `Applied`. Exclusive creation (`O_EXCL`)
//!    protects the initial open, but the staged file is closed before the
//!    rename, and the final check reads only the destination path.
//!
//! These residuals are accepted as known limitations for v0.2.0 because:
//! - They require a malicious/buggy co-writer with write access to the
//!   schema directory (outside the library's trust boundary).
//! - Mitigation (atomic compare-and-swap via `renameat2`/`RENAME_EXCHANGE`
//!   or `O_TMPFILE` + `linkat`) is platform-specific, adds significant
//!   complexity, and does not eliminate the need for caller-side writer
//!   coordination in shared directories.
//! - The documented guarantees already state that replacement is not an
//!   atomic compare-and-swap and that callers needing protection from
//!   concurrent edits must coordinate writers.

use std::collections::HashSet;
use std::fmt;
use std::io::BufRead;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::de::{self, Deserialize, Deserializer, EnumAccess, MapAccess, SeqAccess, Visitor};
use serde_yaml::{Mapping, Number, Value};

use super::parser;

const MAX_SCHEMA_BYTES: usize = 8 * 1024 * 1024;
const REDACTED: &str = "[redacted]";

/// Redacted preview of a complete proposed schema rewrite.
pub struct SchemaPreview {
    yaml: String,
    notices: Vec<String>,
}

impl SchemaPreview {
    /// The complete proposed schema rendered as YAML with secret values and
    /// credentials replaced by `[redacted]`.
    pub fn yaml(&self) -> &str {
        &self.yaml
    }

    /// Disclosures shown with the preview. This includes the comment and
    /// formatting loss notice for the canonical rewrite.
    pub fn notices(&self) -> &[String] {
        &self.notices
    }

    /// A canonical rewrite never preserves original comments or formatting.
    pub fn comments_and_formatting_preserved(&self) -> bool {
        false
    }

    /// Full preview text: notices first, then the redacted proposed schema.
    pub fn render(&self) -> String {
        let mut rendered = String::new();
        for notice in &self.notices {
            rendered.push_str(notice);
            rendered.push('\n');
        }
        rendered.push_str(&self.yaml);
        if !rendered.ends_with('\n') {
            rendered.push('\n');
        }
        rendered
    }
}

impl fmt::Debug for SchemaPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SchemaPreview { [redacted] }")
    }
}

/// Outcome of the explicit confirmation step and, when confirmed, apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// Confirmed, validated, and the target was replaced through the safe
    /// replacement path.
    Applied,
    /// Confirmed and valid, but the canonical proposed bytes already matched
    /// the original bytes, so no replacement was needed.
    Unchanged,
    /// The user answered `no`, `n`, `cancel`, or `q`; nothing was written.
    Cancelled,
    /// End of input before an answer; nothing was written.
    Eof,
    /// Empty or unrecognized answer; nothing was written.
    InvalidConfirmation,
}

/// A prepared schema amendment bound to a source snapshot.
///
/// The unredacted proposed bytes are kept private and redacted in `Debug`
/// output so accidental logging does not echo values or credentials.
pub struct SchemaAmendment {
    path: PathBuf,
    original: Vec<u8>,
    proposed: String,
    preview: SchemaPreview,
}

impl fmt::Debug for SchemaAmendment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SchemaAmendment { [redacted] }")
    }
}

impl SchemaAmendment {
    /// Read and validate the existing schema and the proposed complete
    /// rewrite, and prepare a redacted preview. Performs no writes.
    pub fn prepare(path: &Path, proposed_yaml: &str) -> Result<Self> {
        if proposed_yaml.len() > MAX_SCHEMA_BYTES {
            bail!("Proposed schema is too large to preview safely");
        }
        let original = read_schema_file(path)?;
        if original.len() > MAX_SCHEMA_BYTES {
            bail!("Existing schema is too large to amend safely");
        }
        let original_text = std::str::from_utf8(&original)
            .map_err(|_| anyhow!("Existing schema is not valid UTF-8"))?;
        parse_unique_yaml(original_text, "Existing schema")?;
        parser::parse_schema(original_text)
            .map_err(|e| anyhow!("Existing schema is not valid: {e}"))?;

        let candidate_value = parse_unique_yaml(proposed_yaml, "Proposed schema")?;
        parser::parse_schema(proposed_yaml)
            .map_err(|e| anyhow!("Proposed schema is not valid: {e}"))?;

        let canonical = serde_yaml::to_string(&candidate_value)
            .context("Could not render the canonical proposed schema")?;
        if canonical.len() > MAX_SCHEMA_BYTES {
            bail!("Proposed schema is too large after canonical formatting");
        }
        parse_unique_yaml(&canonical, "Proposed schema")?;
        parser::parse_schema(&canonical)
            .map_err(|e| anyhow!("Proposed schema is not valid after canonical formatting: {e}"))?;

        let mut redacted = candidate_value;
        redact_schema(&mut redacted);
        let preview_yaml = serde_yaml::to_string(&redacted)
            .context("Could not render the redacted schema preview")?;
        let preview = SchemaPreview {
            yaml: preview_yaml,
            notices: vec![
                "Preview only: no file has been written yet. Explicit confirmation is required to apply this amendment."
                    .to_string(),
                "Secret values and credentials in the proposed schema are redacted as [redacted]."
                    .to_string(),
                "Comments and formatting will not be preserved: this amendment writes a complete canonically formatted rewrite."
                    .to_string(),
            ],
        };

        Ok(Self {
            path: path.to_path_buf(),
            original,
            proposed: canonical,
            preview,
        })
    }

    /// Target schema path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Redacted preview of the complete proposed schema.
    pub fn preview(&self) -> &SchemaPreview {
        &self.preview
    }

    /// Read one confirmation line from `input`, then either return a
    /// non-applied outcome (cancellation, EOF, invalid input) or validate the
    /// candidate, re-check the original snapshot, and safely replace the
    /// target on explicit `yes`/`y`.
    pub fn apply_confirmed<R: BufRead>(&self, input: &mut R) -> Result<ApplyOutcome> {
        let mut answer = String::new();
        let read = input
            .read_line(&mut answer)
            .context("Could not read confirmation answer")?;
        if read == 0 {
            return Ok(ApplyOutcome::Eof);
        }
        match interpret_confirmation(&answer) {
            ConfirmationDecision::Confirmed => {}
            ConfirmationDecision::Cancelled => return Ok(ApplyOutcome::Cancelled),
            ConfirmationDecision::Invalid => return Ok(ApplyOutcome::InvalidConfirmation),
        }

        // Defense in depth: validate the exact candidate bytes again before
        // touching the filesystem, even though `prepare` already checked them.
        parse_unique_yaml(&self.proposed, "Proposed schema")?;
        parser::parse_schema(&self.proposed)
            .map_err(|e| anyhow!("Proposed schema is not valid: {e}"))?;

        if replace_if_unchanged(&self.path, &self.original, self.proposed.as_bytes())? {
            Ok(ApplyOutcome::Applied)
        } else {
            Ok(ApplyOutcome::Unchanged)
        }
    }
}

enum ConfirmationDecision {
    Confirmed,
    Cancelled,
    Invalid,
}

fn interpret_confirmation(line: &str) -> ConfirmationDecision {
    let trimmed = line.trim();
    if trimmed.eq_ignore_ascii_case("yes") || trimmed.eq_ignore_ascii_case("y") {
        ConfirmationDecision::Confirmed
    } else if trimmed.eq_ignore_ascii_case("no")
        || trimmed.eq_ignore_ascii_case("n")
        || trimmed.eq_ignore_ascii_case("cancel")
        || trimmed.eq_ignore_ascii_case("q")
    {
        ConfirmationDecision::Cancelled
    } else {
        ConfirmationDecision::Invalid
    }
}

// ─── Strict duplicate-key YAML parse ──────────────────────────────────

struct UniqueYaml(Value);

impl<'de> Deserialize<'de> for UniqueYaml {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(UniqueYamlVisitor)
    }
}

struct UniqueYamlVisitor;

impl<'de> Visitor<'de> for UniqueYamlVisitor {
    type Value = UniqueYaml;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a YAML value without duplicate mapping keys")
    }

    fn visit_bool<E>(self, value: bool) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::Bool(value)))
    }

    fn visit_i64<E>(self, value: i64) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::Number(Number::from(value))))
    }

    fn visit_u64<E>(self, value: u64) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::Number(Number::from(value))))
    }

    fn visit_f64<E>(self, value: f64) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::Number(Number::from(value))))
    }

    fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::String(value.to_owned())))
    }

    fn visit_string<E>(self, value: String) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::String(value)))
    }

    fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::Null))
    }

    fn visit_none<E>(self) -> std::result::Result<Self::Value, E> {
        Ok(UniqueYaml(Value::Null))
    }

    fn visit_some<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_newtype_struct<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::new();
        while let Some(item) = seq.next_element::<UniqueYaml>()? {
            values.push(item.0);
        }
        Ok(UniqueYaml(Value::Sequence(values)))
    }

    fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut mapping = Mapping::new();
        let mut seen: HashSet<Value> = HashSet::new();
        while let Some(key) = map.next_key::<UniqueYaml>()? {
            if !seen.insert(key.0.clone()) {
                return Err(de::Error::custom(
                    "duplicate mapping key in schema amendment input",
                ));
            }
            let value = map.next_value::<UniqueYaml>()?;
            mapping.insert(key.0, value.0);
        }
        Ok(UniqueYaml(Value::Mapping(mapping)))
    }

    fn visit_enum<A>(self, _data: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: EnumAccess<'de>,
    {
        Err(de::Error::custom(
            "YAML tags are unsupported in schema amendment input",
        ))
    }
}

fn parse_unique_yaml(yaml: &str, label: &str) -> Result<Value> {
    serde_yaml::from_str::<UniqueYaml>(yaml)
        .map(|parsed| parsed.0)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("duplicate mapping key") {
                anyhow!("{label} contains a duplicate mapping key; refusing ambiguous YAML")
            } else if message.contains("YAML tags are unsupported") {
                anyhow!("{label} uses an unsupported YAML tag; refusing ambiguous YAML")
            } else {
                anyhow!("{label} is not valid YAML: {message}")
            }
        })
}

// ─── Preview redaction ─────────────────────────────────────────────────

fn redact_schema(value: &mut Value) {
    let Some(root) = value.as_mapping_mut() else {
        return;
    };

    if let Some(secrets) = root
        .get_mut(Value::String("secrets".to_string()))
        .and_then(Value::as_mapping_mut)
    {
        for (_, definition) in secrets.iter_mut() {
            let Some(definition) = definition.as_mapping_mut() else {
                continue;
            };
            if let Some(default) = definition.get_mut(Value::String("default".to_string())) {
                redact_all_scalars(default);
            }
            if let Some(example) = definition.get_mut(Value::String("example".to_string())) {
                *example = Value::String(REDACTED.to_string());
            }
            // Redact enum_values for sensitive enum secrets.
            if let Some(sensitive) = definition
                .get(Value::String("sensitive".to_string()))
                .and_then(Value::as_bool)
            {
                if sensitive {
                    if let Some(format) = definition
                        .get(Value::String("format".to_string()))
                        .and_then(Value::as_str)
                    {
                        if format == "enum" {
                            if let Some(enum_values) =
                                definition.get_mut(Value::String("enum_values".to_string()))
                            {
                                redact_all_scalars(enum_values);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(stages) = root
        .get_mut(Value::String("stages".to_string()))
        .and_then(Value::as_mapping_mut)
    {
        for (_, stage) in stages.iter_mut() {
            let Some(stage) = stage.as_mapping_mut() else {
                continue;
            };
            let Some(providers) = stage
                .get_mut(Value::String("providers".to_string()))
                .and_then(Value::as_sequence_mut)
            else {
                continue;
            };
            for provider in providers {
                redact_provider(provider);
            }
        }
    }
}

fn redact_provider(provider: &mut Value) {
    const COMMAND_FIELDS: &[&str] = &[
        "push_command",
        "pull_command",
        "check_command",
        "list_command",
        "exists_command",
    ];
    let Some(provider) = provider.as_mapping_mut() else {
        return;
    };
    for (key, value) in provider.iter_mut() {
        let Some(name) = key.as_str() else {
            continue;
        };
        if COMMAND_FIELDS.contains(&name)
            || (is_credential_like_key(name) && name != "token_env_var")
        {
            *value = Value::String(REDACTED.to_string());
        } else if let Some(text) = value.as_str() {
            if let Some(redacted) = redact_url_userinfo(text) {
                *value = Value::String(redacted);
            }
        }
    }
}

fn redact_all_scalars(value: &mut Value) {
    match value {
        Value::Mapping(mapping) => {
            for (_, item) in mapping.iter_mut() {
                redact_all_scalars(item);
            }
        }
        Value::Sequence(sequence) => {
            for item in sequence {
                redact_all_scalars(item);
            }
        }
        _ => *value = Value::String(REDACTED.to_string()),
    }
}

fn is_credential_like_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "credential",
        "api_key",
        "apikey",
        "access_key",
        "private_key",
        "token",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn redact_url_userinfo(text: &str) -> Option<String> {
    let scheme_end = text.find("://")?;
    let authority_start = scheme_end + 3;
    let authority_end = text[authority_start..]
        .find(['/', '?', '#'])
        .map(|offset| authority_start + offset)
        .unwrap_or(text.len());
    let authority = &text[authority_start..authority_end];
    let at = authority.rfind('@')?;
    let mut redacted = String::with_capacity(text.len());
    redacted.push_str(&text[..authority_start]);
    redacted.push_str(REDACTED);
    redacted.push_str(&text[authority_start + at..]);
    Some(redacted)
}

// ─── Platform-safe read and replacement ────────────────────────────────

fn read_schema_file(path: &Path) -> Result<Vec<u8>> {
    platform::read_schema_file(path)
}

/// Replace `path` with `content` only when its current bytes still match
/// `expected`. Returns `true` when a replacement occurred and `false` when
/// `content == expected` (after confirming the file is still current).
///
/// See the module documentation for platform guarantees and residuals.
fn replace_if_unchanged(path: &Path, expected: &[u8], content: &[u8]) -> Result<bool> {
    platform::replace_if_unchanged(path, expected, content)
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Component, Path};

    pub(super) fn read_schema_file(path: &Path) -> Result<Vec<u8>> {
        let parent = PinnedParent::open(path)?;
        parent.read_leaf()
    }

    pub(super) fn replace_if_unchanged(
        path: &Path,
        expected: &[u8],
        content: &[u8],
    ) -> Result<bool> {
        let parent = PinnedParent::open(path)?;
        let current = parent.read_leaf()?;
        if current != expected {
            bail!(
                "Schema file {} changed since preview; refusing to write. Re-run the preview.",
                path.display()
            );
        }
        if content == expected {
            return Ok(false);
        }

        let raw_mode = parent.leaf_metadata()?.st_mode & 0o777;
        // st_mode is u32 on Linux but u16 on macOS; convert to u32 for Permissions::from_mode
        #[cfg(target_os = "macos")]
        let mode = raw_mode as u32;
        #[cfg(not(target_os = "macos"))]
        let mode = raw_mode;
        let (temp_file, temp_name) = parent.create_temp()?;
        let mut cleanup = TempCleanup {
            parent: &parent,
            name: temp_name.clone(),
            armed: true,
        };
        {
            let mut file = temp_file;
            file.write_all(content).with_context(|| {
                format!("Could not write temporary schema for {}", path.display())
            })?;
            file.set_permissions(std::fs::Permissions::from_mode(mode))
                .with_context(|| format!("Could not preserve mode for {}", path.display()))?;
            file.sync_all().with_context(|| {
                format!("Could not sync temporary schema for {}", path.display())
            })?;
        }

        // Re-read immediately before commit so ordinary concurrent edits are
        // refused rather than silently overwritten.
        let current = parent.read_leaf()?;
        if current != expected {
            bail!(
                "Schema file {} changed while preparing the replacement; refusing to write.",
                path.display()
            );
        }

        let renamed = unsafe {
            libc::renameat(
                parent.dir_fd.as_raw_fd(),
                temp_name.as_ptr(),
                parent.dir_fd.as_raw_fd(),
                parent.leaf.as_ptr(),
            )
        };
        if renamed < 0 {
            let error = std::io::Error::last_os_error();
            return Err(anyhow!(
                "Could not replace schema file {}: {error}",
                path.display()
            ));
        }
        cleanup.armed = false;

        if unsafe { libc::fsync(parent.dir_fd.as_raw_fd()) } < 0 {
            let error = std::io::Error::last_os_error();
            return Err(anyhow!(
                "write of {} committed but durability is unconfirmed (fsync failed: {error})",
                path.display()
            ));
        }
        Ok(true)
    }

    struct PinnedParent {
        dir_fd: OwnedFd,
        leaf: CString,
        leaf_display: String,
        path_display: String,
    }

    impl PinnedParent {
        fn open(path: &Path) -> Result<Self> {
            let path_display = path.display().to_string();
            let mut components: Vec<Component<'_>> = path.components().collect();
            let leaf_os = match components.pop() {
                Some(Component::Normal(name)) => name.to_owned(),
                _ => bail!("refusing to access {path_display}: no file name"),
            };
            let leaf_display = leaf_os.to_string_lossy().into_owned();
            let leaf = CString::new(leaf_os.as_bytes()).map_err(|_| {
                anyhow!("refusing to access {path_display}: file name contains a NUL byte")
            })?;

            let root: &CStr = if path.is_absolute() { c"/" } else { c"." };
            let root_fd = unsafe {
                libc::open(
                    root.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
                )
            };
            if root_fd < 0 {
                let error = std::io::Error::last_os_error();
                return Err(anyhow!(
                    "Cannot open parent directory for {path_display}: {error}"
                ));
            }
            let mut dir_fd = unsafe { OwnedFd::from_raw_fd(root_fd) };

            for component in &components {
                match component {
                    Component::CurDir | Component::RootDir | Component::Prefix(_) => continue,
                    Component::ParentDir => {
                        let next = unsafe {
                            libc::openat(
                                dir_fd.as_raw_fd(),
                                c"..".as_ptr(),
                                libc::O_RDONLY
                                    | libc::O_DIRECTORY
                                    | libc::O_NOFOLLOW
                                    | libc::O_CLOEXEC,
                            )
                        };
                        if next < 0 {
                            let error = std::io::Error::last_os_error();
                            return Err(anyhow!(
                                "Cannot open path component '..' for {path_display}: {error}"
                            ));
                        }
                        dir_fd = unsafe { OwnedFd::from_raw_fd(next) };
                    }
                    Component::Normal(name) => {
                        let name_text = name.to_string_lossy();
                        let name_c = CString::new(name.as_bytes()).map_err(|_| {
                            anyhow!(
                                "refusing to access {path_display}: path component contains a NUL byte"
                            )
                        })?;
                        let next = unsafe {
                            libc::openat(
                                dir_fd.as_raw_fd(),
                                name_c.as_ptr(),
                                libc::O_RDONLY
                                    | libc::O_DIRECTORY
                                    | libc::O_NOFOLLOW
                                    | libc::O_CLOEXEC,
                            )
                        };
                        if next < 0 {
                            let error = std::io::Error::last_os_error();
                            if is_symlink_at(dir_fd.as_raw_fd(), name_c.as_ptr()) {
                                let target = read_link_at(dir_fd.as_raw_fd(), name_c.as_ptr())
                                    .unwrap_or_else(|| "?".to_string());
                                bail!(
                                    "refusing to access {path_display}: path component {name_text} is a symbolic link -> {target}; pass the real path"
                                );
                            }
                            return Err(anyhow!(
                                "Cannot open path component {name_text} for {path_display}: {error}"
                            ));
                        }
                        dir_fd = unsafe { OwnedFd::from_raw_fd(next) };
                    }
                }
            }
            Ok(Self {
                dir_fd,
                leaf,
                leaf_display,
                path_display,
            })
        }

        fn read_leaf(&self) -> Result<Vec<u8>> {
            let leaf_fd = unsafe {
                libc::openat(
                    self.dir_fd.as_raw_fd(),
                    self.leaf.as_ptr(),
                    libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
                )
            };
            if leaf_fd < 0 {
                let error = std::io::Error::last_os_error();
                if is_symlink_at(self.dir_fd.as_raw_fd(), self.leaf.as_ptr()) {
                    let target = read_link_at(self.dir_fd.as_raw_fd(), self.leaf.as_ptr())
                        .unwrap_or_else(|| "?".to_string());
                    bail!(
                        "refusing to access {}: file {} is a symbolic link -> {target}; pass the real path",
                        self.path_display,
                        self.leaf_display
                    );
                }
                return Err(anyhow!(
                    "Cannot open schema file {}: {error}",
                    self.path_display
                ));
            }
            let file = unsafe { File::from_raw_fd(leaf_fd) };
            let metadata = file
                .metadata()
                .with_context(|| format!("Cannot inspect schema file {}", self.path_display))?;
            if !metadata.file_type().is_file() {
                bail!(
                    "refusing to access {}: not a regular file",
                    self.path_display
                );
            }
            if metadata.len() > MAX_SCHEMA_BYTES as u64 {
                bail!("Schema file {} is too large", self.path_display);
            }
            let mut content = Vec::new();
            file.take((MAX_SCHEMA_BYTES + 1) as u64)
                .read_to_end(&mut content)
                .with_context(|| format!("Cannot read schema file {}", self.path_display))?;
            if content.len() > MAX_SCHEMA_BYTES {
                bail!("Schema file {} is too large", self.path_display);
            }
            Ok(content)
        }

        fn leaf_metadata(&self) -> Result<libc::stat> {
            let mut stat: libc::stat = unsafe { std::mem::zeroed() };
            let result = unsafe {
                libc::fstatat(
                    self.dir_fd.as_raw_fd(),
                    self.leaf.as_ptr(),
                    &mut stat,
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            };
            if result < 0 {
                let error = std::io::Error::last_os_error();
                return Err(anyhow!(
                    "Cannot inspect schema file {}: {error}",
                    self.path_display
                ));
            }
            if (stat.st_mode & libc::S_IFMT) == libc::S_IFLNK {
                let target = read_link_at(self.dir_fd.as_raw_fd(), self.leaf.as_ptr())
                    .unwrap_or_else(|| "?".to_string());
                bail!(
                    "refusing to access {}: file {} is a symbolic link -> {target}; pass the real path",
                    self.path_display,
                    self.leaf_display
                );
            }
            if (stat.st_mode & libc::S_IFMT) != libc::S_IFREG {
                bail!(
                    "refusing to access {}: not a regular file",
                    self.path_display
                );
            }
            Ok(stat)
        }

        fn create_temp(&self) -> Result<(File, CString)> {
            for attempt in 0..16u64 {
                let name = format!(".swtmp-{}-{}", std::process::id(), unique_nonce(attempt));
                let name_c = CString::new(name.as_bytes())
                    .map_err(|_| anyhow!("Invalid temporary schema file name"))?;
                let fd = unsafe {
                    libc::openat(
                        self.dir_fd.as_raw_fd(),
                        name_c.as_ptr(),
                        libc::O_WRONLY
                            | libc::O_CREAT
                            | libc::O_EXCL
                            | libc::O_NOFOLLOW
                            | libc::O_CLOEXEC,
                        0o600,
                    )
                };
                if fd >= 0 {
                    return Ok((unsafe { File::from_raw_fd(fd) }, name_c));
                }
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    continue;
                }
                return Err(anyhow!(
                    "Could not create temporary file for {}: {error}",
                    self.path_display
                ));
            }
            bail!(
                "Could not create a unique temporary file for {}",
                self.path_display
            )
        }
    }

    struct TempCleanup<'a> {
        parent: &'a PinnedParent,
        name: CString,
        armed: bool,
    }

    impl Drop for TempCleanup<'_> {
        fn drop(&mut self) {
            if self.armed {
                unsafe {
                    libc::unlinkat(self.parent.dir_fd.as_raw_fd(), self.name.as_ptr(), 0);
                }
            }
        }
    }

    fn is_symlink_at(dir_fd: i32, name: *const libc::c_char) -> bool {
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        let result = unsafe { libc::fstatat(dir_fd, name, &mut stat, libc::AT_SYMLINK_NOFOLLOW) };
        result == 0 && (stat.st_mode & libc::S_IFMT) == libc::S_IFLNK
    }

    fn read_link_at(dir_fd: i32, name: *const libc::c_char) -> Option<String> {
        let mut buffer = [0u8; 4096];
        let length = unsafe {
            libc::readlinkat(
                dir_fd,
                name,
                buffer.as_mut_ptr() as *mut libc::c_char,
                buffer.len(),
            )
        };
        if length < 0 {
            return None;
        }
        Some(String::from_utf8_lossy(&buffer[..length as usize]).into_owned())
    }
}

fn unique_nonce(attempt: u64) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ counter.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ attempt
}

#[cfg(not(unix))]
mod platform {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::{Read, Write};

    pub(super) fn read_schema_file(path: &Path) -> Result<Vec<u8>> {
        read_bounded(path)
    }

    fn check_no_symlinks(path: &Path) -> Result<()> {
        let display = path.display();
        let mut probe = PathBuf::new();
        for component in path.components() {
            match component {
                std::path::Component::Normal(name) => probe.push(name),
                std::path::Component::RootDir => probe.push("/"),
                std::path::Component::ParentDir => probe.push(".."),
                std::path::Component::CurDir => continue,
                _ => {}
            }
            if probe.as_os_str().is_empty() {
                continue;
            }
            if let Ok(metadata) = fs::symlink_metadata(&probe) {
                if metadata.file_type().is_symlink() {
                    let target = fs::read_link(&probe)
                        .map(|target| target.display().to_string())
                        .unwrap_or_else(|_| "?".to_string());
                    bail!(
                        "refusing to access {display}: path component {} is a symbolic link -> {target}; pass the real path",
                        probe.display()
                    );
                }
            }
        }
        Ok(())
    }

    fn read_bounded(path: &Path) -> Result<Vec<u8>> {
        check_no_symlinks(path)?;
        let metadata = fs::symlink_metadata(path)
            .with_context(|| format!("Cannot inspect schema file {}", path.display()))?;
        if metadata.file_type().is_symlink() {
            bail!(
                "refusing to access {}: file is a symbolic link; pass the real path",
                path.display()
            );
        }
        if !metadata.file_type().is_file() {
            bail!("refusing to access {}: not a regular file", path.display());
        }
        if metadata.len() > MAX_SCHEMA_BYTES as u64 {
            bail!("Schema file {} is too large", path.display());
        }
        let mut file = fs::File::open(path)
            .with_context(|| format!("Cannot open schema file {}", path.display()))?;
        let mut content = Vec::new();
        file.by_ref()
            .take((MAX_SCHEMA_BYTES + 1) as u64)
            .read_to_end(&mut content)
            .with_context(|| format!("Cannot read schema file {}", path.display()))?;
        if content.len() > MAX_SCHEMA_BYTES {
            bail!("Schema file {} is too large", path.display());
        }
        Ok(content)
    }

    pub(super) fn replace_if_unchanged(
        path: &Path,
        expected: &[u8],
        content: &[u8],
    ) -> Result<bool> {
        check_no_symlinks(path)?;
        let current = read_bounded(path)?;
        if current != expected {
            bail!(
                "Schema file {} changed since preview; refusing to write. Re-run the preview.",
                path.display()
            );
        }
        if content == expected {
            return Ok(false);
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            bail!("refusing to access {}: not a regular file", path.display());
        }
        let permissions = metadata.permissions();

        let mut file = None;
        let mut temp_path = None;
        for attempt in 0..16u64 {
            let candidate = parent.join(format!(
                ".swtmp-{}-{}",
                std::process::id(),
                unique_nonce(attempt)
            ));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(opened) => {
                    file = Some(opened);
                    temp_path = Some(candidate);
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(anyhow!(
                        "Could not create temporary file for {}: {error}",
                        path.display()
                    ));
                }
            }
        }
        let (Some(mut file), Some(temp_path)) = (file, temp_path) else {
            bail!(
                "Could not create a unique temporary file for {}",
                path.display()
            );
        };

        let write_result = (|| -> Result<()> {
            file.write_all(content).with_context(|| {
                format!("Could not write temporary schema for {}", path.display())
            })?;
            file.set_permissions(permissions)
                .with_context(|| format!("Could not preserve mode for {}", path.display()))?;
            file.sync_all().with_context(|| {
                format!("Could not sync temporary schema for {}", path.display())
            })?;
            Ok(())
        })();
        drop(file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }

        let current = match read_bounded(path) {
            Ok(current) => current,
            Err(error) => {
                let _ = fs::remove_file(&temp_path);
                return Err(error);
            }
        };
        if current != expected {
            let _ = fs::remove_file(&temp_path);
            bail!(
                "Schema file {} changed while preparing the replacement; refusing to write.",
                path.display()
            );
        }
        if let Err(error) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(anyhow!(
                "Could not replace schema file {}: {error}",
                path.display()
            ));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Cursor;
    use tempfile::TempDir;

    const SCHEMA: &str = r#"# original comment that a canonical rewrite drops
version: "1"
project:
  name: demo
stages:
  local:
    providers:
      - type: env_file
        id: local-file
        path: .env.local
secrets:
  API_TOKEN:
    required: [local]
    default:
      local: original-default-value
    example: original-example-secret
    destinations:
      local: local-file
"#;

    fn candidate() -> String {
        SCHEMA
            .replace("# original comment that a canonical rewrite drops\n", "")
            .replace("name: demo", "name: demo\n  description: amended")
            .replace("original-default-value", "new-default-secret")
            .replace("original-example-secret", "new-example-secret")
    }

    /// TempDir whose path is canonicalized so the pinned directory walk does
    /// not refuse a platform-level symlink such as macOS `/var`.
    struct TestDir {
        _inner: TempDir,
        path: PathBuf,
    }

    impl TestDir {
        fn new() -> Self {
            let inner = TempDir::new().unwrap();
            let path = fs::canonicalize(inner.path()).unwrap();
            Self {
                _inner: inner,
                path,
            }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    fn write_schema(dir: &TestDir, content: &str) -> PathBuf {
        let path = dir.path().join("secretweaver.yaml");
        fs::write(&path, content).unwrap();
        path
    }

    fn dir_entries(path: &Path) -> Vec<String> {
        let mut entries: Vec<String> = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        entries
    }

    #[test]
    fn preview_redacts_secret_values_and_credentials_and_discloses_comment_loss() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let candidate = candidate()
            .replace(
                "      - type: env_file\n        id: local-file\n        path: .env.local\n",
                "      - type: env_file\n        id: local-file\n        path: .env.local\n      - type: shell\n        id: helper\n        name: helper\n        push_command: \"echo credential=shell-push-secret\"\n        pull_command: \"echo shell-pull-secret\"\n        list_command: \"echo shell-list-secret\"\n      - type: hashicorp_vault\n        id: vault\n        address: https://user:vault-credential@vault.example\n        path: kv\n",
            );

        let amendment = SchemaAmendment::prepare(&path, &candidate).unwrap();
        let preview = amendment.preview();
        let rendered = preview.render();

        assert!(preview.yaml().contains("API_TOKEN"));
        assert!(preview.yaml().contains("amended"));
        assert!(preview.yaml().contains(REDACTED));
        assert!(rendered.contains("Comments and formatting will not be preserved"));
        assert!(rendered.contains("Preview only"));
        assert!(!preview.comments_and_formatting_preserved());

        for secret in [
            "new-default-secret",
            "new-example-secret",
            "shell-push-secret",
            "shell-pull-secret",
            "shell-list-secret",
            "vault-credential",
            "original-default-value",
            "original-example-secret",
        ] {
            assert!(
                !rendered.contains(secret),
                "preview leaked {secret}: {rendered}"
            );
        }
        assert!(preview.yaml().contains("https://[redacted]@vault.example"));
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
    }

    #[test]
    fn preview_only_does_not_write_the_file() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        let _ = amendment.preview().render();
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[test]
    fn confirmation_yes_applies_the_complete_rewrite() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        let outcome = amendment
            .apply_confirmed(&mut Cursor::new(b"yes\n"))
            .unwrap();
        assert_eq!(outcome, ApplyOutcome::Applied);
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("description: amended"));
        assert!(!written.contains("original comment"));
        assert!(parser::parse_schema(&written).is_ok());
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[test]
    fn uppercase_y_confirmation_is_accepted() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        let outcome = amendment.apply_confirmed(&mut Cursor::new(b"Y\n")).unwrap();
        assert_eq!(outcome, ApplyOutcome::Applied);
    }

    #[test]
    fn cancellation_eof_and_invalid_answers_never_write() {
        for (input, expected) in [
            (b"no\n".as_slice(), ApplyOutcome::Cancelled),
            (b"n\n".as_slice(), ApplyOutcome::Cancelled),
            (b"cancel\n".as_slice(), ApplyOutcome::Cancelled),
            (b"".as_slice(), ApplyOutcome::Eof),
            (b"\n".as_slice(), ApplyOutcome::InvalidConfirmation),
            (b"maybe\n".as_slice(), ApplyOutcome::InvalidConfirmation),
        ] {
            let dir = TestDir::new();
            let path = write_schema(&dir, SCHEMA);
            let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
            let outcome = amendment.apply_confirmed(&mut Cursor::new(input)).unwrap();
            assert_eq!(outcome, expected);
            assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
            assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
        }
    }

    #[test]
    fn invalid_candidate_is_rejected_before_preview_or_write() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let invalid = candidate().replace("local: local-file", "local: missing-provider");
        let error = SchemaAmendment::prepare(&path, &invalid)
            .unwrap_err()
            .to_string();
        assert!(error.contains("is not valid"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[test]
    fn apply_revalidates_candidate_and_writes_nothing_when_invalid() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let mut amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        amendment.proposed = candidate().replace("local: local-file", "local: missing-provider");
        let error = amendment
            .apply_confirmed(&mut Cursor::new(b"yes\n"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("is not valid"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[test]
    fn stale_source_is_refused_without_overwriting_concurrent_edit() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        let concurrent = candidate().replace("description: amended", "description: concurrent");
        fs::write(&path, &concurrent).unwrap();
        let error = amendment
            .apply_confirmed(&mut Cursor::new(b"yes\n"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("changed since preview"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), concurrent);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[test]
    fn unchanged_canonical_rewrite_reports_unchanged_without_replacing() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, SCHEMA).unwrap();
        let canonical = amendment.proposed.clone();
        assert_eq!(
            amendment
                .apply_confirmed(&mut Cursor::new(b"yes\n"))
                .unwrap(),
            ApplyOutcome::Applied
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), canonical);
        let again = SchemaAmendment::prepare(&path, &canonical).unwrap();
        let outcome = again.apply_confirmed(&mut Cursor::new(b"yes\n")).unwrap();
        assert_eq!(outcome, ApplyOutcome::Unchanged);
        assert_eq!(fs::read_to_string(&path).unwrap(), canonical);
    }

    #[test]
    fn unsupported_or_ambiguous_yaml_is_rejected_without_write() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let tagged = candidate().replace("name: demo", "name: !custom demo");
        assert!(SchemaAmendment::prepare(&path, &tagged).is_err());
        let multiple_documents = format!("{SCHEMA}\n---\nversion: \"1\"\n");
        assert!(SchemaAmendment::prepare(&path, &multiple_documents).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[test]
    fn duplicate_mapping_keys_are_rejected_in_original_and_candidate() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let duplicate_candidate = candidate().replace(
            "secrets:\n  API_TOKEN:",
            "secrets:\n  API_TOKEN:\n    required: [local]\n  API_TOKEN:",
        );
        let error = SchemaAmendment::prepare(&path, &duplicate_candidate)
            .unwrap_err()
            .to_string();
        assert!(error.contains("duplicate mapping key"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);

        let duplicate_original = SCHEMA.replace(
            "project:\n  name: demo",
            "project:\n  name: demo\n  name: again",
        );
        fs::write(&path, &duplicate_original).unwrap();
        let error = SchemaAmendment::prepare(&path, &candidate())
            .unwrap_err()
            .to_string();
        assert!(error.contains("duplicate mapping key"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), duplicate_original);
    }

    #[test]
    fn errors_do_not_echo_secret_values_from_the_candidate() {
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let invalid = candidate().replace(
            "  description: amended",
            "  description: amended\n  secret_value_typo: error-secret-marker",
        );
        let error = SchemaAmendment::prepare(&path, &invalid)
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown field"), "{error}");
        assert!(!error.contains("error-secret-marker"), "{error}");
    }

    #[test]
    fn schema_editing_does_not_execute_shell_providers_or_contact_remotes() {
        let dir = TestDir::new();
        let marker = dir.path().join("executed");
        let path = write_schema(&dir, SCHEMA);
        let candidate = candidate().replace(
            "      - type: env_file\n        id: local-file\n        path: .env.local\n",
            &format!(
                "      - type: env_file\n        id: local-file\n        path: .env.local\n      - type: shell\n        id: helper\n        name: helper\n        push_command: \"touch {}\"\n        pull_command: \"touch {}\"\n        list_command: \"touch {}\"\n",
                marker.display(),
                marker.display(),
                marker.display()
            ),
        );
        let amendment = SchemaAmendment::prepare(&path, &candidate).unwrap();
        let outcome = amendment
            .apply_confirmed(&mut Cursor::new(b"yes\n"))
            .unwrap();
        assert_eq!(outcome, ApplyOutcome::Applied);
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn apply_preserves_existing_permissions_and_leaves_no_temp_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        let outcome = amendment
            .apply_confirmed(&mut Cursor::new(b"yes\n"))
            .unwrap();
        assert_eq!(outcome, ApplyOutcome::Applied);
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_paths_are_refused_at_prepare_and_apply() {
        let dir = TestDir::new();
        let victim = dir.path().join("victim.yaml");
        fs::write(&victim, SCHEMA).unwrap();
        let link = dir.path().join("secretweaver.yaml");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        let error = SchemaAmendment::prepare(&link, &candidate())
            .unwrap_err()
            .to_string();
        assert!(error.contains("symbolic link"), "{error}");
        assert_eq!(fs::read_to_string(&victim).unwrap(), SCHEMA);

        // Swap the leaf for a symlink to a same-content victim after preview.
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        let victim = dir.path().join("victim.yaml");
        fs::write(&victim, SCHEMA).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&victim, &path).unwrap();
        let error = amendment
            .apply_confirmed(&mut Cursor::new(b"yes\n"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("symbolic link"), "{error}");
        assert_eq!(fs::read_to_string(&victim).unwrap(), SCHEMA);

        // A symlinked parent directory is refused too.
        let victim_dir = dir.path().join("victim-dir");
        fs::create_dir(&victim_dir).unwrap();
        fs::write(victim_dir.join("schema.yaml"), SCHEMA).unwrap();
        let attacker = dir.path().join("attacker");
        fs::create_dir(&attacker).unwrap();
        std::os::unix::fs::symlink(&victim_dir, attacker.join("link")).unwrap();
        let through_link = attacker.join("link").join("schema.yaml");
        let error = SchemaAmendment::prepare(&through_link, &candidate())
            .unwrap_err()
            .to_string();
        assert!(error.contains("symbolic link"), "{error}");
        assert_eq!(
            fs::read_to_string(victim_dir.join("schema.yaml")).unwrap(),
            SCHEMA
        );
    }

    #[cfg(unix)]
    #[test]
    fn precommit_filesystem_failure_preserves_original_and_removes_temp() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new();
        let path = write_schema(&dir, SCHEMA);
        let amendment = SchemaAmendment::prepare(&path, &candidate()).unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let result = amendment.apply_confirmed(&mut Cursor::new(b"yes\n"));
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let error = result.unwrap_err().to_string();
        assert!(!error.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), SCHEMA);
        assert_eq!(dir_entries(dir.path()), vec!["secretweaver.yaml"]);
    }
}
