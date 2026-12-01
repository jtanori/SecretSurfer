//! Vercel project env-var provider (issue #13, FR-PRV-5/FR-PRV-1).
//!
//! Manages one environment-variable record per secret key in a Vercel
//! project through the REST API:
//!
//! - collection `/v10/projects/{project_id}/env` — list and create;
//! - record `/v9/projects/{project_id}/env/{env_id}` — read (with
//!   decryption), edit (PATCH) and delete;
//! - health `/v9/projects/{project_id}`;
//! - `teamId` is added to every query when `team_id` is configured.
//!
//! Semantics pinned by `plans/vercel-provider-13.md`:
//!
//! - **Writes are `type: "encrypted"` and edit-only**: updating an existing
//!   variable PATCHes its record; the provider never deletes-then-creates
//!   (issue AC: "Updating a variable never leaves it deleted").
//! - **A value is readable only when the API returned it decrypted.**
//!   The list carries each record's *stored form*: the plaintext for a
//!   `plain` value, Vercel's base64 `{"v":…,"c":…,"k":[…]}` envelope for
//!   an `encrypted` one, `""` for `sensitive` (whose decrypting read
//!   answers null). Stored forms are never values: mask text is never a
//!   value anywhere; an empty read-back or an undecrypted envelope is not
//!   a value where a value is being protected. A withheld record becomes
//!   a masked placeholder with
//!   `write_only=true` metadata, so `validate` does not format-check it
//!   and `pull` never writes it over a real local value (the checker and
//!   orchestrator already honor that metadata).
//! - **One managed record per key.** Vercel allows several records sharing
//!   a key (different targets/branches). The provider manages exactly one:
//!   the record whose `target` set equals the configured targets, else the
//!   single record with that key (retargeted on write), else — when several
//!   compete with no exact match — an error naming the `env_id`s. Batch
//!   reads (`get_all`) mark such keys masked+ambiguous instead of failing.
//! - **Truncated lists fail loud** (`has_next_page`): a partial list would
//!   read as missing keys.
//!
//! Out of scope for v0.2.0 (documented in providers.md): branch-scoped
//! preview variables, team-shared env vars, pagination beyond one list call.
//!
//! Errors never echo the token or secret values; API errors carry Vercel's
//! `x-vercel-id` request id and actionable 401/403/404 guidance.

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::traits::{
    sanitized_request_id, DeleteResult, Presence, ProviderCapabilities, ProviderError,
    ScopedPresence, SecretProvider, SecretValue, WriteResult,
};
use super::MASKED;

const DEFAULT_API_BASE: &str = "https://api.vercel.com";
const VALID_TARGETS: [&str; 3] = ["production", "preview", "development"];

/// One environment-variable record as returned by the Vercel API.
struct EnvRecord {
    id: String,
    key: String,
    /// `value` as the API returned it: `Some` only when decrypted.
    value: Option<String>,
    env_type: Option<String>,
    target: Vec<String>,
    /// Branch-scoped preview record (`gitBranch`). Out of scope for
    /// v0.2.0 and never the managed record (F5): retargeting one would
    /// push a branch secret to production targets.
    git_branch: Option<String>,
}

/// How a key resolves to the managed record (the one-record-per-key rule).
enum Resolved {
    None,
    One(EnvRecord),
    /// Several records share the key with no exact target match; carries
    /// `(env_id, targets)` pairs for the error message.
    Ambiguous(Vec<(String, Vec<String>)>),
}

/// A value-free preview of a Vercel mutation. It is bound to one provider
/// instance and consumed on use; it cannot be constructed by callers.
/// Previewing only performs a read and is not authorization to mutate.
pub struct MutationPreview {
    instance_id: uuid::Uuid,
    api_base: String,
    key: String,
    action: MutationAction,
    current_targets: Vec<String>,
    requested_targets: Vec<String>,
    records: Vec<ImpactRecord>,
}

impl std::fmt::Debug for MutationPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MutationPreview { [redacted] }")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationAction {
    Create,
    Update,
    Retarget,
    Delete,
    NotFound,
}

impl MutationPreview {
    pub fn action(&self) -> MutationAction {
        self.action
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn current_targets(&self) -> &[String] {
        &self.current_targets
    }
    pub fn requested_targets(&self) -> &[String] {
        &self.requested_targets
    }
}

// Metadata only: do not retain a value or print API-controlled fields.
#[derive(PartialEq, Eq)]
struct ImpactRecord {
    id: String,
    target: Vec<String>,
    env_type: String,
}

pub struct VercelProvider {
    instance_id: uuid::Uuid,
    project_id: String,
    team_id: Option<String>,
    target: Vec<String>,
    /// Name of the environment variable holding the token (for error text).
    token_env_var: String,
    token: String,
    api_base: String,
    client: reqwest::Client,
}

impl VercelProvider {
    /// Build a provider. `token_env_var` names the environment variable
    /// that holds the Vercel token (the issue's constructor signature); the
    /// token itself is never taken from the schema. An empty `target` list
    /// means all three deployment targets.
    pub fn new(
        project_id: &str,
        team_id: Option<String>,
        target: Vec<String>,
        token_env_var: &str,
    ) -> Result<Self, ProviderError> {
        if project_id.trim().is_empty() {
            return Err(ProviderError::Validation(
                "vercel: `project_id` must not be empty.".to_string(),
            ));
        }
        if token_env_var.trim().is_empty() {
            return Err(ProviderError::Validation(
                "vercel: `token_env_var` must name an environment variable.".to_string(),
            ));
        }
        let target = if target.is_empty() {
            VALID_TARGETS.iter().map(|s| s.to_string()).collect()
        } else {
            for t in &target {
                if !VALID_TARGETS.contains(&t.as_str()) {
                    return Err(ProviderError::Validation(format!(
                        "vercel: unknown target '{t}'. Valid targets are: {}.",
                        VALID_TARGETS.join(", ")
                    )));
                }
            }
            target
        };
        let token = std::env::var(token_env_var).unwrap_or_default();
        if token.trim().is_empty() {
            return Err(ProviderError::Auth(format!(
                "vercel: environment variable '{token_env_var}' is not set. Create a Vercel \
                 access token (vercel.com/account/tokens) with read/write access to the \
                 project's environment variables and export it as '{token_env_var}'."
            )));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| ProviderError::Other(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            instance_id: uuid::Uuid::new_v4(),
            project_id: project_id.to_string(),
            team_id,
            target,
            token_env_var: token_env_var.to_string(),
            token,
            api_base: DEFAULT_API_BASE.to_string(),
            client,
        })
    }

    /// Override the API base URL (tests). The value is used verbatim minus
    /// a trailing `/`.
    pub fn with_api_base(mut self, api_base: &str) -> Self {
        self.api_base = api_base.trim_end_matches('/').to_string();
        self
    }

    /// `?teamId=…` when a team is configured (percent-encoded, F7).
    fn team_query(&self) -> String {
        match &self.team_id {
            Some(t) => format!("?teamId={}", Self::encode(t)),
            None => String::new(),
        }
    }

    /// Percent-encode a URL path segment or query value (unreserved
    /// characters pass through). Ids come from the schema or from API
    /// responses and must not be able to add parameters or path segments
    /// (F7: `team_id: "team_1&target=production"` used to inject a second
    /// query parameter on the wire).
    fn encode(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    out.push(b as char)
                }
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }

    fn team_clause(&self) -> String {
        match &self.team_id {
            Some(t) => format!(" (team: {t})"),
            None => String::new(),
        }
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path_and_query: &str,
        body: Option<Value>,
    ) -> Result<reqwest::Response, ProviderError> {
        let url = format!("{}{}", self.api_base, path_and_query);
        let mut req = self
            .client
            .request(method, &url)
            .bearer_auth(&self.token)
            .header(reqwest::header::ACCEPT, "application/json")
            .header(
                reqwest::header::USER_AGENT,
                concat!("secretweaver/", env!("CARGO_PKG_VERSION")),
            );
        if let Some(b) = body {
            req = req.json(&b);
        }
        req.send().await.map_err(|e| {
            ProviderError::Other(format!(
                "Vercel API request to {url} failed: {e}. Check network access."
            ))
        })
    }

