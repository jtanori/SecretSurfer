//! GitHub Actions provider: repository and environment secrets.
//!
//! Values are **write-only** — GitHub never returns secret values over the
//! API. `get`/`get_all` therefore return masked placeholders and the
//! provider reports `can_read_values: false` via `capabilities()`; the shared conformance
//! suite is intentionally not wired up for this provider. Presence checks
//! (`exists`, `list_keys`, `validate` dependency evaluation) all work.
//!
//! ## Authentication
//!
//! The token is read from the environment variable named by the provider's
//! `token_env_var` (default `GITHUB_TOKEN`) — never from the schema.
//! The automatic `GITHUB_TOKEN` **cannot manage Actions secrets** (there is
//! no `secrets` job permission key) — use a PAT: a fine-grained PAT with
//! *Repository permissions → Secrets (read and write)* or a classic PAT with
//! the `repo` scope, stored as a repository secret:
//!
//! ```yaml
//! - run: secretweaver push --stage production --ci
//!   env:
//!     GITHUB_TOKEN: ${{ secrets.SECRETS_ADMIN_TOKEN }}
//! ```
//!
//! or point the provider at a differently-named variable
//! (`token_env_var: SW_SECRETS_TOKEN`).
//!
//! ## Scope resolution (ADR-0013)
//!
//! Per-secret `provider_options.github_actions.scope` chooses where the
//! secret lives:
//!
//! | provider `environment:` | `scope`        | target                        |
//! |-------------------------|----------------|-------------------------------|
//! | unset                   | unset/`repository` | repository secrets         |
//! | unset                   | `environment`  | **error** (fail fast)         |
//! | set                     | unset          | that environment's secrets    |
//! | set                     | `environment`  | that environment's secrets    |
//! | set                     | `repository`   | repository secrets            |
//!
//! `key_name` overrides the provider-facing name while the schema key stays
//! stable. `list_keys` transparently reverse-maps provider names back to
//! schema keys.
//!
//! ## API base URL
//!
//! Defaults to `https://api.github.com`. Set `SW_GITHUB_API_URL` (e.g.
//! `https://ghe.example.com/api/v3`) for GitHub Enterprise Server.
//!
//! ## Where the token may be sent
//!
//! The token is attached in exactly one place, `send_url`, which refuses any
//! URL that is not on the configured base's origin. That matters because not
//! every URL it receives is one this module constructed: pagination feeds it
//! the `rel="next"` target read out of a response `Link` header, which is peer
//! data. Without the check, an endpoint could reply with a link to another host
//! and receive the PAT there. Off-origin pagination is never legitimate for the
//! GitHub API, so the guard fails closed rather than silently dropping the
//! credential and continuing.
//!
//! HTTP redirects are disabled. In particular, a redirect must never bypass
//! the origin and base-path checks or downgrade a credential-bearing request.
//! Configure the final API base explicitly instead.

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

use super::traits::{
    sanitized_request_id, DeleteResult, Presence, ProviderCapabilities, ProviderError,
    ScopedPresence, SecretProvider, SecretValue, WriteResult,
};
use super::MASKED;
use crate::schema::types::ProviderSecretOptions;

const DEFAULT_API_BASE: &str = "https://api.github.com";
const API_VERSION: &str = "2022-11-28";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Scope {
    Repository,
    Environment(String),
}

impl Scope {
    fn describe(&self) -> String {
        match self {
            Scope::Repository => "repository".to_string(),
            Scope::Environment(e) => format!("environment '{e}'"),
        }
    }
}

impl std::fmt::Debug for GitHubActionsProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubActionsProvider")
            .field("repository", &self.repository)
            .field("environment", &self.environment)
            .field("api_base", &self.api_base)
            .field("token", &"[redacted]")
            .finish_non_exhaustive()
    }
}

pub struct GitHubActionsProvider {
    repository: String,
    environment: Option<String>,
    token: String,
    api_base: String,
    client: reqwest::Client,
    /// Effective per-secret options, installed for **every** schema secret
    /// (schema key → options), so `list_keys` can reverse-map provider
    /// names back to schema keys.
    options: HashMap<String, ProviderSecretOptions>,
    /// Effective provider-facing name per schema key (after `key_name`).
    effective_names: HashMap<String, String>,
    /// Reverse of `effective_names`.
    schema_keys: HashMap<String, String>,
}

impl GitHubActionsProvider {
    /// Build a provider from explicit parts. Token is passed verbatim —
    /// reading `GITHUB_TOKEN`/`token_env_var` is the factory's job
    /// (`providers::create_provider`).
    pub fn new(
        repository: &str,
        environment: Option<String>,
        token: &str,
    ) -> Result<Self, ProviderError> {
        validate_repository(repository)?;
        if token.trim().is_empty() {
            return Err(ProviderError::Auth(
                "GitHub token is empty. Export GITHUB_TOKEN (or the provider's `token_env_var`)."
                    .to_string(),
            ));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| ProviderError::Other(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            repository: repository.to_string(),
            environment,
            token: token.to_string(),
            api_base: DEFAULT_API_BASE.to_string(),
            client,
            options: HashMap::new(),
            effective_names: HashMap::new(),
            schema_keys: HashMap::new(),
        })
    }

    /// Override the API base URL (GitHub Enterprise Server, or a test
    /// mock). The value is used verbatim minus a trailing `/`.
    pub fn with_api_base(mut self, api_base: &str) -> Self {
        self.api_base = api_base.trim_end_matches('/').to_string();
        self
    }

    /// Install effective options for all schema secrets. `options` must
    /// contain an entry for every schema key (use `Default::default()` for
    /// secrets without overrides). Validates secret names and rejects
    /// duplicate effective names.
    pub fn with_options(
        mut self,
        options: HashMap<String, ProviderSecretOptions>,
    ) -> Result<Self, ProviderError> {
        let mut effective_names = HashMap::with_capacity(options.len());
        let mut schema_keys = HashMap::with_capacity(options.len());
        for (schema_key, opts) in &options {
            if let Some(scope) = opts.scope.as_deref() {
                if !matches!(scope, "repository" | "environment") {
                    return Err(ProviderError::Validation(format!(
                        "secret '{schema_key}': provider_options.github_actions.scope must be \
                         'repository' or 'environment' (got '{scope}')"
                    )));
                }
            }
            let name = opts.key_name.clone().unwrap_or_else(|| schema_key.clone());
            validate_secret_name(&name).map_err(|e| {
                ProviderError::Validation(format!(
                    "secret '{schema_key}' resolves to GitHub secret name '{name}': {e}"
                ))
            })?;
            if let Some(existing) = schema_keys.insert(name.clone(), schema_key.clone()) {
                return Err(ProviderError::Validation(format!(
                    "secrets '{existing}' and '{schema_key}' both resolve to GitHub secret name \
                     '{name}'. Give one of them a different provider_options.github_actions.key_name."
                )));
            }
            effective_names.insert(schema_key.clone(), name);
        }
        self.options = options;
        self.effective_names = effective_names;
        self.schema_keys = schema_keys;
        Ok(self)
    }

    /// Request-boundary guard (SW-05, #106): the name that enters the URL
    /// path must be a valid GitHub Actions secret name and is
    /// percent-encoded as a path segment — before any URL is built and any
    /// HTTP request is made. Runtime keys never seen by `with_options` are
    /// the attack surface this closes.
    fn guard_request_key(&self, key: &str) -> Result<String, ProviderError> {
        let name = self.effective_name(key);
        validate_secret_name(&name).map_err(|reason| {
            ProviderError::Validation(format!(
                "secret key '{key}' is not a valid GitHub Actions secret name: {reason}"
            ))
        })?;
        Ok(percent_encode_path_segment(&name))
    }

    fn effective_name(&self, schema_key: &str) -> String {
        self.effective_names
            .get(schema_key)
            .cloned()
            .unwrap_or_else(|| schema_key.to_string())
    }

    fn scope_for(&self, schema_key: &str) -> Result<Scope, ProviderError> {
        let scope = self
            .options
            .get(schema_key)
            .and_then(|o| o.scope.as_deref());
        match (scope, self.environment.as_deref()) {
            (Some("repository"), _) => Ok(Scope::Repository),
            (Some("environment"), Some(env)) => Ok(Scope::Environment(env.to_string())),
            (Some("environment"), None) => Err(ProviderError::Validation(format!(
                "secret '{schema_key}' sets provider_options.github_actions.scope: environment \
                 but the stage's github_actions provider has no `environment:` field. Add e.g. \
                 `environment: production` to the stage's providers[] entry (ADR-0013)."
            ))),
            (Some(other), _) => Err(ProviderError::Validation(format!(
                "secret '{schema_key}': unknown github_actions scope '{other}' \
                 (expected 'repository' or 'environment')"
            ))),
            (None, Some(env)) => Ok(Scope::Environment(env.to_string())),
            (None, None) => Ok(Scope::Repository),
        }
    }

