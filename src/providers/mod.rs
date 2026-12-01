//! Provider abstraction and implementations.
//!
//! Phase 2 ships the `.env` file provider and the GitHub Actions provider;
//! the remaining provider types parse in the schema but the factory
//! rejects them at runtime until their phase lands.

pub mod conformance;
pub mod env_file;
pub mod github_actions;
pub mod shell;
pub mod traits;
pub mod vercel;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;

use self::traits::{ProviderError, SecretProvider};
use crate::schema::types::{ProviderConfig, ProviderSecretOptions, SecretDefinition};

/// Placeholder shown wherever a secret value is masked (write-only
/// providers, or records whose value the backend withholds).
pub(crate) const MASKED: &str = "****";

/// The two placeholder forms the CLI renders (`****` and `***`). Used to
/// refuse writing placeholder text as if it were a secret — deliberately
/// narrow: a real secret that is literally asterisks is skipped too, and
/// that trade is documented (review 6940896610, G4). Classification is
/// on the trimmed value (review 6945786332, J2): `" **** "` is the same
/// mask text as `****`; the trim classifies only and never alters what
/// would be written.
pub fn is_mask_placeholder(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed == MASKED || trimmed == "***"
}

/// Why a value is not a real secret and must never be written to a
/// provider — `"empty"` or `"placeholder"` — or `None` when it is real.
///
/// This is the single predicate behind the whole family of findings
/// (reviews 5933483080, 6940896610, 6941819310, 6945186505, 6945786332):
/// masked placeholder text (F1/G4/H2), empty values (I1), and their
/// whitespace-padded forms (J1/J2) are all stub shapes the tool's own
/// warnings invite, and writing any of them destroys the provider's
/// copy of a real secret. Classification is on `value.trim()` only —
/// the write itself is never altered, so `"  real value  "` is real and
/// keeps its whitespace. Empty is checked first: the remedies differ, so
/// the skip line names the reason per key.
pub fn unwritable_value_reason(value: &str) -> Option<&'static str> {
    if value.trim().is_empty() {
        Some("empty")
    } else if is_mask_placeholder(value) {
        Some("placeholder")
    } else {
        None
    }
}

/// `true` when the value is not a real secret — empty or masked
/// placeholder text, padded or not — and must never be written to a
/// provider.
pub fn is_unwritable_value(value: &str) -> bool {
    unwritable_value_reason(value).is_some()
}

