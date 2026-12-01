//! The `SecretProvider` contract every backend implements.

use async_trait::async_trait;
use std::collections::HashMap;

/// A secret value with optional provider-specific metadata.
#[derive(Debug, Clone)]
pub struct SecretValue {
    pub key: String,
    pub value: String,
    pub metadata: HashMap<String, String>,
}

/// What a provider can do. Every provider declares this through
/// [`SecretProvider::capabilities`]; the CLI and the shared conformance
/// suite act on it (FR-PRV-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderCapabilities {
    /// Secret **values** can be read back. Write-only backends (GitHub
    /// Actions) return `false`: `get`/`get_all` yield masked placeholders,
    /// value-dependent validation (format/pattern/length) is skipped —
    /// presence is still enforced — and `pull` is refused before any
    /// network call.
    pub can_read_values: bool,
    /// Keys can be listed without values (`list_keys`).
    pub can_list_keys: bool,
    /// Secrets can be deleted (`delete`).
    pub can_delete: bool,
    /// One provider instance can address several scopes (repository vs
    /// environment, deployment targets). Scopes are bound at construction;
    /// the trait itself is scope-less.
    pub supports_scoping: bool,
}

/// Names-only presence for an individual provider scope. No value comparison
/// or recovery is implied by `Present`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Present,
    Missing,
    Unknown,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScopedPresence {
    pub scope: String,
    pub presence: Presence,
    /// Describes only known provider disclosure limits, never the value.
    pub value_status: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteResult {
    Created,
    Updated,
    Unchanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteResult {
    Deleted,
    NotFound,
}

impl std::fmt::Display for WriteResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Created => write!(f, "created"),
            Self::Updated => write!(f, "updated"),
            Self::Unchanged => write!(f, "unchanged"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("Authentication failed: {0}")]
    Auth(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Operation not supported: {0}")]
    Unsupported(String),

    #[error("Validation failed: {0}")]
    Validation(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

/// Sanitize a response-controlled request id (SW-10, #109).
///
/// Order matters (round-3 amendment): redact known secrets first — a
/// reflected credential must be removed in full — then filter to
/// `[A-Za-z0-9:_-]` (anything else becomes `?`), then truncate to 64
/// chars. Filtering or truncating first could mangle a reflected
/// credential so the full secret no longer matches. If nothing valid
/// remains, the caller omits the ` (request id …)` clause entirely.
pub(crate) fn sanitized_request_id(raw: Option<&[u8]>, secrets: &[&str]) -> Option<String> {
    let mut bytes = raw?.to_vec();
    // Longest first: when one secret is a prefix of another (a token that is
    // a prefix of the submitted value, or vice versa), shortening the longer
    // one first would leave a residue of the shorter match that no rule can
    // remove afterwards.
    let mut needles: Vec<&[u8]> = secrets
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.as_bytes())
        .collect();
    needles.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for pat in needles {
        let mut i = 0;
        while i + pat.len() <= bytes.len() {
            if &bytes[i..i + pat.len()] == pat {
                bytes.splice(i..i + pat.len(), b"REDACTED".iter().copied());
                i += b"REDACTED".len();
            } else {
                i += 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    let filtered: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-') {
                c
            } else {
                '?'
            }
        })
        .take(64)
        .collect();
    if filtered
        .chars()
        .any(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
    {
        Some(filtered)
    } else {
        None
    }
}

#[async_trait]
pub trait SecretProvider: Send + Sync {
    /// Human-readable provider name (used in output and reports).
    fn name(&self) -> &str;

    /// Declare what this provider can do. Required: every provider states
    /// its capabilities explicitly instead of inheriting a default.
    fn capabilities(&self) -> ProviderCapabilities;

    /// Check the provider is reachable and usable.
    async fn health_check(&self) -> Result<(), ProviderError>;

    /// Retrieve a single secret, or `None` if absent.
    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError>;

    /// Retrieve all secrets managed by this provider.
    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError>;

    /// Create or update a single secret.
    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError>;

    /// Delete a secret.
    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError>;

    /// Check existence without revealing the value.
    async fn exists(&self, key: &str) -> Result<bool, ProviderError>;

    /// List all keys (never values).
    async fn list_keys(&self) -> Result<Vec<String>, ProviderError>;

    /// Read provider-facing names for one explicitly selected scope. The default
    /// performs no operations; callers must obtain informed consent first.
    /// A successful result is scoped and complete under the provider's stated
    /// limitations; ambiguity, malformed metadata and partial lists must error.
    async fn discover_names(&self, _scope: &str) -> Result<Vec<String>, ProviderError> {
        Err(ProviderError::Unsupported(
            "scoped discovery is unavailable".into(),
        ))
    }

    /// Report a name's presence per scope without exposing or comparing values.
    /// Providers must explicitly implement this; the default executes nothing.
    async fn inspect_presence(&self, _key: &str) -> Result<Vec<ScopedPresence>, ProviderError> {
        Err(ProviderError::Unsupported(
            "scoped presence inspection is unavailable".into(),
        ))
    }

    /// Batch set. Providers may override to optimize; the default
    /// implementation sets keys sequentially.
    async fn set_many(
        &self,
        secrets: &[(&str, &str)],
    ) -> Result<Vec<(String, WriteResult)>, ProviderError> {
        let mut results = Vec::with_capacity(secrets.len());
        for (k, v) in secrets {
            let r = self.set(k, v).await?;
            results.push((k.to_string(), r));
        }
        Ok(results)
    }
}