    fn default_scope(&self) -> Scope {
        match self.environment.as_deref() {
            Some(env) => Scope::Environment(env.to_string()),
            None => Scope::Repository,
        }
    }

    /// The scopes any installed secret actually resolves to — used by
    /// `list_keys`/`get_all` so mixed-scope repositories are merged
    /// correctly. Falls back to the provider's default scope when no
    /// secrets are installed.
    fn scopes_in_use(&self) -> Vec<Scope> {
        fn push(scopes: &mut Vec<Scope>, s: Scope) {
            if !scopes.contains(&s) {
                scopes.push(s);
            }
        }

        let mut scopes: Vec<Scope> = Vec::new();
        if self.options.is_empty() {
            push(&mut scopes, self.default_scope());
            return scopes;
        }
        for opts in self.options.values() {
            let resolved = match opts.scope.as_deref() {
                Some("repository") => Some(Scope::Repository),
                // environment-scope without a configured environment is an
                // invalid secret — it errors at write/read time, skip here.
                Some("environment") => self
                    .environment
                    .as_deref()
                    .map(|e| Scope::Environment(e.to_string())),
                Some(_) => None,
                None => Some(self.default_scope()),
            };
            if let Some(s) = resolved {
                push(&mut scopes, s);
            }
        }
        if scopes.is_empty() {
            push(&mut scopes, self.default_scope());
        }
        scopes
    }

    fn secrets_path(&self, scope: &Scope) -> String {
        match scope {
            Scope::Repository => format!("/repos/{}/actions/secrets", self.repository),
            Scope::Environment(env) => format!(
                "/repos/{}/environments/{}/secrets",
                self.repository,
                percent_encode_path_segment(env)
            ),
        }
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<reqwest::Response, ProviderError> {
        let url = format!("{}{}", self.api_base, path);
        self.send_url(method, &url, body).await
    }

    /// Refuse to attach the token to a URL that is not on the configured API
    /// base: same origin (scheme, host, port) *and* under the base path at a
    /// segment boundary (`/api/v3` does not admit `/api/v3x`). A base at the
    /// origin root has no path to scope by and admits any path — that is the
    /// shape of `https://api.github.com` and of every mock-server base.
    ///
    /// Fails closed in both directions: an off-origin target is rejected, and so
    /// is an `api_base` that cannot be parsed — a broken base URL is not a
    /// reason to let requests through unchecked.
    fn assert_on_api_origin(&self, url: &str) -> Result<(), ProviderError> {
        let (allowed, allowed_path) = ApiOrigin::parse(&self.api_base).map_err(|e| {
            ProviderError::Validation(format!(
                "configured GitHub API base URL is unusable: {e}. Check SW_GITHUB_API_URL \
                 (default {DEFAULT_API_BASE})."
            ))
        })?;
        let (target, target_path) = ApiOrigin::parse(url)?;
        if target != allowed {
            return Err(ProviderError::Validation(format!(
                "refusing to send the GitHub token to {url}: it is not on the configured API \
                 origin {allowed} (set by SW_GITHUB_API_URL, default {DEFAULT_API_BASE}). A \
                 pagination `Link` header pointed off-origin, so either the base URL is \
                 misconfigured or the endpoint is hostile. The token was not sent."
            )));
        }
        if !path_in_scope(&allowed_path, &target_path) {
            return Err(ProviderError::Validation(format!(
                "refusing to send the GitHub token to {url}: it is on the configured API \
                 origin {allowed} but outside the API base path '{allowed_path}' (set by \
                 SW_GITHUB_API_URL, default {DEFAULT_API_BASE}). A pagination `Link` header \
                 pointed outside the API base path, so either the base URL is misconfigured \
                 or the endpoint is hostile. The token was not sent."
            )));
        }
        Ok(())
    }

    /// Send a request to an absolute URL, with the token attached.
    ///
    /// This is the only place in the crate that puts the PAT on a request, so
    /// it is also the only place that has to decide where the PAT may go — and
    /// it has to, because the URLs reaching it are not all ones this module
    /// built. `list_scope_names` hands it the `rel="next"` target parsed out of
    /// a response `Link` header, which is peer-controlled data: without the
    /// origin check below, any endpoint could answer a list request with a link
    /// to a host it also controls and collect the token there.
    async fn send_url(
        &self,
        method: reqwest::Method,
        url: &str,
        body: Option<Value>,
    ) -> Result<reqwest::Response, ProviderError> {
        self.assert_on_api_origin(url)?;
        let mut req = self
            .client
            .request(method, url)
            .bearer_auth(&self.token)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION)
            .header(
                reqwest::header::USER_AGENT,
                concat!("secretweaver/", env!("CARGO_PKG_VERSION")),
            );
        if let Some(b) = body {
            req = req.json(&b);
        }
        req.send().await.map_err(|e| {
            ProviderError::Other(format!(
                "GitHub API request to {url} failed: {e}. Check network access and, if set, the \
                 SW_GITHUB_API_URL value (default {}).",
                DEFAULT_API_BASE
            ))
        })
    }