    /// Convert a non-success response into an actionable error (SW-10,
    /// #109). No remote free text is displayed — not the raw body, not the
    /// structured error message. What remains remote-derived is the request
    /// id (`x-vercel-id`), redacted, filtered and bounded. Frozen shape:
    /// `{provider} {op} failed: HTTP {status} (request id {id}){hint_suffix}`.
    async fn error_from_response(
        &self,
        resp: reqwest::Response,
        context: &str,
        submitted: Option<&str>,
    ) -> ProviderError {
        let status = resp.status();
        let request_id = resp
            .headers()
            .get("x-vercel-id")
            .map(|v| v.as_bytes().to_vec());
        let mut secrets: Vec<&str> = vec![&self.token];
        if let Some(v) = submitted {
            secrets.push(v);
        }
        let id_clause = match sanitized_request_id(request_id.as_deref(), &secrets) {
            Some(id) => format!(" (request id {id})"),
            None => String::new(),
        };
        let head = format!(
            "{} {} failed: HTTP {}{id_clause}",
            self.name(),
            context,
            status.as_u16()
        );
        match status.as_u16() {
            401 => ProviderError::Auth(format!(
                "{head}: Check that the token in environment variable '{}' is valid and unexpired (create one at vercel.com/account/tokens with read/write access to project '{}'{}).",
                self.token_env_var,
                self.project_id,
                self.team_clause()
            )),
            403 => ProviderError::Auth(format!(
                "{head}: The token in environment variable '{}' cannot manage environment variables of project '{}'{} — check the token's team scope and that `team_id` names the team that owns the project.",
                self.token_env_var,
                self.project_id,
                self.team_clause()
            )),
            404 => ProviderError::NotFound(format!(
                "{head}: Verify `project_id: {}` spelling{} and that the token can see the project.",
                self.project_id,
                self.team_clause()
            )),
            _ => ProviderError::Other(head),
        }
    }

    /// List every env record in one call. Fails loud when Vercel flags the
    /// response as truncated (D10).
    async fn list_envs(&self) -> Result<Vec<EnvRecord>, ProviderError> {
        let path = format!(
            "/v10/projects/{}/env{}",
            Self::encode(&self.project_id),
            self.team_query()
        );
        let resp = self.send(reqwest::Method::GET, &path, None).await?;
        if !resp.status().is_success() {
            return Err(self.error_from_response(resp, "list env vars", None).await);
        }
        let body = super::read_bounded_json(resp).await?;
        // Malformed pagination metadata must not turn a partial listing into
        // a false absence claim.
        if let Some(pagination) = body.get("pagination").filter(|v| !v.is_null()) {
            if !pagination.is_object() {
                return Err(ProviderError::Other(
                    "Vercel returned invalid pagination metadata".into(),
                ));
            }
        }
        for key in ["has_next_page", "hasNextPage"] {
            if body
                .get(key)
                .is_some_and(|v| !v.is_null() && !v.is_boolean())
            {
                return Err(ProviderError::Other(
                    "Vercel returned invalid pagination metadata".into(),
                ));
            }
        }
        // Vercel flags a partial page with a non-null `pagination.next`
        // cursor; `has_next_page`/`hasNextPage` are accepted too (F6).
        let truncated = body
            .pointer("/pagination/next")
            .map(|v| !v.is_null())
            .unwrap_or(false)
            || ["has_next_page", "hasNextPage"]
                .iter()
                .any(|key| body.get(*key).and_then(|v| v.as_bool()) == Some(true));
        if truncated {
            return Err(ProviderError::Other(format!(
                "Vercel returned a truncated environment list for project '{}'{}, so keys would \
                 silently read as missing. Refusing to continue; a later release may paginate.",
                self.project_id,
                self.team_clause()
            )));
        }
        let envs = body.get("envs").and_then(|v| v.as_array()).ok_or_else(|| {
            ProviderError::Other(
                "Vercel env list response has no `envs` array (unexpected shape).".to_string(),
            )
        })?;
        envs.iter()
            .map(|e| {
                let id = e.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                let key = e.get("key").and_then(|v| v.as_str()).unwrap_or_default();
                if id.is_empty() || key.is_empty() {
                    return Err(ProviderError::Other(
                        "Vercel returned an environment record without an id or key.".to_string(),
                    ));
                }
                if let Some(targets) = e.get("target").filter(|value| !value.is_null()) {
                    if !targets
                        .as_array()
                        .is_some_and(|a| a.iter().all(|v| v.as_str().is_some()))
                    {
                        return Err(ProviderError::Other(
                            "Vercel returned invalid target metadata".into(),
                        ));
                    }
                }
                if let Some(branch) = e.get("gitBranch").filter(|value| !value.is_null()) {
                    if !branch.is_string() {
                        return Err(ProviderError::Other(
                            "Vercel returned invalid branch metadata".into(),
                        ));
                    }
                }
                Ok(EnvRecord {
                    id: id.to_string(),
                    key: key.to_string(),
                    value: e.get("value").and_then(|v| v.as_str()).map(String::from),
                    env_type: e.get("type").and_then(|v| v.as_str()).map(String::from),
                    target: e
                        .get("target")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default(),
                    git_branch: e
                        .get("gitBranch")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                })
            })
            .collect()
    }

    /// Preview a value-free write impact after the caller has obtained
    /// explicit consent for the remote read. This does not authorize a write.
    pub async fn preview_write(&self, key: &str) -> Result<MutationPreview, ProviderError> {
        self.preview_mutation(key, false).await
    }

    /// Preview all targets affected by a record delete. A later delete refuses
    /// if any affected target exceeds this provider's configured scope.
    pub async fn preview_delete(&self, key: &str) -> Result<MutationPreview, ProviderError> {
        self.preview_mutation(key, true).await
    }