/// Bound remote collection responses before decoding. API errors and response
/// bodies may contain secret material, so this helper returns static errors.
pub(crate) async fn read_bounded_json(
    mut response: reqwest::Response,
) -> Result<serde_json::Value, ProviderError> {
    const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(ProviderError::Other(
            "Remote collection response is too large".into(),
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ProviderError::Other("Remote collection response could not be read".into()))?
    {
        if chunk.len() > MAX_RESPONSE_BYTES - bytes.len() {
            return Err(ProviderError::Other(
                "Remote collection response is too large".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| ProviderError::Other("Remote collection response is invalid JSON".into()))
}

/// Accept only bounded dotenv-compatible names from untrusted discovery APIs.
/// A malformed record invalidates the entire listing, never a partial report.
pub(crate) fn valid_discovery_name(name: &str) -> bool {
    if name.len() > 256 {
        return false;
    }
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Construct a provider from its schema configuration.
///
/// `secrets` carries the schema's secret definitions so providers that
/// honor per-secret `provider_options` (e.g. `github_actions`) can resolve
/// effective names and scopes; other providers ignore it.
pub fn create_provider(
    config: &ProviderConfig,
    secrets: &IndexMap<String, SecretDefinition>,
) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile {
            path,
            create_if_missing,
        } => Ok(Box::new(env_file::EnvFileProvider::new(
            path.clone(),
            *create_if_missing,
        ))),
        ProviderConfig::GitHubActions {
            repository,
            environment,
            token_env_var,
        } => {
            let var = token_env_var.clone().unwrap_or_else(|| "GITHUB_TOKEN".to_string());
            let token = std::env::var(&var).map_err(|_| {
                ProviderError::Auth(format!(
                    "environment variable '{var}' is not set. The automatic GITHUB_TOKEN cannot \
                     manage Actions secrets — use a fine-grained PAT with *Repository permissions \
                     → Secrets (read and write)*, or a classic PAT with `repo` scope: store it as a \
                     repository secret and expose it in the workflow (`env: GITHUB_TOKEN: \
                     ${{{{ secrets.SECRETS_ADMIN_TOKEN }}}}`), or export it as '{var}'."
                ))
            })?;
            let options: HashMap<String, ProviderSecretOptions> = secrets
                .iter()
                .map(|(name, def)| {
                    (
                        name.clone(),
                        def.provider_options
                            .get("github_actions")
                            .cloned()
                            .unwrap_or_default(),
                    )
                })
                .collect();
            let provider = github_actions::GitHubActionsProvider::new(repository, environment.clone(), &token)?
                .with_options(options)?;
            let provider = match std::env::var("SW_GITHUB_API_URL") {
                Ok(base) if !base.trim().is_empty() => provider.with_api_base(&base),
                _ => provider,
            };
            Ok(Box::new(provider))
        }
        ProviderConfig::Shell {
            name,
            push_command,
            pull_command,
            check_command,
            list_command,
            exists_command,
        } => Ok(Box::new(shell::ShellProvider::new(
            name.clone(),
            push_command.clone(),
            pull_command.clone(),
            check_command.clone(),
            list_command.clone(),
            exists_command.clone(),
        ))),
        ProviderConfig::Vercel {
            project_id,
            team_id,
            target,
            token_env_var,
        } => {
            let provider = vercel::VercelProvider::new(
                project_id,
                team_id.clone(),
                target.clone(),
                token_env_var,
            )?;
            let provider = match std::env::var("SW_VERCEL_API_URL") {
                Ok(base) if !base.trim().is_empty() => provider.with_api_base(&base),
                _ => provider,
            };
            Ok(Box::new(provider))
        }
        other => Err(ProviderError::Unsupported(format!(
            "Provider '{}' is not available in this build. Planned for Phase 2 — see docs/engineering/roadmap.md",
            other.type_name()
        ))),
    }
}

/// Resolve relative provider paths against the directory that contains the
/// schema file. Absolute paths are returned unchanged.
///
/// This makes `secretweaver -c some/dir/secretweaver.yaml validate --stage local`
/// behave the same regardless of the caller's working directory, and it is
/// what makes the CLI's integration tests deterministic.
pub fn resolve_against_schema_dir(schema_dir: &Path, config: &ProviderConfig) -> ProviderConfig {
    let resolve = |p: &str| {
        let path = PathBuf::from(p);
        if path.is_absolute() {
            p.to_string()
        } else {
            schema_dir.join(path).to_string_lossy().into_owned()
        }
    };

    match config {
        ProviderConfig::EnvFile {
            path,
            create_if_missing,
        } => ProviderConfig::EnvFile {
            path: resolve(path),
            create_if_missing: *create_if_missing,
        },
        other => other.clone(),
    }
}

/// Convenience: the directory that a schema path lives in.
pub fn schema_dir_of(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .map(|p| {
            if p.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                p.to_path_buf()
            }
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::types::ProviderConfig;

    #[test]
    fn resolves_relative_paths_against_schema_dir() {
        let cfg = ProviderConfig::EnvFile {
            path: ".env.local".to_string(),
            create_if_missing: true,
        };
        let resolved = resolve_against_schema_dir(Path::new("/tmp/project"), &cfg);
        match resolved {
            ProviderConfig::EnvFile {
                path,
                create_if_missing,
            } => {
                assert_eq!(path, "/tmp/project/.env.local");
                assert!(create_if_missing);
            }
            _ => panic!("expected env_file variant"),
        }
    }

    #[test]
    fn keeps_absolute_paths() {
        let cfg = ProviderConfig::EnvFile {
            path: "/abs/path/.env".to_string(),
            create_if_missing: false,
        };
        let resolved = resolve_against_schema_dir(Path::new("/tmp/project"), &cfg);
        match resolved {
            ProviderConfig::EnvFile { path, .. } => assert_eq!(path, "/abs/path/.env"),
            _ => panic!("expected env_file variant"),
        }
    }

    #[test]
    fn schema_dir_of_bare_filename_is_dot() {
        assert_eq!(
            schema_dir_of(Path::new("secretweaver.yaml")),
            PathBuf::from(".")
        );
        assert_eq!(
            schema_dir_of(Path::new("/tmp/proj/secretweaver.yaml")),
            PathBuf::from("/tmp/proj")
        );
    }

    #[test]
    fn github_actions_requires_token_env_var() {
        let cfg = ProviderConfig::GitHubActions {
            repository: "octocat/hello-world".to_string(),
            environment: None,
            token_env_var: Some("SW_TEST_DEFINITELY_MISSING_TOKEN".to_string()),
        };
        match create_provider(&cfg, &IndexMap::new()) {
            Err(e) => {
                let msg = e.to_string();
                assert!(msg.contains("SW_TEST_DEFINITELY_MISSING_TOKEN"), "{msg}");
                assert!(msg.contains("Secrets (read and write)"), "{msg}");
            }
            Ok(_) => panic!("missing token must be an error"),
        }
    }

    #[test]
    fn github_actions_constructs_with_token() {
        std::env::set_var("SW_TEST_GHA_TOKEN", "test-token-value");
        let cfg = ProviderConfig::GitHubActions {
            repository: "octocat/hello-world".to_string(),
            environment: Some("production".to_string()),
            token_env_var: Some("SW_TEST_GHA_TOKEN".to_string()),
        };
        let provider = create_provider(&cfg, &IndexMap::new()).expect("provider should construct");
        assert_eq!(provider.name(), "github_actions");
        assert!(!provider.capabilities().can_read_values);
        std::env::remove_var("SW_TEST_GHA_TOKEN");
    }

    #[test]
    fn shell_constructs_with_commands() {
        let cfg = ProviderConfig::Shell {
            name: "file-store".to_string(),
            push_command: "echo push".to_string(),
            pull_command: "echo pull".to_string(),
            check_command: None,
            list_command: "echo K".to_string(),
            exists_command: None,
        };
        let provider = create_provider(&cfg, &IndexMap::new()).expect("shell should construct");
        assert_eq!(provider.name(), "file-store");
        assert!(provider.capabilities().can_read_values);
        assert!(provider.capabilities().can_list_keys);
        assert!(!provider.capabilities().can_delete);
    }

    #[test]
    fn unsupported_providers_are_rejected() {
        let cfg = ProviderConfig::AwsSecretsManager {
            region: "us-east-1".to_string(),
            prefix: "sw".to_string(),
            profile: None,
        };
        let result = create_provider(&cfg, &IndexMap::new());
        match result {
            Err(e) => assert!(matches!(e, ProviderError::Unsupported(_))),
            Ok(_) => panic!("aws_secrets_manager provider should be unsupported in this build"),
        }
    }

    #[test]
    fn unwritable_value_reason_classifies_on_the_trimmed_value() {
        // Reviews 6945186505 (I1) and 6945786332 (J1/J2): the predicate
        // is trim + empty + mask text. Boundary shapes must stay
        // writable — classification trims, never the write.
        use super::{is_unwritable_value, unwritable_value_reason};
        // Empty and whitespace-only (J1).
        assert_eq!(unwritable_value_reason(""), Some("empty"));
        assert_eq!(unwritable_value_reason("   "), Some("empty"));
        assert_eq!(unwritable_value_reason("\t\n "), Some("empty"));
        // Mask text, padded or not (G4/J2).
        assert_eq!(unwritable_value_reason("****"), Some("placeholder"));
        assert_eq!(unwritable_value_reason("***"), Some("placeholder"));
        assert_eq!(unwritable_value_reason(" **** "), Some("placeholder"));
        assert_eq!(unwritable_value_reason("\t***\n"), Some("placeholder"));
        assert_eq!(unwritable_value_reason(" ***"), Some("placeholder"));
        // Boundary: asterisk shapes that are NOT the two rendered masks
        // stay writable — a real secret that is literally asterisks.
        assert_eq!(unwritable_value_reason("*****"), None);
        assert_eq!(unwritable_value_reason("keys****"), None);
        // Boundary: real values keep their whitespace (never trimmed).
        assert_eq!(unwritable_value_reason("  0  "), None);
        assert_eq!(unwritable_value_reason("  real value  "), None);
        assert!(!is_unwritable_value("  real value  "));
        assert!(is_unwritable_value("   "));
    }
}