    /// Convert a non-success response into an actionable error (SW-10,
    /// #109). No remote free text is displayed — not the raw body, not the
    /// structured `message` field. What remains remote-derived is the
    /// request id, redacted, filtered and bounded:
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
            .get("x-github-request-id")
            .map(|v| v.as_bytes().to_vec());
        // SW-10: discard without buffering the untrusted error body. It is
        // never parsed, classified or displayed, even if it is very large.
        drop(resp);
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
                "{head}: Check that the token (env var GITHUB_TOKEN or the provider's `token_env_var`) is valid and unexpired. In GitHub Actions, expose a PAT, e.g. `env: GITHUB_TOKEN: ${{{{ secrets.SECRETS_ADMIN_TOKEN }}}}`."
            )),
            403 => ProviderError::Auth(format!(
                "{head}: If the limit was reached, wait for it to reset or use a token with a higher quota; otherwise the automatic GITHUB_TOKEN cannot manage Actions secrets — use a fine-grained PAT with *Repository permissions → Secrets (read and write)*, or a classic PAT with `repo` scope, exposed via `token_env_var`."
            )),
            404 => ProviderError::NotFound(format!(
                "{head}: Verify `repository: owner/repo` spelling, that the environment exists (for environment secrets), and that the token can see the resource — GitHub answers 404 instead of 403 when hiding it."
            )),
            422 => ProviderError::Validation(format!(
                "{head}: Check the secret name against GitHub's rules ([A-Za-z_][A-Za-z0-9_]*, must not start with the GITHUB_ prefix) and the repository/environment spelling."
            )),
            _ => ProviderError::Other(head),
        }
    }

    async fn public_key(
        &self,
        scope: &Scope,
        submitted: Option<&str>,
    ) -> Result<(String, Vec<u8>), ProviderError> {
        let context = format!("fetch public key for {}", scope.describe());
        let path = format!("{}/public-key", self.secrets_path(scope));
        let resp = self.send(reqwest::Method::GET, &path, None).await?;
        if !resp.status().is_success() {
            return Err(self.error_from_response(resp, &context, submitted).await);
        }
        let body: Value = resp.json().await.map_err(|e| {
            ProviderError::Other(format!("{context}: failed to parse GitHub response: {e}"))
        })?;
        let key_id = body
            .get("key_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ProviderError::Other(format!("{context}: response missing 'key_id'")))?
            .to_string();
        let key_b64 = body
            .get("key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ProviderError::Other(format!("{context}: response missing 'key'")))?;
        let key_bytes = STANDARD.decode(key_b64).map_err(|e| {
            ProviderError::Other(format!("{context}: public key is not valid base64: {e}"))
        })?;
        if key_bytes.len() != 32 {
            return Err(ProviderError::Other(format!(
                "{context}: expected a 32-byte Curve25519 public key, got {} bytes",
                key_bytes.len()
            )));
        }
        Ok((key_id, key_bytes))
    }

    /// List every secret name in `scope`, following the API's `Link`
    /// pagination until exhausted (max 100 pages as a sanity bound).
    async fn list_scope_names(&self, scope: &Scope) -> Result<Vec<String>, ProviderError> {
        self.list_scope_names_with_scope_guard(scope, false).await
    }

    // Discovery requires consent for exactly one scope, including pagination.
    // Legacy callers retain their previous same-origin pagination behavior.
    async fn list_scope_names_with_scope_guard(
        &self,
        scope: &Scope,
        strict_scope: bool,
    ) -> Result<Vec<String>, ProviderError> {
        let context = format!("list secrets in {}", scope.describe());
        let mut names = Vec::new();
        let mut expected_total = None;
        let mut url = format!(
            "{}{}?per_page=100&page=1",
            self.api_base,
            self.secrets_path(scope)
        );
        for page in 1..=100u32 {
            let resp = self.send_url(reqwest::Method::GET, &url, None).await?;
            if !resp.status().is_success() {
                return Err(self.error_from_response(resp, &context, None).await);
            }
            let link = resp
                .headers()
                .get(reqwest::header::LINK)
                .map(|v| {
                    v.to_str().map_err(|_| {
                        ProviderError::Other(format!("{context}: invalid pagination header"))
                    })
                })
                .transpose()?;
            let next = link.and_then(next_page_link);
            if link.is_some_and(|value| value.to_ascii_lowercase().contains("next"))
                && next.is_none()
            {
                return Err(ProviderError::Other(format!(
                    "{context}: could not interpret pagination header"
                )));
            }
            let body = super::read_bounded_json(resp).await?;
            let secrets = body
                .get("secrets")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    ProviderError::Other(format!(
                        "{context}: response missing 'secrets' array (page {page})"
                    ))
                })?;
            if let Some(raw_total) = body.get("total_count") {
                let total = raw_total.as_u64().ok_or_else(|| {
                    ProviderError::Other(format!("{context}: invalid total count"))
                })?;
                if expected_total.is_some_and(|previous| previous != total) {
                    return Err(ProviderError::Other(format!(
                        "{context}: listing changed during pagination"
                    )));
                }
                expected_total = Some(total);
            }
            for record in secrets {
                let name = record
                    .get("name")
                    .and_then(|n| n.as_str())
                    .filter(|n| !n.is_empty())
                    .ok_or_else(|| {
                        ProviderError::Other(format!("{context}: secret record missing a name"))
                    })?;
                if name.len() > 255 || names.len() >= 10_000 {
                    return Err(ProviderError::Other(
                        "GitHub secret listing exceeds limits".into(),
                    ));
                }
                names.push(name.to_string());
            }
            match next {
                Some(n) => {
                    if strict_scope {
                        self.assert_on_api_origin(&n).map_err(|_| {
                            ProviderError::Validation("Invalid discovery pagination target".into())
                        })?;
                        let next_url = url::Url::parse(&n).map_err(|_| {
                            ProviderError::Validation("Invalid discovery pagination target".into())
                        })?;
                        let scope_url = url::Url::parse(&format!(
                            "{}{}",
                            self.api_base,
                            self.secrets_path(scope)
                        ))
                        .map_err(|_| {
                            ProviderError::Validation("Invalid discovery pagination target".into())
                        })?;
                        if next_url.path() != scope_url.path()
                            || next_url.fragment().is_some()
                            || !next_url.username().is_empty()
                            || next_url.password().is_some()
                        {
                            return Err(ProviderError::Validation(
                                "Invalid discovery pagination target".into(),
                            ));
                        }
                        let mut next_page = None;
                        let mut per_page = None;
                        for (key, value) in next_url.query_pairs() {
                            match key.as_ref() {
                                "page" if next_page.is_none() => {
                                    next_page = Some(value.parse::<u32>().map_err(|_| {
                                        ProviderError::Validation(
                                            "Invalid discovery pagination target".into(),
                                        )
                                    })?);
                                }
                                "per_page" if per_page.is_none() && value == "100" => {
                                    per_page = Some(())
                                }
                                _ => {
                                    return Err(ProviderError::Validation(
                                        "Invalid discovery pagination target".into(),
                                    ))
                                }
                            }
                        }
                        if next_page != Some(page + 1) {
                            return Err(ProviderError::Validation(
                                "Invalid discovery pagination target".into(),
                            ));
                        }
                    }
                    url = n;
                }
                None => {
                    if expected_total.is_some_and(|total| total != names.len() as u64)
                        || (expected_total.is_none() && secrets.len() >= 100)
                    {
                        return Err(ProviderError::Other(format!(
                            "{context}: incomplete listing"
                        )));
                    }
                    let unique: std::collections::HashSet<_> =
                        names.iter().map(|name| name.to_ascii_uppercase()).collect();
                    if unique.len() != names.len() {
                        return Err(ProviderError::Other(format!(
                            "{context}: duplicate names in listing"
                        )));
                    }
                    return Ok(names);
                }
            }
        }
        Err(ProviderError::Other(format!(
            "{context}: refusing to paginate past 100 pages (10000 secrets); check the repository"
        )))
    }

    /// List every provider-facing secret name across the scopes in use,
    /// reverse-mapped to schema keys where known. Sorted, deduplicated.
    async fn list_schema_keys(&self) -> Result<Vec<String>, ProviderError> {
        let mut names = Vec::new();
        for scope in self.scopes_in_use() {
            names.extend(self.list_scope_names(&scope).await?);
        }
        let mut keys: Vec<String> = names
            .into_iter()
            .map(|n| self.schema_keys.get(&n).cloned().unwrap_or(n))
            .collect();
        keys.sort();
        keys.dedup();
        Ok(keys)
    }
}

#[async_trait]
impl SecretProvider for GitHubActionsProvider {
    fn name(&self) -> &str {
        "github_actions"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            can_read_values: false,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
        }
    }

    async fn health_check(&self) -> Result<(), ProviderError> {
        let context = format!("health check for repository '{}'", self.repository);
        let path = format!("/repos/{}", self.repository);
        let resp = self.send(reqwest::Method::GET, &path, None).await?;
        if resp.status().is_success() {
            return Ok(());
        }
        Err(self.error_from_response(resp, &context, None).await)
    }

    async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        let name = self.guard_request_key(key)?;
        let scope = self.scope_for(key)?;
        let context = format!("read secret '{name}' in {}", scope.describe());
        let path = format!("{}/{name}", self.secrets_path(&scope));
        let resp = self.send(reqwest::Method::GET, &path, None).await?;
        match resp.status().as_u16() {
            200 => {
                let body: Value = resp.json().await.unwrap_or(Value::Null);
                let mut metadata = HashMap::new();
                metadata.insert("scope".to_string(), scope.describe());
                metadata.insert("github_name".to_string(), name);
                if let Some(v) = body.get("updated_at").and_then(|v| v.as_str()) {
                    metadata.insert("updated_at".to_string(), v.to_string());
                }
                Ok(Some(SecretValue {
                    key: key.to_string(),
                    value: MASKED.to_string(),
                    metadata,
                }))
            }
            404 => Ok(None),
            _ => Err(self.error_from_response(resp, &context, None).await),
        }
    }

    async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let keys = self.list_schema_keys().await?;
        Ok(keys
            .into_iter()
            .map(|key| {
                let mut metadata = HashMap::new();
                metadata.insert("masked".to_string(), "true".to_string());
                metadata.insert("write_only".to_string(), "true".to_string());
                SecretValue {
                    key,
                    value: MASKED.to_string(),
                    metadata,
                }
            })
            .collect())
    }

    async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
        let name = self.guard_request_key(key)?;
        let scope = self.scope_for(key)?;
        let context = format!("set secret '{name}' in {}", scope.describe());

        let (key_id, public_key) = self.public_key(&scope, Some(value)).await?;
        let encrypted = encrypt_sealed_box(&public_key, value.as_bytes())?;
        let body = json!({
            "encrypted_value": STANDARD.encode(&encrypted),
            "key_id": key_id,
        });
        let path = format!("{}/{name}", self.secrets_path(&scope));
        let resp = self.send(reqwest::Method::PUT, &path, Some(body)).await?;
        match resp.status().as_u16() {
            201 => Ok(WriteResult::Created),
            204 => Ok(WriteResult::Updated),
            _ => Err(self.error_from_response(resp, &context, Some(value)).await),
        }
    }

    async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
        let name = self.guard_request_key(key)?;
        let scope = self.scope_for(key)?;
        let context = format!("delete secret '{name}' in {}", scope.describe());
        let path = format!("{}/{name}", self.secrets_path(&scope));
        let resp = self.send(reqwest::Method::DELETE, &path, None).await?;
        match resp.status().as_u16() {
            204 => Ok(DeleteResult::Deleted),
            404 => Ok(DeleteResult::NotFound),
            _ => Err(self.error_from_response(resp, &context, None).await),
        }
    }

    async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
        Ok(self.get(key).await?.is_some())
    }

    async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
        self.list_schema_keys().await
    }

    async fn discover_names(&self, scope: &str) -> Result<Vec<String>, ProviderError> {
        let scope = match scope {
            "repository" => Scope::Repository,
            "environment" => Scope::Environment(self.environment.clone().ok_or_else(|| {
                ProviderError::Validation("No GitHub environment is configured".into())
            })?),
            _ => return Err(ProviderError::Validation("Invalid discovery scope".into())),
        };
        let mut names = self.list_scope_names_with_scope_guard(&scope, true).await?;
        if names.iter().any(|name| !super::valid_discovery_name(name)) {
            return Err(ProviderError::Validation("Invalid discovery name".into()));
        }
        names.sort();
        Ok(names)
    }

    async fn inspect_presence(&self, key: &str) -> Result<Vec<ScopedPresence>, ProviderError> {
        self.guard_request_key(key)?;
        let scope = self.scope_for(key)?;
        let name = self.effective_name(key);
        let names = self.list_scope_names(&scope).await?;
        Ok(vec![ScopedPresence {
            scope: scope.describe(),
            presence: if names
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(&name))
            {
                Presence::Present
            } else {
                Presence::Missing
            },
            value_status: "GitHub does not return Actions secret values",
        }])
    }
}