    async fn preview_mutation(
        &self,
        key: &str,
        delete: bool,
    ) -> Result<MutationPreview, ProviderError> {
        if key.is_empty() || key.chars().any(char::is_control) {
            return Err(ProviderError::Validation("Invalid secret name".into()));
        }
        let mut requested = self.target.clone();
        requested.sort();
        if requested.is_empty()
            || requested
                .iter()
                .any(|t| !VALID_TARGETS.contains(&t.as_str()))
            || requested.windows(2).any(|pair| pair[0] == pair[1])
        {
            return Err(ProviderError::Validation(
                "Invalid configured Vercel targets".into(),
            ));
        }
        // Do not relay API error strings that might contain response-controlled
        // text or schema literals. A failure is unknown, never an empty list.
        let records = self.list_envs().await.map_err(|_| {
            ProviderError::Other(
                "Vercel record metadata could not be verified; check access and retry".into(),
            )
        })?;
        let mut all_ids = std::collections::HashSet::new();
        if records.iter().any(|record| !all_ids.insert(&record.id)) {
            return Err(ProviderError::Validation(
                "Duplicate Vercel record identifiers".into(),
            ));
        }
        let mut relevant = Vec::new();
        for record in records.into_iter().filter(|r| r.key == key) {
            // Branch-specific management is not supported. Do not guess if a
            // branch record shares the key with a project-wide operation.
            if record.git_branch.is_some() {
                return Err(ProviderError::Validation(
                    "Branch-scoped record impact is unsupported".into(),
                ));
            }
            let mut targets = record.target;
            targets.sort();
            if targets.is_empty()
                || targets.iter().any(|t| !VALID_TARGETS.contains(&t.as_str()))
                || targets.windows(2).any(|p| p[0] == p[1])
            {
                return Err(ProviderError::Validation(
                    "Vercel record targets are unknown or invalid".into(),
                ));
            }
            let env_type = record
                .env_type
                .filter(|t| matches!(t.as_str(), "plain" | "encrypted" | "sensitive" | "secret"))
                .ok_or_else(|| {
                    ProviderError::Validation("Vercel record protection type is unknown".into())
                })?;
            relevant.push(ImpactRecord {
                id: record.id,
                target: targets,
                env_type,
            });
        }
        relevant.sort_by(|a, b| a.id.cmp(&b.id));
        // There are only three supported targets; more nonempty records for
        // one key must overlap, so reject before the pairwise check.
        if relevant.len() > VALID_TARGETS.len() {
            return Err(ProviderError::Validation(
                "Vercel records overlap in target scope".into(),
            ));
        }
        if relevant.windows(2).any(|pair| pair[0].id == pair[1].id) {
            return Err(ProviderError::Validation(
                "Duplicate Vercel record identifiers".into(),
            ));
        }
        // Multiple overlapping records are ambiguous even if one looks exact.
        for (i, a) in relevant.iter().enumerate() {
            for b in &relevant[i + 1..] {
                if a.target.iter().any(|t| b.target.contains(t)) {
                    return Err(ProviderError::Validation(
                        "Vercel records overlap in target scope".into(),
                    ));
                }
            }
        }
        let matching: Vec<_> = relevant.iter().filter(|r| r.target == requested).collect();
        let selected = match (matching.as_slice(), relevant.len()) {
            ([record], _) => Some(*record),
            ([], 0) => None,
            ([], 1) => relevant.first(),
            _ => {
                return Err(ProviderError::Validation(
                    "Vercel record selection is ambiguous".into(),
                ))
            }
        };
        let current_targets = selected.map(|r| r.target.clone()).unwrap_or_default();
        let action = match (delete, selected) {
            (true, None) => MutationAction::NotFound,
            (true, Some(_)) => MutationAction::Delete,
            (false, None) => MutationAction::Create,
            (false, Some(record)) if record.target == requested => MutationAction::Update,
            (false, Some(_)) => MutationAction::Retarget,
        };
        Ok(MutationPreview {
            instance_id: self.instance_id,
            api_base: self.api_base.clone(),
            key: key.to_string(),
            action,
            current_targets,
            requested_targets: requested,
            records: relevant,
        })
    }

    /// Apply a previously previewed write only after a separate affirmative
    /// confirmation. Retargeting requires an additional explicit confirmation.
    /// A fresh read must exactly match the preview before the request. This
    /// cannot eliminate changes made between that read and Vercel's mutation.
    pub async fn apply_previewed_write(
        &self,
        preview: MutationPreview,
        value: &str,
        confirmed: bool,
        confirm_retarget: bool,
    ) -> Result<WriteResult, ProviderError> {
        if !confirmed || (preview.action == MutationAction::Retarget && !confirm_retarget) {
            return Err(ProviderError::Validation(
                "Write or retarget confirmation is required".into(),
            ));
        }
        if !matches!(
            preview.action,
            MutationAction::Create | MutationAction::Update | MutationAction::Retarget
        ) {
            return Err(ProviderError::Validation("Preview is not a write".into()));
        }
        if super::is_unwritable_value(value) {
            return Err(ProviderError::Validation(
                "Empty or masked values cannot be written".into(),
            ));
        }
        let fresh = self.revalidate_preview(&preview, false).await?;
        let body_target = fresh
            .requested_targets
            .iter()
            .map(|t| Value::String(t.clone()))
            .collect::<Vec<_>>();
        let selected = fresh
            .records
            .iter()
            .find(|r| r.target == fresh.current_targets);
        let (method, path, body) = match selected {
            Some(record) => (
                reqwest::Method::PATCH,
                format!(
                    "/v9/projects/{}/env/{}{}",
                    Self::encode(&self.project_id),
                    Self::encode(&record.id),
                    self.team_query()
                ),
                json!({"value": value, "type": if matches!(record.env_type.as_str(), "sensitive" | "secret") { record.env_type.as_str() } else { "encrypted" }, "target": body_target}),
            ),
            None if fresh.action == MutationAction::Create => (
                reqwest::Method::POST,
                format!(
                    "/v10/projects/{}/env{}",
                    Self::encode(&self.project_id),
                    self.team_query()
                ),
                json!({"key": fresh.key, "value": value, "type": "encrypted", "target": body_target}),
            ),
            None => {
                return Err(ProviderError::Other(
                    "Previewed record could not be resolved".into(),
                ))
            }
        };
        let resp = self.send(method, &path, Some(body)).await?;
        if !resp.status().is_success() {
            return Err(self
                .error_from_response(resp, "write env var", Some(value))
                .await);
        }
        Ok(if fresh.action == MutationAction::Create {
            WriteResult::Created
        } else {
            WriteResult::Updated
        })
    }

    /// Apply a previewed deletion only if confirmed and every affected
    /// target is in the selected scope. Revalidate just before the request.
    pub async fn apply_previewed_delete(
        &self,
        preview: MutationPreview,
        confirmed: bool,
    ) -> Result<DeleteResult, ProviderError> {
        if !confirmed {
            return Err(ProviderError::Validation(
                "Delete confirmation is required".into(),
            ));
        }
        if !matches!(
            preview.action,
            MutationAction::Delete | MutationAction::NotFound
        ) {
            return Err(ProviderError::Validation(
                "Preview is not a deletion".into(),
            ));
        }
        if preview
            .current_targets
            .iter()
            .any(|t| !preview.requested_targets.contains(t))
        {
            return Err(ProviderError::Validation(
                "Deletion would affect targets outside the selected scope".into(),
            ));
        }
        let fresh = self.revalidate_preview(&preview, true).await?;
        if fresh.action == MutationAction::NotFound {
            return Ok(DeleteResult::NotFound);
        }
        let record = fresh
            .records
            .iter()
            .find(|r| r.target == fresh.current_targets)
            .ok_or_else(|| ProviderError::Other("Previewed record could not be resolved".into()))?;
        let path = format!(
            "/v9/projects/{}/env/{}{}",
            Self::encode(&self.project_id),
            Self::encode(&record.id),
            self.team_query()
        );
        let resp = self.send(reqwest::Method::DELETE, &path, None).await?;
        match resp.status().as_u16() {
            200 | 204 => Ok(DeleteResult::Deleted),
            404 => Err(ProviderError::Other(
                "Vercel record changed before deletion".into(),
            )),
            _ => Err(self.error_from_response(resp, "delete env var", None).await),
        }
    }

    async fn revalidate_preview(
        &self,
        preview: &MutationPreview,
        delete: bool,
    ) -> Result<MutationPreview, ProviderError> {
        if preview.instance_id != self.instance_id || preview.api_base != self.api_base {
            return Err(ProviderError::Validation(
                "Preview belongs to a different Vercel provider".into(),
            ));
        }
        let fresh = self.preview_mutation(&preview.key, delete).await?;
        if preview.action != fresh.action
            || preview.current_targets != fresh.current_targets
            || preview.requested_targets != fresh.requested_targets
            || preview.records != fresh.records
        {
            return Err(ProviderError::Validation(
                "Vercel metadata changed since preview; preview again".into(),
            ));
        }
        Ok(fresh)
    }

