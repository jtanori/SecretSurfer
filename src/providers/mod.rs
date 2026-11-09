//! Provider abstraction and implementations.
//!
//! MVP ships the `.env` file provider. All other provider types parse in
//! the schema (so `secretweaver check` can validate forward-looking files)
//! but the factory rejects them at runtime until Phase 2 lands.

pub mod conformance;
pub mod env_file;
pub mod traits;

use std::path::{Path, PathBuf};

use self::traits::{ProviderError, SecretProvider};
use crate::schema::types::ProviderConfig;

/// Construct a provider from its schema configuration.
pub fn create_provider(config: &ProviderConfig) -> Result<Box<dyn SecretProvider>, ProviderError> {
    match config {
        ProviderConfig::EnvFile {
            path,
            create_if_missing,
        } => Ok(Box::new(env_file::EnvFileProvider::new(
            path.clone(),
            *create_if_missing,
        ))),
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
    fn unsupported_providers_are_rejected() {
        let cfg = ProviderConfig::Shell {
            push_command: "echo push".to_string(),
            pull_command: "echo pull".to_string(),
            check_command: None,
        };
        let result = create_provider(&cfg);
        match result {
            Err(e) => assert!(matches!(e, ProviderError::Unsupported(_))),
            Ok(_) => panic!("shell provider should be unsupported in this build"),
        }
    }
}