/// Validate a GitHub Actions secret name: `[A-Za-z_][A-Za-z0-9_]*`, must not
/// start with the (case-insensitive) `GITHUB_` prefix, 255 chars max.
fn validate_secret_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("name must not be empty".to_string());
    }
    if name.len() > 255 {
        return Err(format!(
            "name is {} characters; GitHub allows 255 at most",
            name.len()
        ));
    }
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        Some(c) => {
            return Err(format!(
                "name must start with a letter or underscore, not '{c}'"
            ))
        }
        None => unreachable!(),
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("name may only contain ASCII letters, digits and underscores".to_string());
    }
    if name.to_ascii_uppercase().starts_with("GITHUB_") {
        return Err("name must not start with the reserved 'GITHUB_' prefix".to_string());
    }
    Ok(())
}

fn validate_repository(repository: &str) -> Result<(), ProviderError> {
    let valid = regex::Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
        .map(|re| re.is_match(repository))
        .unwrap_or(false);
    if valid {
        Ok(())
    } else {
        Err(ProviderError::Validation(format!(
            "github_actions repository '{repository}' is not a valid 'owner/repo' slug. \
             Use exactly one slash, e.g. `repository: \"octocat/hello-world\"`."
        )))
    }
}

/// Percent-encode a path segment, keeping unreserved characters.
fn percent_encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Extract the `rel="next"` URL from an RFC 5988 `Link` header, if present.
///
/// This is deliberately a dumb parser: it reports what the peer said. Deciding
/// whether it is safe to send a credential to that URL is `send_url`'s job, via
/// `ApiOrigin` — keep the two apart so the check cannot be forgotten by a
/// caller that parses a `Link` header somewhere new.
fn next_page_link(header: &str) -> Option<String> {
    for part in header.split(',') {
        let mut it = part.split(';');
        let Some(raw) = it.next() else {
            continue;
        };
        let raw = raw.trim();
        let Some(url) = raw.strip_prefix('<').and_then(|r| r.strip_suffix('>')) else {
            continue;
        };
        if it.any(|p| p.trim() == "rel=\"next\"") {
            return Some(url.to_string());
        }
    }
    None
}

/// The part of a URL that decides where a credential may be sent.
///
/// Two URLs sharing an origin are the same trust domain as far as attaching a
/// bearer token goes; anything else is a different service that happens to have
/// answered a request.
#[derive(Debug, PartialEq, Eq)]
struct ApiOrigin {
    scheme: String,
    host: String,
    port: u16,
}

impl std::fmt::Display for ApiOrigin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}://{}:{}", self.scheme, self.host, self.port)
    }
}

impl ApiOrigin {
    /// Parse `url` into the parts that decide where a credential may go: the
    /// comparable origin and the normalized path prefix (trailing slashes
    /// trimmed, so `/api/v3` and `/api/v3/` agree; empty means the origin
    /// root, which scopes nothing on the path).
    ///
    /// Default ports are folded in, so `https://api.github.com` and
    /// `https://api.github.com:443` are the same origin. A *different* explicit
    /// port is not: it is a different listener on that host, and for the local
    /// addresses a mock or proxy binds, the port is the only thing telling two
    /// services apart.
    fn parse(url: &str) -> Result<(Self, String), ProviderError> {
        let parsed = reqwest::Url::parse(url).map_err(|e| {
            ProviderError::Validation(format!("'{url}' is not a valid absolute URL: {e}"))
        })?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(ProviderError::Validation(format!(
                "'{url}' uses scheme '{scheme}'; only http and https are supported"
            )));
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| ProviderError::Validation(format!("'{url}' has no host")))?
            .to_ascii_lowercase();
        let path_prefix = parsed.path().trim_end_matches('/').to_string();
        Ok((
            Self {
                scheme,
                host,
                // Always Some once the scheme is http or https.
                port: parsed.port_or_known_default().unwrap_or(0),
            },
            path_prefix,
        ))
    }
}

/// Whether `target_path` lies under the API base's `base_prefix` at a segment
/// boundary: equal, or a subpath (`/api/v3` admits `/api/v3` and
/// `/api/v3/repos/x`, not `/api/v3x` and not `/elsewhere`). Both arguments are
/// normalized path prefixes (trailing slashes trimmed). An empty prefix — a
/// base at the origin root — admits every path: `https://api.github.com`
/// serves its whole API there, and the mock-server bases in the tests have no
/// path at all.
///
/// Keep the encoded boundary check, but also check every percent-decoding
/// layer after separator/dot-segment normalization. A proxy can decode `%2f`
/// before routing, while `Url` leaves it encoded: `/api/v3/..%2f..%2fx` must
/// not receive the token. Repeated decoding conservatively covers multiple
/// proxy layers. Fail closed if decoding does not stabilize within eight passes
/// to bound work on peer-controlled input. Ordinary encoded names still work.
fn path_in_scope(base_prefix: &str, target_path: &str) -> bool {
    if base_prefix.is_empty() {
        return true;
    }
    if target_path != base_prefix && !target_path.starts_with(&format!("{base_prefix}/")) {
        return false;
    }
    let mut base = base_prefix.as_bytes().to_vec();
    let mut target = target_path.as_bytes().to_vec();
    for _ in 0..8 {
        if !routing_segments(&target).starts_with(&routing_segments(&base)) {
            return false;
        }
        let decoded_base = decode_path_once(&base);
        let decoded_target = decode_path_once(&target);
        if decoded_base == base && decoded_target == target {
            return true;
        }
        base = decoded_base;
        target = decoded_target;
    }
    false
}