    /// The one-record-per-key rule (D3): exact target-set match wins; a
    /// lone record with the key is taken (and retargeted on write); several
    /// competitors with no exact match are an error naming the `env_id`s.
    /// Branch-scoped records are never candidates (F5).
    fn resolve(records: &[EnvRecord], key: &str, target: &[String]) -> Resolved {
        let candidates: Vec<&EnvRecord> = records
            .iter()
            .filter(|r| r.key == key && r.git_branch.is_none())
            .collect();
        if candidates.is_empty() {
            return Resolved::None;
        }
        let same_set = |a: &[String], b: &[String]| {
            let mut x = a.to_vec();
            let mut y = b.to_vec();
            x.sort();
            y.sort();
            x == y
        };
        let exact: Vec<&&EnvRecord> = candidates
            .iter()
            .filter(|r| same_set(&r.target, target))
            .collect();
        if exact.len() == 1 {
            return Resolved::One(EnvRecord {
                id: exact[0].id.clone(),
                key: exact[0].key.clone(),
                value: exact[0].value.clone(),
                env_type: exact[0].env_type.clone(),
                target: exact[0].target.clone(),
                git_branch: exact[0].git_branch.clone(),
            });
        }
        if exact.is_empty() && candidates.len() == 1 {
            return Resolved::One(EnvRecord {
                id: candidates[0].id.clone(),
                key: candidates[0].key.clone(),
                value: candidates[0].value.clone(),
                env_type: candidates[0].env_type.clone(),
                target: candidates[0].target.clone(),
                git_branch: candidates[0].git_branch.clone(),
            });
        }
        Resolved::Ambiguous(
            candidates
                .iter()
                .map(|r| (r.id.clone(), r.target.clone()))
                .collect(),
        )
    }

    fn ambiguous_error(key: &str, pairs: &[(String, Vec<String>)]) -> ProviderError {
        let detail = pairs
            .iter()
            .map(|(id, t)| format!("id '{id}' (target: {})", t.join("+")))
            .collect::<Vec<_>>()
            .join(", ");
        ProviderError::Validation(format!(
            "several Vercel env records share the key '{key}' with no record matching the \
             configured targets exactly ({detail}). SecretWeaver manages one record per key — \
             align the records' targets, or delete the extras in the Vercel dashboard."
        ))
    }

    /// Fetch the value of one record: what the list already carried, else
    /// one decrypting read. `None` means the API withheld the value.
    async fn decrypt_value(&self, record: &EnvRecord) -> Result<Option<String>, ProviderError> {
        // The list carries each record's STORED form: the plaintext for a
        // `plain` value, but Vercel's undecrypted envelope for `encrypted`
        // and an empty string for `sensitive`. Only a `plain` value is a
        // value as carried — any other record must come from the
        // decrypting read, or it is not a value.
        if record.env_type.as_deref() == Some("plain") {
            return Ok(record.value.clone());
        }
        let path = format!(
            "/v9/projects/{}/env/{}?decrypt=true{}",
            Self::encode(&self.project_id),
            Self::encode(&record.id),
            match &self.team_id {
                Some(t) => format!("&teamId={}", Self::encode(t)),
                None => String::new(),
            }
        );
        let resp = self.send(reqwest::Method::GET, &path, None).await?;
        match resp.status().as_u16() {
            200 => {
                let body: Value = resp.json().await.unwrap_or(Value::Null);
                Ok(body.get("value").and_then(|v| v.as_str()).map(String::from))
            }
            // A 404 here is ambiguous (F2): the record may have vanished,
            // or Vercel refuses to decrypt it. Re-listing decides — still
            // listed means the value is withheld; gone means the record
            // disappeared mid-read and the caller must see the race.
            404 => {
                let now = self.list_envs().await?;
                if now.iter().any(|r| r.id == record.id) {
                    Ok(None)
                } else {
                    Err(ProviderError::NotFound(format!(
                        "the environment record for key '{}' (id {}) disappeared between the \
                         list and the value read; retry the command.",
                        record.key, record.id
                    )))
                }
            }
            _ => Err(self.error_from_response(resp, "read env var", None).await),
        }
    }

    fn secret_value(&self, record: &EnvRecord, value: Option<String>) -> SecretValue {
        let mut metadata = HashMap::new();
        metadata.insert("vercel_id".to_string(), record.id.clone());
        if let Some(t) = &record.env_type {
            metadata.insert("type".to_string(), t.clone());
        }
        metadata.insert("target".to_string(), record.target.join(","));
        // The frozen invariant at the read boundary: mask text is never a
        // value anywhere; an empty read-back is not a value where a value is
        // being protected (anything but `plain` — an empty plaintext value
        // is legitimately empty, the L2 symmetry); and an undecrypted
        // envelope is not a value — it is the stored form, not what it
        // stores (LIVE run 5 wrote a 996-char envelope over a real value).
        let value = value.filter(|v| {
            if super::is_mask_placeholder(v) {
                false
            } else if v.trim().is_empty() {
                record.env_type.as_deref() == Some("plain")
            } else {
                !(record.env_type.as_deref() == Some("encrypted") && is_undecrypted_envelope(v))
            }
        });
        match value {
            Some(v) => SecretValue {
                key: record.key.clone(),
                value: v,
                metadata,
            },
            None => {
                metadata.insert("masked".to_string(), "true".to_string());
                metadata.insert("write_only".to_string(), "true".to_string());
                SecretValue {
                    key: record.key.clone(),
                    value: MASKED.to_string(),
                    metadata,
                }
            }
        }
    }
}

/// Vercel's stored form for an `encrypted` value is a base64 JSON envelope
/// (`{"v":…,"c":…,"k":[…]}`). A decrypting read is supposed to unwrap it;
/// when one hands the envelope back (a token without decrypt scope, or the
/// list's carried form), the value was not returned decrypted — and the
/// stored form is not a value: it is not what it stores.
fn is_undecrypted_envelope(value: &str) -> bool {
    use base64::Engine as _;
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(value.trim()) else {
        return false;
    };
    serde_json::from_slice::<Value>(&decoded).is_ok_and(|json| {
        json.get("v").is_some() && json.get("c").is_some() && json.get("k").is_some()
    })
}