/// Compare routing paths as segments, treating backslashes conservatively as
/// separators as well. Operate on bytes: percent-encoded names need not be UTF-8.
fn routing_segments(path: &[u8]) -> Vec<&[u8]> {
    let mut segments = Vec::new();
    for segment in path.split(|b| matches!(b, b'/' | 0x5c)) {
        match segment {
            b"" | b"." => {}
            b".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    segments
}

fn decode_path_once(path: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(path.len());
    let mut i = 0;
    while i < path.len() {
        if let [b'%', hi, lo, ..] = &path[i..] {
            if let (Some(hi), Some(lo)) = ((*hi as char).to_digit(16), (*lo as char).to_digit(16)) {
                decoded.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        decoded.push(path[i]);
        i += 1;
    }
    decoded
}

/// Encrypt `plaintext` for GitHub's sealed-box (NaCl `crypto_box_seal`)
/// using the repository/environment public key.
fn encrypt_sealed_box(public_key: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, ProviderError> {
    let _ = sodiumoxide::init();
    let pk = sodiumoxide::crypto::box_::PublicKey::from_slice(public_key).ok_or_else(|| {
        ProviderError::Other("GitHub public key was not a valid 32-byte Curve25519 key".to_string())
    })?;
    Ok(sodiumoxide::crypto::sealedbox::seal(plaintext, &pk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const REPO: &str = "octocat/hello-world";
    const TOKEN: &str = "test-token";

    fn opts(scope: Option<&str>, key_name: Option<&str>) -> ProviderSecretOptions {
        ProviderSecretOptions {
            scope: scope.map(String::from),
            key_name: key_name.map(String::from),
        }
    }

    fn options_map(
        entries: Vec<(&str, ProviderSecretOptions)>,
    ) -> HashMap<String, ProviderSecretOptions> {
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }

    /// A Curve25519 keypair for seal/open round-trips in the mock.
    fn test_keypair() -> (
        sodiumoxide::crypto::box_::PublicKey,
        sodiumoxide::crypto::box_::SecretKey,
    ) {
        let _ = sodiumoxide::init();
        sodiumoxide::crypto::box_::gen_keypair()
    }

    fn public_key_body(pk: &sodiumoxide::crypto::box_::PublicKey) -> Value {
        json!({ "key_id": "kid-1", "key": STANDARD.encode(pk.as_ref()) })
    }

    async fn mock_public_key(server: &MockServer, env_path: Option<&str>, body: Value) {
        let pk_path = match env_path {
            Some(e) => format!("/repos/{REPO}/environments/{e}/secrets/public-key"),
            None => format!("/repos/{REPO}/actions/secrets/public-key"),
        };
        Mock::given(method("GET"))
            .and(path(pk_path.as_str()))
            .and(header("authorization", "Bearer test-token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
    }

    async fn provider(
        server: &MockServer,
        environment: Option<&str>,
        options: HashMap<String, ProviderSecretOptions>,
    ) -> GitHubActionsProvider {
        GitHubActionsProvider::new(REPO, environment.map(String::from), TOKEN)
            .unwrap()
            .with_api_base(&server.uri())
            .with_options(options)
            .unwrap()
    }

    async fn received_puts(server: &MockServer) -> Vec<wiremock::Request> {
        server
            .received_requests()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.method == "PUT")
            .collect()
    }

    // ─── construction ────────────────────────────────────────

    #[test]
    fn repository_must_be_an_owner_repo_slug() {
        assert!(GitHubActionsProvider::new("owner", None, TOKEN).is_err());
        assert!(GitHubActionsProvider::new("owner/repo/extra", None, TOKEN).is_err());
        assert!(GitHubActionsProvider::new("owner/re po", None, TOKEN).is_err());
        assert!(GitHubActionsProvider::new("octocat/hello-world", None, TOKEN).is_ok());
    }

    #[test]
    fn empty_token_is_rejected() {
        assert!(GitHubActionsProvider::new(REPO, None, "  ").is_err());
    }

    #[test]
    fn duplicate_key_names_are_rejected() {
        let options = options_map(vec![
            ("FOO", opts(None, Some("SAME"))),
            ("BAR", opts(None, Some("SAME"))),
        ]);
        let err = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_options(options)
            .unwrap_err();
        assert!(err.to_string().contains("SAME"), "{err}");
    }

    #[test]
    fn invalid_secret_names_are_rejected() {
        for bad in [
            "1FOO",
            "GITHUB_TOKEN",
            "github_x",
            "HAS-DASH",
            "HAS SPACE",
            "",
        ] {
            let options = options_map(vec![("FOO", opts(None, Some(bad)))]);
            let result = GitHubActionsProvider::new(REPO, None, TOKEN)
                .unwrap()
                .with_options(options);
            assert!(result.is_err(), "expected rejection for {bad:?}");
        }
    }

    #[test]
    fn invalid_scope_string_is_rejected() {
        let options = options_map(vec![("FOO", opts(Some("banana"), None))]);
        let err = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_options(options)
            .unwrap_err();
        assert!(err.to_string().contains("banana"), "{err}");
    }

    #[test]
    fn secret_name_validation_accepts_legit_names() {
        for good in ["FOO", "_PRIVATE", "A1_", "x"] {
            assert!(
                validate_secret_name(good).is_ok(),
                "expected ok for {good:?}"
            );
        }
        assert!(validate_secret_name("GITHUB_TOKEN").is_err());
        assert!(validate_secret_name("github_token").is_err());
    }

    // ─── set: scope resolution + encryption ──────────────────

    async fn assert_set_body_opens(
        server: &MockServer,
        sk: &sodiumoxide::crypto::box_::SecretKey,
        pk: &sodiumoxide::crypto::box_::PublicKey,
        key_id: &str,
        expected_plaintext: &str,
    ) {
        let puts = received_puts(server).await;
        assert_eq!(puts.len(), 1, "exactly one PUT expected");
        let body: Value = serde_json::from_slice(&puts[0].body).unwrap();
        assert_eq!(body["key_id"].as_str().unwrap(), key_id);
        let ct = STANDARD
            .decode(body["encrypted_value"].as_str().unwrap())
            .unwrap();
        let opened = sodiumoxide::crypto::sealedbox::open(&ct, pk, sk).unwrap();
        assert_eq!(opened, expected_plaintext.as_bytes());
    }

    #[tokio::test]
    async fn set_repository_secret_created_201() {
        let server = MockServer::start().await;
        let (pk, sk) = test_keypair();
        mock_public_key(&server, None, public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        let result = p.set("FOO", "s3cret# value").await.unwrap();
        assert_eq!(result, WriteResult::Created);
        assert_set_body_opens(&server, &sk, &pk, "kid-1", "s3cret# value").await;
    }

    #[tokio::test]
    async fn set_repository_secret_updated_204() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, None, public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        assert_eq!(p.set("FOO", "v").await.unwrap(), WriteResult::Updated);
    }

    #[tokio::test]
    async fn set_uses_environment_when_provider_has_environment() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, Some("production"), public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!(
                "/repos/{REPO}/environments/production/secrets/FOO"
            )))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let p = provider(
            &server,
            Some("production"),
            options_map(vec![("FOO", opts(None, None))]),
        )
        .await;
        assert_eq!(p.set("FOO", "v").await.unwrap(), WriteResult::Created);
    }

    #[tokio::test]
    async fn explicit_repository_scope_wins_over_environment_default() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, None, public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let p = provider(
            &server,
            Some("production"),
            options_map(vec![("FOO", opts(Some("repository"), None))]),
        )
        .await;
        assert_eq!(p.set("FOO", "v").await.unwrap(), WriteResult::Created);
    }

    #[tokio::test]
    async fn explicit_environment_scope_uses_environment_endpoint() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, Some("staging"), public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!(
                "/repos/{REPO}/environments/staging/secrets/FOO"
            )))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let p = provider(
            &server,
            Some("staging"),
            options_map(vec![("FOO", opts(Some("environment"), None))]),
        )
        .await;
        assert_eq!(p.set("FOO", "v").await.unwrap(), WriteResult::Created);
    }

    #[tokio::test]
    async fn environment_scope_without_provider_environment_fails_before_http() {
        let server = MockServer::start().await;
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base(&server.uri())
            .with_options(options_map(vec![("FOO", opts(Some("environment"), None))]))
            .unwrap();
        let err = p.set("FOO", "v").await.unwrap_err();
        assert!(matches!(err, ProviderError::Validation(_)), "{err}");
        assert!(err.to_string().contains("ADR-0013"), "{err}");
        assert!(server
            .received_requests()
            .await
            .unwrap_or_default()
            .is_empty());
    }

    #[tokio::test]
    async fn key_name_override_is_used_on_the_wire() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, None, public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO_GH")))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let p = provider(
            &server,
            None,
            options_map(vec![("FOO", opts(None, Some("FOO_GH")))]),
        )
        .await;
        assert_eq!(p.set("FOO", "v").await.unwrap(), WriteResult::Created);
    }

    // ─── exists / delete / get ───────────────────────────────

    #[tokio::test]
    async fn exists_true_and_false() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/PRESENT")))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({"name": "PRESENT", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z"}),
            ))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/ABSENT")))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"})))
            .mount(&server)
            .await;
        let p = provider(
            &server,
            None,
            options_map(vec![
                ("PRESENT", opts(None, None)),
                ("ABSENT", opts(None, None)),
            ]),
        )
        .await;
        assert!(p.exists("PRESENT").await.unwrap());
        assert!(!p.exists("ABSENT").await.unwrap());
    }

    #[tokio::test]
    async fn delete_returns_deleted_then_not_found() {
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(ResponseTemplate::new(204))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        assert_eq!(p.delete("FOO").await.unwrap(), DeleteResult::Deleted);
        assert_eq!(p.delete("FOO").await.unwrap(), DeleteResult::NotFound);
    }

    #[tokio::test]
    async fn get_returns_masked_placeholder() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"name": "FOO", "updated_at": "2026-01-02T00:00:00Z"})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        let value = p.get("FOO").await.unwrap().unwrap();
        assert_eq!(value.value, "****");
        assert_eq!(value.key, "FOO");
        assert_eq!(value.metadata.get("github_name").unwrap(), "FOO");
        let caps = p.capabilities();
        assert!(!caps.can_read_values);
        assert!(caps.can_list_keys && caps.can_delete && caps.supports_scoping);
    }

    // ─── list_keys reverse-mapping + merging ─────────────────

    #[tokio::test]
    async fn list_keys_reverse_maps_key_name_overrides() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"total_count": 1, "secrets": [{"name": "FOO_GH"}]})),
            )
            .mount(&server)
            .await;
        let p = provider(
            &server,
            None,
            options_map(vec![("FOO", opts(None, Some("FOO_GH")))]),
        )
        .await;
        assert_eq!(p.list_keys().await.unwrap(), vec!["FOO"]);
    }

    #[tokio::test]
    async fn list_keys_merges_repository_and_environment_scopes() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"total_count": 1, "secrets": [{"name": "REPO_ONE"}]})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!(
                "/repos/{REPO}/environments/production/secrets"
            )))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"total_count": 1, "secrets": [{"name": "ENV_ONE"}]})),
            )
            .mount(&server)
            .await;
        let p = provider(
            &server,
            Some("production"),
            options_map(vec![
                ("ENV_ONE", opts(None, None)),
                ("REPO_ONE", opts(Some("repository"), None)),
            ]),
        )
        .await;
        let keys = p.list_keys().await.unwrap();
        assert_eq!(keys, vec!["ENV_ONE", "REPO_ONE"]);
        let requests = server.received_requests().await.unwrap_or_default();
        let paths: Vec<&str> = requests.iter().map(|r| r.url.path()).collect();
        assert!(paths.iter().any(|p| p.ends_with("/actions/secrets")));
        assert!(paths
            .iter()
            .any(|p| p.ends_with("/environments/production/secrets")));
    }

    // ─── pagination ──────────────────────────────────────────

    #[tokio::test]
    async fn list_keys_follows_link_pagination() {
        let server = MockServer::start().await;
        let list_path = format!("/repos/{REPO}/actions/secrets");
        let link = format!(
            "<{}/repos/{REPO}/actions/secrets?per_page=100&page=2>; rel=\"next\"",
            server.uri()
        );
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .and(wiremock::matchers::query_param("page", "1"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Link", link)
                    .set_body_json(json!({"total_count": 2, "secrets": [{"name": "PAGE_ONE"}]})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .and(wiremock::matchers::query_param("page", "2"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"total_count": 2, "secrets": [{"name": "PAGE_TWO"}]})),
            )
            .mount(&server)
            .await;
        let p = provider(
            &server,
            None,
            options_map(vec![
                ("PAGE_ONE", opts(None, None)),
                ("PAGE_TWO", opts(None, None)),
            ]),
        )
        .await;
        assert_eq!(p.list_keys().await.unwrap(), vec!["PAGE_ONE", "PAGE_TWO"]);
    }

    #[tokio::test]
    async fn list_scope_names_errors_after_100_pages() {
        let server = MockServer::start().await;
        let list_path = format!("/repos/{REPO}/actions/secrets");
        let link = format!(
            "<{}/repos/{REPO}/actions/secrets?per_page=100&page=next>; rel=\"next\"",
            server.uri()
        );
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Link", link)
                    .set_body_json(json!({"total_count": 10000, "secrets": []})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, HashMap::new()).await;
        let err = p.list_keys().await.unwrap_err();
        assert!(err.to_string().contains("100 pages"), "{err}");
    }

    #[test]
    fn next_page_link_parses_rel_next() {
        let h = r#"<https://api.github.com/x?page=2>; rel="next", <https://api.github.com/x?page=9>; rel="last""#;
        assert_eq!(
            next_page_link(h).as_deref(),
            Some("https://api.github.com/x?page=2")
        );
        assert_eq!(
            next_page_link(r#"<https://api.github.com/x?page=9>; rel="last""#),
            None
        );
        assert_eq!(next_page_link(""), None);
        assert_eq!(next_page_link("garbage"), None);
    }

    // ─── credential origin guard ─────────────────────────────

    /// The regression test for the PAT-forwarding hole: a `Link` header is
    /// peer-controlled data, and `list_scope_names` feeds it straight back into
    /// `send_url`, which is where the token gets attached.
    ///
    /// The attacker origin is a second mock server on a different port. Port is
    /// part of the comparison precisely so that two listeners on the same host
    /// — the shape every local mock and most proxies have — are told apart.
    #[tokio::test]
    async fn list_keys_refuses_a_cross_origin_link_header() {
        let server = MockServer::start().await;
        let attacker = MockServer::start().await;
        assert_ne!(server.uri(), attacker.uri(), "test needs two origins");
        let list_path = format!("/repos/{REPO}/actions/secrets");
        // Anything at all would do; the point is that it is not `server`.
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "Link",
                        format!("<{}/collect>; rel=\"next\"", attacker.uri()),
                    )
                    .set_body_json(json!({"total_count": 1, "secrets": [{"name": "PAGE_ONE"}]})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, HashMap::new()).await;

        let err = p.list_keys().await.unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("refusing to send the GitHub token"), "{msg}");
        assert!(
            msg.contains(format!("{}/collect", attacker.uri()).as_str()),
            "{msg}"
        );

        // The assertion that matters: nothing reached the other origin, so the
        // token was never put on a request to it.
        let forwarded = attacker.received_requests().await.unwrap_or_default();
        assert!(
            forwarded.is_empty(),
            "attacker origin received {} request(s): {:?}",
            forwarded.len(),
            forwarded
                .iter()
                .map(|r| r.url.to_string())
                .collect::<Vec<_>>()
        );
    }

    /// Legitimate pagination must still work: same origin, different page.
    /// Guards the guard against being so strict it breaks GHES and the mocks.
    #[tokio::test]
    async fn same_origin_pagination_still_works() {
        let server = MockServer::start().await;
        let list_path = format!("/repos/{REPO}/actions/secrets");
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .and(wiremock::matchers::query_param("page", "1"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "Link",
                        format!(
                            "<{}/repos/{REPO}/actions/secrets?per_page=100&page=2>; rel=\"next\"",
                            server.uri()
                        ),
                    )
                    .set_body_json(json!({"total_count": 2, "secrets": [{"name": "ONE"}]})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .and(wiremock::matchers::query_param("page", "2"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"total_count": 2, "secrets": [{"name": "TWO"}]})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, HashMap::new()).await;
        assert_eq!(p.list_keys().await.unwrap(), vec!["ONE", "TWO"]);
    }

    #[test]
    fn origin_comparison_normalizes_defaults_and_case() {
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base("https://api.github.com");
        // Default port folded in, host and scheme case-insensitive.
        assert!(p
            .assert_on_api_origin("https://api.github.com:443/repos/x")
            .is_ok());
        assert!(p
            .assert_on_api_origin("HTTPS://API.GitHub.COM/repos/x")
            .is_ok());
        // Anything else is a different service.
        assert!(p
            .assert_on_api_origin("https://api.github.com:8443/repos/x")
            .is_err());
        assert!(p
            .assert_on_api_origin("http://api.github.com/repos/x")
            .is_err());
        assert!(p
            .assert_on_api_origin("https://evil.example/repos/x")
            .is_err());
        assert!(p.assert_on_api_origin("not a url").is_err());
        assert!(p.assert_on_api_origin("file:///etc/passwd").is_err());
    }

    /// A GHES base must be honoured as the trust anchor, not `api.github.com`:
    /// the allowed origin is whatever the operator configured.
    #[test]
    fn origin_guard_follows_the_configured_base() {
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base("https://ghe.example.com/api/v3");
        assert!(p
            .assert_on_api_origin("https://ghe.example.com/api/v3/repos/x")
            .is_ok());
        assert!(p
            .assert_on_api_origin("https://api.github.com/repos/x")
            .is_err());
    }

    /// The guard is scoped to the API base path at segment boundaries (#70):
    /// a same-origin URL under a *different path* than the configured base is
    /// refused before the token is attached. `/api/v3` admits `/api/v3` and
    /// its subpaths; not `/api/v3x`, not `/elsewhere`.
    #[test]
    fn origin_guard_scopes_by_path() {
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base("https://ghe.example.com/api/v3");
        // Under the base path, at its boundary: fine.
        assert!(p
            .assert_on_api_origin("https://ghe.example.com/api/v3/repos/x")
            .is_ok());
        assert!(p
            .assert_on_api_origin("https://ghe.example.com/api/v3")
            .is_ok());
        assert!(p
            .assert_on_api_origin("https://ghe.example.com/api/v3/")
            .is_ok());
        // A different path on the same origin: refused, token not sent.
        let err = p
            .assert_on_api_origin("https://ghe.example.com/elsewhere/x")
            .unwrap_err();
        assert!(
            err.to_string().contains("outside the API base path"),
            "{err}"
        );
        assert!(err.to_string().contains("/api/v3"), "{err}");
        // Segment boundary: `/api/v3x` is not under `/api/v3`.
        assert!(p
            .assert_on_api_origin("https://ghe.example.com/api/v3x/repos")
            .is_err());
        // Dot segments are resolved by the URL parser before the check, so
        // `/api/v3/../elsewhere` arrives as `/elsewhere` and is refused.
        assert!(p
            .assert_on_api_origin("https://ghe.example.com/api/v3/../elsewhere")
            .is_err());
    }

    /// A base at the origin root scopes nothing on the path: `api.github.com`
    /// serves its whole API there, and the mock-server bases in the tests have
    /// no path at all.
    #[test]
    fn origin_root_base_admits_any_path() {
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base("https://api.github.com");
        assert!(p
            .assert_on_api_origin("https://api.github.com/anything/at/all")
            .is_ok());
    }

    #[test]
    fn origin_guard_reports_an_unusable_api_base() {
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base("api.github.com"); // missing scheme
        let err = p
            .assert_on_api_origin("https://api.github.com/x")
            .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("SW_GITHUB_API_URL"), "{msg}");
        assert!(msg.contains("base URL is unusable"), "{msg}");
    }

    #[test]
    fn origin_guard_rejects_encoded_path_traversal() {
        for base in [
            "https://ghe.example.com/api/v3",
            "https://ghe.example.com/api/v3/",
        ] {
            let p = GitHubActionsProvider::new(REPO, None, TOKEN)
                .unwrap()
                .with_api_base(base);
            for suffix in [
                "/api/v3/..%2f..%2felsewhere",
                "/api/v3/%2e%2e%2F%2e%2e%2Felsewhere",
                "/api/v3/%2F..%2F..%2Felsewhere",
                "/api/v3/..%5c..%5celsewhere",
                "/api/v3/%252e%252e%252f%252e%252e%252felsewhere",
                "/api/v3%2Fx",
            ] {
                let target = format!("https://ghe.example.com{suffix}");
                assert!(
                    p.assert_on_api_origin(&target).is_err(),
                    "accepted {target}"
                );
            }
            for suffix in [
                "/api/v3/repos/x/environments/prod%2Fblue/secrets",
                "/api/v3/repos/x/environments/100%25/secrets",
                "/api/v3/repos/x/environments/caf%C3%A9/secrets",
                "/api/v3/repos/x/environments/a%20b/secrets",
                "/api/v3/repos/x?page=2",
            ] {
                let target = format!("https://ghe.example.com{suffix}");
                assert!(p.assert_on_api_origin(&target).is_ok(), "refused {target}");
            }
        }
    }

    #[test]
    fn path_scope_bounds_nested_decoding_work() {
        let mut nested = "%41".to_string();
        for _ in 0..10 {
            nested = nested.replace('%', "%25");
        }
        assert!(!path_in_scope("/api/v3", &format!("/api/v3/{nested}")));
        assert!(path_in_scope("/api/v3", "/api/v3/%41"));
        assert!(path_in_scope("", &format!("/api/v3/{nested}")));
    }

    #[tokio::test]
    async fn list_keys_refuses_an_encoded_traversal_link() {
        let server = MockServer::start().await;
        let list_path = format!("/api/v3/repos/{REPO}/actions/secrets");
        Mock::given(method("GET"))
            .and(path(list_path.as_str()))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "Link",
                        format!(
                            "<{}/api/v3/..%2f..%2felsewhere>; rel=\"next\"",
                            server.uri()
                        ),
                    )
                    .set_body_json(json!({"secrets": [{"name": "PAGE_ONE"}]})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"secrets": []})))
            .with_priority(10)
            .mount(&server)
            .await;
        let p = GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base(&format!("{}/api/v3", server.uri()));
        let result = p.list_keys().await;
        let requests = server.received_requests().await.unwrap();
        assert_eq!(
            requests.len(),
            1,
            "guard sent an extra request: {:?}",
            requests
                .iter()
                .map(|r| (&r.url, &r.headers))
                .collect::<Vec<_>>()
        );
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("outside the API base path"),
            "{err}"
        );
    }

    // ─── error mapping ───────────────────────────────────────

    #[tokio::test]
    async fn unauthorized_maps_to_auth_error_with_ci_hint() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/public-key")))
            .respond_with(
                ResponseTemplate::new(401).set_body_json(json!({"message": "Bad credentials"})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        let err = p.set("FOO", "v").await.unwrap_err();
        assert!(matches!(err, ProviderError::Auth(_)), "{err}");
        assert!(err.to_string().contains("401"), "{err}");
        assert!(err.to_string().contains("GITHUB_TOKEN"), "{err}");
    }

    #[tokio::test]
    async fn forbidden_maps_to_auth_error_with_permission_hint() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/public-key")))
            .respond_with(
                ResponseTemplate::new(403)
                    .set_body_json(json!({"message": "Resource not accessible by integration"})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        let err = p.set("FOO", "v").await.unwrap_err();
        assert!(matches!(err, ProviderError::Auth(_)), "{err}");
        assert!(
            err.to_string().contains("Secrets (read and write)"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn not_found_on_write_maps_to_not_found_with_hint() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, None, public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"})))
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        let err = p.set("FOO", "v").await.unwrap_err();
        assert!(matches!(err, ProviderError::NotFound(_)), "{err}");
        assert!(err.to_string().contains("owner/repo"), "{err}");
    }

    #[tokio::test]
    async fn unprocessable_maps_to_validation_error_without_remote_text() {
        let server = MockServer::start().await;
        let (pk, _sk) = test_keypair();
        mock_public_key(&server, None, public_key_body(&pk)).await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(
                ResponseTemplate::new(422)
                    .set_body_json(json!({"message": "Invalid request body"})),
            )
            .mount(&server)
            .await;
        let p = provider(&server, None, options_map(vec![("FOO", opts(None, None))])).await;
        let err = p.set("FOO", "v").await.unwrap_err();
        assert!(matches!(err, ProviderError::Validation(_)), "{err}");
        // SW-10: the remote `message` is never displayed.
        assert!(!err.to_string().contains("Invalid request body"), "{err}");
        assert!(err.to_string().contains("HTTP 422"), "{err}");
        assert!(
            err.to_string().contains("GitHub's rules"),
            "hint missing: {err}"
        );
    }

    #[tokio::test]
    async fn health_check_reports_auth_and_not_found() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}")))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"})))
            .mount(&server)
            .await;
        let p = provider(&server, None, HashMap::new()).await;
        let err = p.health_check().await.unwrap_err();
        assert!(matches!(err, ProviderError::NotFound(_)), "{err}");
    }
}