#[async_trait]
impl SecretProvider for VercelProvider {
    fn name(&self) -> &str {
        "vercel"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        let path = format!(
            "/v9/projects/{}{}",
            Self::encode(&self.project_id),
            self.team_query()
        );
        let resp = self.send(reqwest::Method::GET, &path, None).await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(self.error_from_response(resp, "health check", None).await)
        }
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let records = self.list_envs().await?;
        match Self::resolve(&records, key, &self.target) {
            Resolved::None => Ok(None),
            Resolved::Ambiguous(pairs) => Err(Self::ambiguous_error(key, &pairs)),
            Resolved::One(record) => {
                let value = self.decrypt_value(&record).await?;
                Ok(Some(self.secret_value(&record, value)))
            }
        }
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        // TODO: one decrypting read per record (N+1). Correct per D1; a
        // project with 100+ variables makes 100+ sequential requests.
        // Batch/parallelize if that ever matters in practice.
        let records = self.list_envs().await?;
        let mut out = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for record in &records {
            if seen.contains(&record.key) {
                continue;
            }
            seen.push(record.key.clone());
            match Self::resolve(&records, &record.key, &self.target) {
                Resolved::One(r) => {
                    let value = self.decrypt_value(&r).await?;
                    out.push(self.secret_value(&r, value));
                }
                // Batch reads never guess: a contested key degrades to a
                // masked placeholder so list/diff show it without a value.
                Resolved::Ambiguous(pairs) => {
                    let mut metadata = HashMap::new();
                    metadata.insert("masked".to_string(), "true".to_string());
                    metadata.insert("write_only".to_string(), "true".to_string());
                    metadata.insert("ambiguous".to_string(), "true".to_string());
                    let detail = pairs
                        .iter()
                        .map(|(id, t)| format!("{id}:{}", t.join("+")))
                        .collect::<Vec<_>>()
                        .join(",");
                    metadata.insert("vercel_ids".to_string(), detail);
                    out.push(SecretValue {
                        key: record.key.clone(),
                        value: MASKED.to_string(),
                        metadata,
                    });
                }
                Resolved::None => {}
            }
        }
        Ok(out)
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let records = self.list_envs().await?;
        let body_target = self
            .target
            .iter()
            .map(|t| Value::String(t.clone()))
            .collect::<Vec<_>>();
        match Self::resolve(&records, key, &self.target) {
            Resolved::Ambiguous(pairs) => Err(Self::ambiguous_error(key, &pairs)),
            // Edit-only upsert: PATCH the record. Deleting first is
            // forbidden (issue AC) — a window where the variable is gone
            // would break running deployments.
            Resolved::One(record) => {
                let path = format!(
                    "/v9/projects/{}/env/{}{}",
                    Self::encode(&self.project_id),
                    Self::encode(&record.id),
                    self.team_query()
                );
                // Preserve a stricter existing type: `sensitive`/`secret`
                // records keep the write-only protection the operator chose
                // (an update must not downgrade them to `encrypted`). New
                // records and anything else are `encrypted` (D2).
                let keep_strict = matches!(
                    record.env_type.as_deref(),
                    Some("sensitive") | Some("secret")
                );
                let body = json!({
                    "value": value,
                    "type": if keep_strict { record.env_type.clone().unwrap_or_default() } else { "encrypted".to_string() },
                    "target": body_target,
                });
                let resp = self.send(reqwest::Method::PATCH, &path, Some(body)).await?;
                if resp.status().is_success() {
                    Ok(WriteResult::Updated)
                } else {
                    Err(self
                        .error_from_response(resp, "update env var", Some(value))
                        .await)
                }
            }
            Resolved::None => {
                let path = format!(
                    "/v10/projects/{}/env{}",
                    Self::encode(&self.project_id),
                    self.team_query()
                );
                let body = json!({
                    "key": key,
                    "value": value,
                    "type": "encrypted",
                    "target": body_target,
                });
                let resp = self.send(reqwest::Method::POST, &path, Some(body)).await?;
                if resp.status().is_success() {
                    Ok(WriteResult::Created)
                } else {
                    Err(self
                        .error_from_response(resp, "create env var", Some(value))
                        .await)
                }
            }
        }
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let records = self.list_envs().await?;
        match Self::resolve(&records, key, &self.target) {
            Resolved::None => Ok(DeleteResult::NotFound),
            Resolved::Ambiguous(pairs) => Err(Self::ambiguous_error(key, &pairs)),
            Resolved::One(record) => {
                let path = format!(
                    "/v9/projects/{}/env/{}{}",
                    Self::encode(&self.project_id),
                    Self::encode(&record.id),
                    self.team_query()
                );
                let resp = self.send(reqwest::Method::DELETE, &path, None).await?;
                match resp.status().as_u16() {
                    200 | 204 => Ok(DeleteResult::Deleted),
                    404 => Ok(DeleteResult::NotFound),
                    _ => Err(self.error_from_response(resp, "delete env var", None).await),
                }
            }
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        let records = self.list_envs().await?;
        match Self::resolve(&records, key, &self.target) {
            Resolved::None => Ok(false),
            // Never guess (F3): a contested key is an error here exactly as
            // in get/set/delete.
            Resolved::Ambiguous(pairs) => Err(Self::ambiguous_error(key, &pairs)),
            Resolved::One(_) => Ok(true),
        }
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        let records = self.list_envs().await?;
        // Branch-scoped records are out of scope and never managed (F5):
        // skipping them keeps `list` consistent with `exists`/`validate`.
        let mut keys: Vec<String> = records
            .into_iter()
            .filter(|r| r.git_branch.is_none())
            .map(|r| r.key)
            .collect();
        keys.sort();
        keys.dedup();
        Ok(keys)
    }

    async fn discover_names(&self, scope: &str) -> Result<Vec<String>, ProviderError> {
        if !self.target.iter().any(|target| target == scope) {
            return Err(ProviderError::Validation("Invalid discovery scope".into()));
        }
        let records = self.list_envs().await?;
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for record in records {
            if !ids.insert(record.id) {
                return Err(ProviderError::Validation(
                    "Duplicate discovery record".into(),
                ));
            }
            if record.git_branch.is_some() {
                continue;
            }
            let distinct_targets: std::collections::HashSet<_> = record.target.iter().collect();
            if record.target.is_empty()
                || distinct_targets.len() != record.target.len()
                || record
                    .target
                    .iter()
                    .any(|t| !VALID_TARGETS.contains(&t.as_str()))
            {
                return Err(ProviderError::Validation("Unknown discovery target".into()));
            }
            if record.target.iter().any(|target| target == scope)
                && (!super::valid_discovery_name(&record.key) || !names.insert(record.key))
            {
                return Err(ProviderError::Validation(
                    "Invalid or duplicate discovery name".into(),
                ));
            }
        }
        let mut names: Vec<_> = names.into_iter().collect();
        names.sort();
        Ok(names)
    }