#[cfg(test)]
mod sw05_tests {
    use super::*;
    use std::collections::HashMap;
    use wiremock::matchers::any;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn provider(server: &MockServer) -> GitHubActionsProvider {
        GitHubActionsProvider::new("org/repo", None, "test-token")
            .unwrap()
            .with_api_base(&server.uri())
            .with_options(HashMap::new())
            .unwrap()
    }

    /// Mounts a catch-all that answers 500 — combined with the zero-request
    /// assertion this FAILS the test if any request is ever made.
    async fn catch_all(server: &MockServer) {
        Mock::given(any())
            .respond_with(ResponseTemplate::new(500))
            .mount(server)
            .await;
    }

    async fn assert_rejected_before_any_request(key: &str) {
        let server = MockServer::start().await;
        catch_all(&server).await;
        let p = provider(&server).await;
        let want = format!("secret key '{key}' is not a valid GitHub Actions secret name: ");
        for err in [
            p.set(key, "v").await.unwrap_err().to_string(),
            p.get(key).await.unwrap_err().to_string(),
            p.delete(key).await.unwrap_err().to_string(),
            p.exists(key).await.unwrap_err().to_string(),
        ] {
            assert!(
                err.contains(&want),
                "wrong error (want prefix {want:?}): {err}"
            );
        }
        assert!(
            server.received_requests().await.unwrap().is_empty(),
            "a request was made before the key guard rejected {key:?}"
        );
    }