    async fn inspect_presence(&self, key: &str) -> Result<Vec<ScopedPresence>, ProviderError> {
        let records = self.list_envs().await?;
        let relevant: Vec<_> = records
            .iter()
            .filter(|r| r.key == key && r.git_branch.is_none())
            .collect();
        let unknown_target = relevant.iter().any(|r| {
            r.target.is_empty()
                || r.target
                    .iter()
                    .any(|t| !VALID_TARGETS.contains(&t.as_str()))
        });
        Ok(self
            .target
            .iter()
            .map(|target| {
                let count = relevant
                    .iter()
                    .filter(|r| r.target.contains(target))
                    .count();
                ScopedPresence {
                    scope: target.clone(),
                    presence: if unknown_target || count > 1 {
                        Presence::Unknown
                    } else if count == 1 {
                        Presence::Present
                    } else {
                        Presence::Missing
                    },
                    value_status: "not compared; Vercel may withhold values",
                }
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::conformance::run_suite;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use wiremock::matchers::{any, method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    static VAR_COUNTER: AtomicU64 = AtomicU64::new(0);

    /// Unique env-var name per test so parallel tests never race on the
    /// process environment.
    fn set_token() -> String {
        let var = format!(
            "VERCEL_TOKEN_TEST_{}_{}",
            std::process::id(),
            VAR_COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        std::env::set_var(&var, "test-token");
        var
    }

    fn provider(server: &MockServer) -> VercelProvider {
        provider_with(server, None, vec![])
    }

    fn provider_with(
        server: &MockServer,
        team_id: Option<&str>,
        target: Vec<&str>,
    ) -> VercelProvider {
        let var = set_token();
        VercelProvider::new(
            "prj_test",
            team_id.map(String::from),
            target.into_iter().map(String::from).collect(),
            &var,
        )
        .unwrap()
        .with_api_base(&server.uri())
    }

    fn record(id: &str, key: &str, value: Option<&str>, env_type: &str, target: &[&str]) -> Value {
        json!({
            "id": id,
            "key": key,
            "value": value,
            "type": env_type,
            "target": target,
        })
    }

    fn env_list(records: Vec<Value>) -> Value {
        json!({ "envs": records })
    }

    #[tokio::test]
    async fn mask_text_returned_by_the_api_is_withheld_not_a_value() {
        // Live finding (Vercel live checks): the API can return the
        // literal mask string in `value` — Vercel's value-masking —
        // instead of null. Mask text is never a value anywhere (the
        // frozen invariant): such a record is exactly as write-only as a
        // null-valued one.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![json!({
                    "id": "e1", "key": "KEY", "value": null, "type": "sensitive",
                    "target": ["production"],
                })])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "e1", "key": "KEY", "value": "****", "type": "sensitive",
                "target": ["production"],
            })))
            .mount(&server)
            .await;
        let p = provider(&server);
        let s = p.get("KEY").await.unwrap().unwrap();
        assert_eq!(s.value, MASKED);
        assert_eq!(
            s.metadata.get("write_only").map(String::as_str),
            Some("true"),
            "mask text treated as a value"
        );
    }

    #[tokio::test]
    async fn mask_text_carried_by_the_list_is_withheld_too() {
        // The same invariant for a value the list already carried (the
        // decrypting read is skipped for those).
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e1",
                    "KEY",
                    Some("****"),
                    "plain",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        let p = provider(&server);
        let all = p.get_all().await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            all[0].metadata.get("write_only").map(String::as_str),
            Some("true"),
            "mask text treated as a value"
        );
    }

    /// Vercel's stored form for an `encrypted` value: a base64 JSON envelope.
    fn stored_envelope() -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .encode(r#"{"v":"v2","c":"Y2lwaGVydGV4dA","k":[184,1,2,3]}"#)
    }

    #[tokio::test]
    async fn an_empty_read_back_on_a_protected_record_is_withheld_not_a_value() {
        // LIVE finding (2026-11-18, probe experiment): the list carries `""`
        // as the stored form of a `sensitive` value and the decrypting read
        // answers null. An empty read-back is not a value where a value is
        // being protected — writing it would erase a real local value.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e1",
                    "SWLIVE_S",
                    Some(""),
                    "sensitive",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e1",
                "SWLIVE_S",
                None,
                "sensitive",
                &["production"],
            )))
            .mount(&server)
            .await;
        let p = provider(&server);
        let s = p.get("SWLIVE_S").await.unwrap().unwrap();
        assert_eq!(s.value, MASKED);
        assert_eq!(
            s.metadata.get("write_only").map(String::as_str),
            Some("true"),
            "empty read-back treated as a value"
        );
        let all = p.get_all().await.unwrap();
        assert_eq!(all[0].value, MASKED);
    }

    #[tokio::test]
    async fn an_empty_plain_value_is_still_a_value() {
        // The other half of the frozen invariant (L2 symmetry): nothing is
        // protected for a `plain` record, so an empty plaintext value stays
        // a real value.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e1",
                    "SWLIVE_P",
                    Some(""),
                    "plain",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        let p = provider(&server);
        let s = p.get("SWLIVE_P").await.unwrap().unwrap();
        assert_eq!(s.value, "");
        assert!(!s.metadata.contains_key("write_only"));
    }

    #[tokio::test]
    async fn an_undecrypted_envelope_is_withheld_not_a_value() {
        // LIVE finding (2026-11-18, probe experiment): the list carries
        // Vercel's stored envelope (`{"v":…,"c":…,"k":[…]}`, base64) for an
        // `encrypted` value, and a read that cannot decrypt hands the
        // envelope back. The stored form is not a value — it is not what it
        // stores (run 5 wrote a 996-char envelope over a real local value).
        let server = MockServer::start().await;
        let envelope = stored_envelope();
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e1",
                    "SWLIVE_R",
                    Some(&envelope),
                    "encrypted",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e1",
                "SWLIVE_R",
                Some(&envelope),
                "encrypted",
                &["production"],
            )))
            .mount(&server)
            .await;
        let p = provider(&server);
        let s = p.get("SWLIVE_R").await.unwrap().unwrap();
        assert_eq!(s.value, MASKED);
        assert_eq!(
            s.metadata.get("write_only").map(String::as_str),
            Some("true"),
            "undecrypted envelope treated as a value"
        );
        let all = p.get_all().await.unwrap();
        assert_eq!(all[0].value, MASKED);
    }

    #[tokio::test]
    async fn a_decrypting_read_recovers_the_encrypted_value() {
        // The stored form carried by the list must not shadow the decrypting
        // read: when the read returns the decrypted value, that value — not
        // the list's envelope — is the secret.
        let server = MockServer::start().await;
        let envelope = stored_envelope();
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e1",
                    "SWLIVE_R",
                    Some(&envelope),
                    "encrypted",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e1",
                "SWLIVE_R",
                Some("readable-5b"),
                "encrypted",
                &["production"],
            )))
            .mount(&server)
            .await;
        let p = provider(&server);
        let s = p.get("SWLIVE_R").await.unwrap().unwrap();
        assert_eq!(s.value, "readable-5b");
        assert!(
            !s.metadata.contains_key("write_only"),
            "decrypted value withheld"
        );
    }

    #[tokio::test]
    async fn push_creates_encrypted_for_configured_targets() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(env_list(vec![])))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "e1",
                "K",
                Some("v"),
                "encrypted",
                &["production", "preview", "development"],
            )))
            .expect(1)
            .mount(&server)
            .await;

        let p = provider(&server);
        let result = p.set("K", "v").await.unwrap();
        assert!(matches!(result, WriteResult::Created), "{result:?}");

        let requests = server.received_requests().await.unwrap();
        let post = requests
            .iter()
            .find(|r| r.method == "POST")
            .expect("one POST");
        let body: Value = serde_json::from_slice(&post.body).unwrap();
        assert_eq!(body["key"], "K");
        assert_eq!(body["value"], "v");
        assert_eq!(body["type"], "encrypted");
        assert_eq!(
            body["target"],
            json!(["production", "preview", "development"])
        );
    }

    #[tokio::test]
    async fn push_updates_by_edit_never_deletes() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e7",
                    "K",
                    None,
                    "encrypted",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/v9/projects/prj_test/env/e7"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e7",
                "K",
                Some("v2"),
                "encrypted",
                &["production"],
            )))
            .expect(1)
            .mount(&server)
            .await;
        // The AC regression: a DELETE during set fails the test.
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .expect(0)
            .mount(&server)
            .await;

        let p = provider_with(&server, None, vec!["production"]);
        let result = p.set("K", "v2").await.unwrap();
        assert!(matches!(result, WriteResult::Updated), "{result:?}");

        let requests = server.received_requests().await.unwrap();
        let patch = requests
            .iter()
            .find(|r| r.method == "PATCH")
            .expect("one PATCH");
        let body: Value = serde_json::from_slice(&patch.body).unwrap();
        assert_eq!(body["value"], "v2");
        assert_eq!(body["type"], "encrypted");
        assert_eq!(body["target"], json!(["production"]));
    }

    #[tokio::test]
    async fn updating_a_sensitive_record_keeps_it_sensitive() {
        // F4: an update must not downgrade a `sensitive` record to
        // `encrypted` — that would strip the write-only protection and
        // make the value readable (and then writable to disk by `pull`).
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e7",
                    "DB_PASS",
                    None,
                    "sensitive",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/v9/projects/prj_test/env/e7"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e7",
                "DB_PASS",
                None,
                "sensitive",
                &["production"],
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .expect(0)
            .mount(&server)
            .await;

        let p = provider_with(&server, None, vec!["production"]);
        let result = p.set("DB_PASS", "rotated").await.unwrap();
        assert!(matches!(result, WriteResult::Updated), "{result:?}");

        let requests = server.received_requests().await.unwrap();
        let patch = requests
            .iter()
            .find(|r| r.method == "PATCH")
            .expect("one PATCH");
        let body: Value = serde_json::from_slice(&patch.body).unwrap();
        assert_eq!(body["value"], "rotated");
        assert_eq!(body["type"], "sensitive", "type must not be downgraded");
    }

    #[tokio::test]
    async fn delete_removes_and_reports_not_found() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e9",
                    "K",
                    None,
                    "encrypted",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/v9/projects/prj_test/env/e9"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;

        let p = provider_with(&server, None, vec!["production"]);
        assert!(matches!(
            p.delete("K").await.unwrap(),
            DeleteResult::Deleted
        ));
        assert!(matches!(
            p.delete("ABSENT").await.unwrap(),
            DeleteResult::NotFound
        ));
    }

    #[tokio::test]
    async fn list_returns_names_only() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(env_list(vec![
                record("e1", "B_KEY", Some("secret-b"), "plain", &["production"]),
                record("e2", "A_KEY", None, "encrypted", &["production"]),
            ])))
            .mount(&server)
            .await;

        let p = provider(&server);
        let keys = p.list_keys().await.unwrap();
        assert_eq!(keys, vec!["A_KEY".to_string(), "B_KEY".to_string()]);
    }

    #[tokio::test]
    async fn team_scoping_sends_team_id() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(env_list(vec![])))
            .mount(&server)
            .await;

        let p = provider_with(&server, Some("team_1"), vec![]);
        p.health_check().await.unwrap();
        p.list_keys().await.unwrap();

        let requests = server.received_requests().await.unwrap();
        assert!(!requests.is_empty());
        for r in &requests {
            let q = r.url.query().unwrap_or_default();
            assert!(q.contains("teamId=team_1"), "missing teamId in {q:?}");
        }
    }

    #[tokio::test]
    async fn auth_failure_is_actionable() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test"))
            .respond_with(ResponseTemplate::new(401).set_body_json(
                json!({"error": {"code": "unauthorized", "message": "Not authorized"}}),
            ))
            .mount(&server)
            .await;

        let p = provider(&server);
        let err = p.health_check().await.unwrap_err().to_string();
        assert!(err.contains("HTTP 401"), "{err}");
        // Actionable: names the token's environment variable.
        assert!(err.contains("VERCEL_TOKEN_TEST_"), "{err}");
        assert!(!err.contains("test-token"), "token leaked: {err}");
    }

    #[tokio::test]
    async fn errors_include_the_vercel_request_id() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test"))
            .respond_with(
                ResponseTemplate::new(404)
                    .insert_header("x-vercel-id", "req_abc123")
                    .set_body_json(
                        json!({"error": {"code": "not_found", "message": "Project not found"}}),
                    ),
            )
            .mount(&server)
            .await;

        let p = provider(&server);
        let err = p.health_check().await.unwrap_err().to_string();
        assert!(err.contains("req_abc123"), "{err}");
        assert!(err.contains("request id"), "{err}");
        assert!(err.contains("HTTP 404"), "{err}");
        assert!(err.contains("prj_test"), "{err}");
        // SW-10: the structured remote message is never displayed.
        assert!(
            !err.contains("Project not found"),
            "remote message leaked: {err}"
        );
    }

    /// SW-10 wiring for this provider: `x-vercel-id` is response-controlled
    /// data, so a value reflected in it (here the just-submitted secret) must
    /// be redacted, filtered and bounded before display.
    #[tokio::test]
    async fn vercel_request_id_is_redacted_filtered_and_bounded() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e1",
                    "S",
                    Some("plain"),
                    "plain",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/v9/projects/prj_test/env/e1"))
            .respond_with(
                ResponseTemplate::new(500)
                    .insert_header(
                        "x-vercel-id",
                        format!("{}SEKRIT_VALUE{}", "x".repeat(40), "y".repeat(300)),
                    )
                    .set_body_json(json!({"error": {"message": "SENTINEL_MSG"}})),
            )
            .mount(&server)
            .await;

        let p = provider(&server);
        let err = p.set("S", "SEKRIT_VALUE").await.unwrap_err().to_string();
        assert!(
            !err.contains("SEKRIT_VALUE"),
            "submitted value leaked: {err}"
        );
        assert!(
            !err.contains("SENTINEL_MSG"),
            "remote message leaked: {err}"
        );
        assert!(err.contains("HTTP 500"), "{err}");
        let id = err.split("(request id ").nth(1).unwrap_or_default();
        let id = id.split(')').next().unwrap_or_default();
        assert!(id.len() <= 64, "request id not bounded: {id:?}");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '?')),
            "unfiltered chars: {id:?}"
        );
    }

    #[tokio::test]
    async fn undecryptable_values_are_masked() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e5",
                    "S",
                    None,
                    "sensitive",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e5"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e5",
                "S",
                None,
                "sensitive",
                &["production"],
            )))
            .mount(&server)
            .await;

        let p = provider(&server);
        let sv = p.get("S").await.unwrap().unwrap();
        assert_eq!(sv.value, MASKED);
        assert_eq!(sv.metadata.get("masked").map(String::as_str), Some("true"));
        assert_eq!(
            sv.metadata.get("write_only").map(String::as_str),
            Some("true")
        );
    }

    #[tokio::test]
    async fn decrypted_values_are_readable() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(env_list(vec![
                record("e1", "PLAIN_K", Some("from-list"), "plain", &["production"]),
                record("e2", "ENC_K", None, "encrypted", &["production"]),
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "e2",
                "ENC_K",
                Some("from-decrypt"),
                "encrypted",
                &["production"],
            )))
            .mount(&server)
            .await;

        let p = provider(&server);
        let plain = p.get("PLAIN_K").await.unwrap().unwrap();
        assert_eq!(plain.value, "from-list");
        assert!(!plain.metadata.contains_key("write_only"));

        let enc = p.get("ENC_K").await.unwrap().unwrap();
        assert_eq!(enc.value, "from-decrypt");
    }

    #[tokio::test]
    async fn ambiguous_key_is_an_error() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(env_list(vec![
                record("e1", "K", None, "encrypted", &["production"]),
                record("e2", "K", None, "encrypted", &["preview"]),
            ])))
            .mount(&server)
            .await;

        let p = provider_with(&server, None, vec!["development"]);
        let err = p.set("K", "v").await.unwrap_err().to_string();
        assert!(err.contains("e1") && err.contains("e2"), "{err}");
        assert!(err.contains("share the key 'K'"), "{err}");
        assert!(p.get("K").await.is_err());
        assert!(p.delete("K").await.is_err());
    }

    #[tokio::test]
    async fn truncated_list_fails_loud() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"envs": [], "has_next_page": true})),
            )
            .mount(&server)
            .await;

        let p = provider(&server);
        let err = p.list_keys().await.unwrap_err().to_string();
        assert!(err.contains("truncated"), "{err}");
        assert!(p.get_all().await.is_err());
    }

    #[tokio::test]
    async fn a_pagination_cursor_counts_as_truncation() {
        // F6: Vercel flags a partial page with a non-null `pagination.next`.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "envs": [record("e1", "K", None, "encrypted", &["production"])],
                "pagination": {"count": 30, "next": 1732148489672i64},
            })))
            .mount(&server)
            .await;

        let p = provider(&server);
        let err = p.list_keys().await.unwrap_err().to_string();
        assert!(err.contains("truncated"), "{err}");
    }

    #[tokio::test]
    async fn a_branch_scoped_record_is_never_retargeted() {
        // F5: a `gitBranch`-scoped preview record is out of scope; `set`
        // must create a project-wide record instead of retargeting it.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![json!({
                    "id": "b1",
                    "key": "FEATURE_FLAG",
                    "value": null,
                    "type": "encrypted",
                    "target": ["preview"],
                    "gitBranch": "feat/x",
                })])),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "e1",
                "FEATURE_FLAG",
                Some("v"),
                "encrypted",
                &["production", "preview", "development"],
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .expect(0)
            .mount(&server)
            .await;

        let p = provider(&server);
        let result = p.set("FEATURE_FLAG", "v").await.unwrap();
        assert!(matches!(result, WriteResult::Created), "{result:?}");
        // Branch-scoped records are invisible to list_keys too.
        assert!(p.list_keys().await.unwrap().is_empty());

        let requests = server.received_requests().await.unwrap();
        let post = requests
            .iter()
            .find(|r| r.method == "POST")
            .expect("one POST");
        let body: Value = serde_json::from_slice(&post.body).unwrap();
        assert_eq!(
            body["target"],
            json!(["production", "preview", "development"])
        );
    }

    #[tokio::test]
    async fn exists_reports_ambiguity_instead_of_present() {
        // F3: never guess — a contested key errors in `exists` exactly as
        // in get/set/delete.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(env_list(vec![
                record("e1", "K", None, "encrypted", &["production"]),
                record("e2", "K", None, "encrypted", &["preview"]),
            ])))
            .mount(&server)
            .await;

        let p = provider_with(&server, None, vec!["development"]);
        let err = p.exists("K").await.unwrap_err().to_string();
        assert!(err.contains("share the key 'K'"), "{err}");
    }

    #[tokio::test]
    async fn team_id_is_percent_encoded() {
        // F7: a team_id with query syntax must not add parameters.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server)
            .await;

        let p = provider_with(&server, Some("team_1&target=production"), vec![]);
        p.health_check().await.unwrap();
        let requests = server.received_requests().await.unwrap();
        let q = requests[0].url.query().unwrap_or_default();
        assert_eq!(q, "teamId=team_1%26target%3Dproduction", "{q:?}");
    }

    /// List responder that returns one body on the first call and an empty
    /// list afterwards (F2's race tests).
    struct OnceThenEmpty {
        first: Value,
        calls: AtomicU64,
    }
    impl Respond for OnceThenEmpty {
        fn respond(&self, _request: &Request) -> ResponseTemplate {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(200).set_body_json(self.first.clone())
            } else {
                ResponseTemplate::new(200).set_body_json(env_list(vec![]))
            }
        }
    }

    #[tokio::test]
    async fn a_still_listed_record_that_404s_on_read_is_masked() {
        // F2: a 404 on the decrypting read is not "absent" — Vercel also
        // 404s records it will not decrypt. Still listed ⇒ withheld.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(env_list(vec![record(
                    "e5",
                    "S",
                    None,
                    "sensitive",
                    &["production"],
                )])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e5"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let p = provider(&server);
        let sv = p.get("S").await.unwrap().unwrap();
        assert_eq!(sv.value, MASKED);
        assert_eq!(
            sv.metadata.get("write_only").map(String::as_str),
            Some("true")
        );
    }

    #[tokio::test]
    async fn a_vanished_record_is_an_error_not_a_mask() {
        // F2: the opposite race — the record is gone on re-list — must
        // surface as the race it is, not a fabricated answer.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(OnceThenEmpty {
                first: env_list(vec![record("e6", "K", None, "encrypted", &["production"])]),
                calls: AtomicU64::new(0),
            })
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v9/projects/prj_test/env/e6"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let p = provider(&server);
        let err = p.get("K").await.unwrap_err().to_string();
        assert!(
            err.contains("disappeared between the list and the value read"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn missing_token_names_the_variable() {
        let err =
            match VercelProvider::new("prj_test", None, vec![], "VERCEL_TOKEN_TEST_missing_zzz") {
                Err(e) => e.to_string(),
                Ok(_) => panic!("construction must fail without a token"),
            };
        assert!(err.contains("VERCEL_TOKEN_TEST_missing_zzz"), "{err}");
        assert!(err.contains("is not set"), "{err}");
    }

    #[tokio::test]
    async fn invalid_target_is_rejected() {
        let var = set_token();
        let err = match VercelProvider::new("prj_test", None, vec!["staging".to_string()], &var) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("construction must fail on an unknown target"),
        };
        assert!(err.contains("unknown target 'staging'"), "{err}");
    }

    // ── Conformance against a stateful mock ─────────────────────────────
    //
    // The suite drives create/update/read/list/delete end to end; the
    // responder below keeps an in-memory record store so set/get round
    // trips work exactly like the API would (list returns values withheld
    // for `encrypted` records; the decrypting read returns them).

    #[derive(Default)]
    struct EnvStore {
        records: Mutex<HashMap<String, StoredRecord>>, // key -> record
        next_id: AtomicU64,
    }

    struct StoredRecord {
        id: String,
        value: String,
        target: Vec<String>,
        env_type: String,
    }

    struct EnvStoreResponder(Arc<EnvStore>);

    impl Respond for EnvStoreResponder {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            let store = &self.0;
            let path = request.url.path().to_string();
            let method = request.method.as_str();
            let json_record =
                |id: &str, key: &str, value: Option<&str>, t: &str, target: &[String]| {
                    ResponseTemplate::new(200).set_body_json(json!({
                        "id": id,
                        "key": key,
                        "value": value,
                        "type": t,
                        "target": target,
                    }))
                };
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);

            if path == "/v9/projects/prj_test" && method == "GET" {
                return ResponseTemplate::new(200).set_body_json(json!({}));
            }
            if path == "/v10/projects/prj_test/env" {
                let mut records = store.records.lock().unwrap();
                match method {
                    "GET" => {
                        let envs: Vec<Value> = records
                            .iter()
                            .map(|(key, rec)| {
                                json!({
                                    "id": rec.id,
                                    "key": key,
                                    "value": Value::Null, // encrypted: withheld on list
                                    "type": rec.env_type,
                                    "target": rec.target,
                                })
                            })
                            .collect();
                        return ResponseTemplate::new(200).set_body_json(json!({ "envs": envs }));
                    }
                    "POST" => {
                        let key = body["key"].as_str().unwrap_or_default().to_string();
                        let value = body["value"].as_str().unwrap_or_default().to_string();
                        let target: Vec<String> = body["target"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|t| t.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let t = body["type"].as_str().unwrap_or("encrypted").to_string();
                        let id = format!("e{}", store.next_id.fetch_add(1, Ordering::SeqCst));
                        records.insert(
                            key.clone(),
                            StoredRecord {
                                id: id.clone(),
                                value: value.clone(),
                                target: target.clone(),
                                env_type: t.clone(),
                            },
                        );
                        return json_record(&id, &key, Some(value.as_str()), &t, &target);
                    }
                    _ => {}
                }
            }
            if let Some(rest) = path.strip_prefix("/v9/projects/prj_test/env/") {
                let mut records = store.records.lock().unwrap();
                if method == "DELETE" {
                    let existed = records.values().any(|rec| rec.id == rest);
                    if !existed {
                        return ResponseTemplate::new(404);
                    }
                    records.retain(|_, rec| rec.id != rest);
                    return ResponseTemplate::new(204);
                }
                let entry = records.iter_mut().find(|(_, rec)| rec.id == rest);
                match method {
                    "GET" => {
                        return match entry {
                            Some((key, rec)) => json_record(
                                &rec.id,
                                key,
                                Some(rec.value.as_str()),
                                &rec.env_type,
                                &rec.target,
                            ),
                            None => ResponseTemplate::new(404),
                        };
                    }
                    "PATCH" => {
                        return match entry {
                            Some((key, rec)) => {
                                if let Some(v) = body["value"].as_str() {
                                    rec.value = v.to_string();
                                }
                                if let Some(arr) = body["target"].as_array() {
                                    rec.target = arr
                                        .iter()
                                        .filter_map(|x| x.as_str().map(String::from))
                                        .collect();
                                }
                                if let Some(ty) = body["type"].as_str() {
                                    rec.env_type = ty.to_string();
                                }
                                json_record(
                                    &rec.id,
                                    key,
                                    Some(rec.value.as_str()),
                                    &rec.env_type,
                                    &rec.target,
                                )
                            }
                            None => ResponseTemplate::new(404),
                        };
                    }
                    _ => {}
                }
            }
            ResponseTemplate::new(500).set_body_string("unhandled request in EnvStoreResponder")
        }
    }

    #[tokio::test]
    async fn conformance_suite_passes_for_declared_capabilities() {
        let server = MockServer::start().await;
        let store = Arc::new(EnvStore::default());
        Mock::given(any())
            .respond_with(EnvStoreResponder(store))
            .mount(&server)
            .await;

        let p = provider(&server);
        let failures = run_suite(&p).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