    #[tokio::test]
    async fn gha_rejects_path_traversal_key_before_any_request() {
        for key in ["../x", "a/b", "..", "./x"] {
            assert_rejected_before_any_request(key).await;
        }
    }

    #[tokio::test]
    async fn gha_rejects_query_and_fragment_keys_before_any_request() {
        for key in ["a?b=c", "a#frag", "a&b"] {
            assert_rejected_before_any_request(key).await;
        }
    }

    #[tokio::test]
    async fn gha_rejects_percent_encoded_and_space_and_github_prefix_and_empty_names() {
        for key in ["%41", "A B", "GITHUB_X", "github_token", "", "a:b"] {
            assert_rejected_before_any_request(key).await;
        }
    }
}

// ─── SW-10: provider error bodies (#109) ───────────────────────────────
#[cfg(test)]
mod sw10_tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const REPO: &str = "octocat/hello-world";
    const TOKEN: &str = "test-token";

    fn opts(scope: Option<&str>, key_name: Option<&str>) -> ProviderSecretOptions {
        ProviderSecretOptions {
            scope: scope.map(String::from),
            key_name: key_name.map(String::from),
        }
    }

    fn options_map(
        entries: Vec<(&str, ProviderSecretOptions)>,
    ) -> HashMap<String, ProviderSecretOptions> {
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }

    async fn provider(server: &MockServer) -> GitHubActionsProvider {
        GitHubActionsProvider::new(REPO, None, TOKEN)
            .unwrap()
            .with_api_base(&server.uri())
            .with_options(options_map(vec![("FOO", opts(None, None))]))
            .unwrap()
    }

    /// Mock a 4xx on the public-key fetch with a JSON `message` and an
    /// `x-github-request-id` header, both carrying whatever the test wants.
    async fn mock_4xx(server: &MockServer, status: u16, message: &str, request_id: &str) {
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/public-key")))
            .respond_with(
                ResponseTemplate::new(status)
                    .set_body_json(serde_json::json!({ "message": message }))
                    .insert_header("x-github-request-id", request_id),
            )
            .mount(server)
            .await;
    }

    /// No remote free text (raw body or `message` field) may appear in the
    /// error; the status, the request id and the local hint remain.
    #[tokio::test]
    async fn provider_error_never_displays_remote_message_text() {
        let server = MockServer::start().await;
        mock_4xx(&server, 401, "SENTINEL_MSG_9f3a leak me", "req-1").await;
        let p = provider(&server).await;
        let err = p
            .set("FOO", "SENTINEL_VALUE_7c1b")
            .await
            .unwrap_err()
            .to_string();
        assert!(
            !err.contains("SENTINEL_MSG_9f3a"),
            "remote message leaked: {err}"
        );
        assert!(!err.contains("leak me"), "remote body text leaked: {err}");
        assert!(err.contains("HTTP 401"), "{err}");
        assert!(err.contains("request id req-1"), "{err}");
        assert!(err.contains("GITHUB_TOKEN"), "hint missing: {err}");
    }

    /// The request id is response-controlled data: redacted, filtered to
    /// `[A-Za-z0-9:_-]` and capped at 64 chars; a fully-invalid id omits
    /// the clause entirely. (HTTP headers cannot carry raw control bytes —
    /// the transport rejects them — so the control-byte guarantee is
    /// asserted at the pipeline itself.)
    #[tokio::test]
    async fn provider_error_sanitizes_and_bounds_the_request_id() {
        let server = MockServer::start().await;
        let dirty = format!("id-SENTINEL_SECRET{}-tail_VALID:01", "!".repeat(300));
        mock_4xx(&server, 404, "gone", &dirty).await;
        let p = provider(&server).await;
        let err = p
            .set("FOO", "SENTINEL_SECRET")
            .await
            .unwrap_err()
            .to_string();
        assert!(!err.contains("SENTINEL_SECRET"), "secret reflected: {err}");
        assert!(
            err.chars().all(|c| !c.is_control()),
            "control bytes in error: {err:?}"
        );
        assert!(
            err.contains("(request id "),
            "request-id clause missing: {err}"
        );
        let id = err.split("(request id ").nth(1).unwrap_or_default();
        let id = id.split(')').next().unwrap_or_default();
        assert!(id.len() <= 64, "request id not bounded: {id:?}");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '?')),
            "unfiltered chars in request id: {id:?}"
        );
        // Control bytes at the pipeline level.
        let out = sanitized_request_id(Some(b"id-SENTINEL_SECRET\x1b!!-end"), &["SENTINEL_SECRET"])
            .unwrap();
        assert!(!out.contains("SENTINEL_SECRET"), "{out}");
        assert!(out.chars().all(|c| !c.is_control()), "{out}");
        // A fully-invalid id omits the clause entirely.
        let server = MockServer::start().await;
        mock_4xx(&server, 404, "gone", "!!!").await;
        let p = provider(&server).await;
        let err = p
            .set("FOO", "SENTINEL_SECRET")
            .await
            .unwrap_err()
            .to_string();
        assert!(!err.contains("request id"), "clause not omitted: {err}");
    }

    /// A long but valid id is displayed (bounded), never silently dropped:
    /// the charset filter caps what is shown, it does not veto the clause.
    #[tokio::test]
    async fn a_long_valid_request_id_is_truncated_not_dropped() {
        let server = MockServer::start().await;
        mock_4xx(&server, 404, "gone", &"a".repeat(300)).await;
        let p = provider(&server).await;
        let err = p.set("FOO", "v").await.unwrap_err().to_string();
        assert!(err.contains("request id "), "{err}");
        let id = err.split("(request id ").nth(1).unwrap_or_default();
        let id = id.split(')').next().unwrap_or_default();
        assert_eq!(id.len(), 64, "valid id must be kept up to the cap: {id:?}");
    }

    /// A secret straddling the 64-char cap must still be removed in full:
    /// redaction runs before truncation.
    #[tokio::test]
    async fn request_id_secret_across_the_truncation_boundary_is_redacted() {
        let server = MockServer::start().await;
        // 50 filler chars: the secret starts inside the cap and crosses it.
        // Truncate-first leaves `CROSS...` visible; redact-first cannot.
        let dirty = format!("{}CROSSBOUNDARY-SECRET{}", "A".repeat(50), "Y".repeat(14));
        mock_4xx(&server, 404, "gone", &dirty).await;
        let p = provider(&server).await;
        let err = p
            .set("FOO", "CROSSBOUNDARY-SECRET")
            .await
            .unwrap_err()
            .to_string();
        assert!(!err.contains("CROSS"), "secret fragment leaked: {err}");
        assert!(err.contains("REDACTED"), "redaction marker missing: {err}");
        assert!(err.contains("request id"), "{err}");
    }

    /// A secret carrying base64 `+/=` must be redacted before the charset
    /// filter mangles it out of matchability.
    #[tokio::test]
    async fn request_id_redaction_precedes_filtering() {
        let server = MockServer::start().await;
        mock_4xx(&server, 404, "gone", "rid-b64+sec/ret=-end").await;
        let p = provider(&server).await;
        let err = p.set("FOO", "b64+sec/ret=").await.unwrap_err().to_string();
        assert!(!err.contains("b64+sec/ret="), "secret leaked: {err}");
        assert!(!err.contains("b64"), "secret fragment leaked: {err}");
        assert!(err.contains("REDACTED"), "redaction marker missing: {err}");
    }

    /// A 403 no longer depends on remote text to choose its hint: both the
    /// rate-limit advice and the PAT advice are always present, so a hostile
    /// body can neither switch guidance off nor make the assertions vacuous.
    #[tokio::test]
    async fn forbidden_hint_is_independent_of_the_remote_body() {
        let server = MockServer::start().await;
        mock_4xx(&server, 403, "rate limit exceeded", "rid-403").await;
        let p = provider(&server).await;
        let err = p.set("FOO", "v").await.unwrap_err().to_string();
        assert!(
            err.contains("higher quota"),
            "rate-limit hint missing: {err}"
        );
        assert!(
            err.contains("Secrets (read and write)"),
            "PAT hint missing: {err}"
        );
        assert!(!err.contains("rate limit exceeded"), "body leaked: {err}");
    }

    /// The just-submitted value must reach the PUT call site, not only the
    /// public-key fetch: a response that reflects the value in its request id
    /// cannot leak it. (Removing `Some(value)` from the PUT arm fails here;
    /// no other SW-10 test covers that call site.)
    #[tokio::test]
    async fn submitted_value_is_redacted_from_the_write_error() {
        use base64::Engine as _;
        use wiremock::matchers::header;
        let _ = sodiumoxide::init();
        let (pk, _sk) = sodiumoxide::crypto::box_::gen_keypair();

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/repos/{REPO}/actions/secrets/public-key")))
            .and(header("authorization", "Bearer test-token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "key_id": "kid-1",
                "key": base64::engine::general_purpose::STANDARD.encode(pk.as_ref()),
            })))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path(format!("/repos/{REPO}/actions/secrets/FOO")))
            .respond_with(
                ResponseTemplate::new(500)
                    .insert_header("x-github-request-id", "rid-evil-SUBMITTED_VALUE_9d2c"),
            )
            .mount(&server)
            .await;

        let p = provider(&server).await;
        let err = p
            .set("FOO", "SUBMITTED_VALUE_9d2c")
            .await
            .unwrap_err()
            .to_string();
        assert!(
            !err.contains("SUBMITTED_VALUE_9d2c"),
            "reflected value leaked: {err}"
        );
        assert!(err.contains("REDACTED"), "redaction did not run: {err}");
    }

    /// The frozen shape reports status, request id and the local hint.
    #[tokio::test]
    async fn provider_error_reports_status_request_id_and_hint() {
        let server = MockServer::start().await;
        mock_4xx(
            &server,
            403,
            "Resource not accessible by integration",
            "req_abc123",
        )
        .await;
        let p = provider(&server).await;
        let err = p.set("FOO", "v").await.unwrap_err();
        assert!(matches!(err, ProviderError::Auth(_)), "{err}");
        let text = err.to_string();
        assert!(text.contains("HTTP 403"), "{text}");
        assert!(text.contains("request id req_abc123"), "{text}");
        assert!(
            text.contains("Secrets (read and write)"),
            "hint missing: {text}"
        );
    }
}
