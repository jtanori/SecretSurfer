//! `.env` provider round-trip properties (issue #27, FR-PRV-2):
//! `read(write(x)) == x` for generated keys and values.
//!
//! Values are drawn from the whole `char` range — line breaks, quotes,
//! backslashes, `#`, `=`, control characters and unicode all included. The
//! writer quotes and escapes anything a naive dotenv reader would misparse
//! (`format_line`/`escape_double` in `src/providers/env_file.rs`), so the
//! identity is expected to hold unconditionally. Multi-line values became
//! legal with the provider hardening in issue #17; before that this generator
//! had to exclude `\n`/`\r`.
//!
//! Keys are narrower than that on purpose — see [`crate::model::env_key`].

use std::collections::HashMap;

use proptest::prelude::*;
use tempfile::TempDir;

use secretweaver::engine::checker::validate_stage;
use secretweaver::providers::env_file::EnvFileProvider;
use secretweaver::providers::traits::{DeleteResult, SecretProvider, WriteResult};

use crate::model::{self, env_entries};

/// Run a future to completion on a throwaway current-thread runtime.
///
/// A fresh runtime per call, not a shared static: cargo test runs these
/// properties on parallel threads, and a current-thread runtime must not be
/// blocked on from two of them at once.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("failed to start a tokio runtime for the property tests")
        .block_on(future)
}

/// A provider over a fresh `.env` file inside `dir`.
fn provider(dir: &TempDir) -> EnvFileProvider {
    let path = dir.path().join(".env.proptest");
    EnvFileProvider::new(path.to_string_lossy().into_owned(), true)
}

proptest! {
    // Every case does real file I/O, so fewer cases than the pure properties.
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `read(write(x)) == x`: every generated pair survives the quoting and
    /// escaping the writer applies — spaces, `#`, `=`, quotes, backslashes,
    /// empty values, control characters, unicode.
    #[test]
    fn read_after_write_is_the_identity(entries in env_entries()) {
        let dir = TempDir::new().unwrap();
        let provider = provider(&dir);

        let (all, keys, singles) = block_on(async {
            for (key, value) in &entries {
                provider.set(key, value).await.expect("set failed");
            }
            let all = provider.get_all().await.expect("get_all failed");
            let keys = provider.list_keys().await.expect("list_keys failed");
            let mut singles = Vec::new();
            for (key, _) in &entries {
                singles.push(provider.get(key).await.expect("get failed"));
            }
            (all, keys, singles)
        });

        let expected: HashMap<String, String> = entries.iter().cloned().collect();
        let actual: HashMap<String, String> = all
            .into_iter()
            .map(|secret| (secret.key, secret.value))
            .collect();
        prop_assert_eq!(&actual, &expected, "get_all lost or mangled a value");

        // Keys come back in insertion order.
        let expected_keys: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
        prop_assert_eq!(&keys, &expected_keys);

        for (single, (key, value)) in singles.iter().zip(entries.iter()) {
            let single = single.as_ref().unwrap_or_else(|| panic!("{key} must exist"));
            prop_assert_eq!(&single.key, key);
            prop_assert_eq!(&single.value, value);
        }
    }

    /// Writing the same state twice changes nothing on disk, and reports
    /// `Created` then `Updated` — the conformance contract, generated.
    #[test]
    fn rewriting_the_same_state_changes_nothing(entries in env_entries()) {
        let dir = TempDir::new().unwrap();
        let provider = provider(&dir);

        let (first, second, bytes_first, bytes_second) = block_on(async {
            let mut first = Vec::new();
            for (key, value) in &entries {
                first.push(provider.set(key, value).await.expect("set failed"));
            }
            let bytes_first = std::fs::read(provider.path()).expect("the env file must exist");
            let mut second = Vec::new();
            for (key, value) in &entries {
                second.push(provider.set(key, value).await.expect("set failed"));
            }
            let bytes_second = std::fs::read(provider.path()).expect("the env file must exist");
            (first, second, bytes_first, bytes_second)
        });

        prop_assert!(
            first.iter().all(|result| *result == WriteResult::Created),
            "first write must create every key: {first:?}"
        );
        prop_assert!(
            second.iter().all(|result| *result == WriteResult::Updated),
            "second write must update every key: {second:?}"
        );
        prop_assert_eq!(
            &bytes_first,
            &bytes_second,
            "identical values must produce identical bytes"
        );
    }

    /// Deleting one key removes exactly that key: every other value survives
    /// untouched, and deleting it again reports `NotFound`.
    #[test]
    fn delete_removes_exactly_one_key(entries in env_entries(), pick in any::<usize>()) {
        let victim = pick % entries.len();
        let dir = TempDir::new().unwrap();
        let provider = provider(&dir);

        let (first, second, remaining) = block_on(async {
            for (key, value) in &entries {
                provider.set(key, value).await.expect("set failed");
            }
            let victim_key = &entries[victim].0;
            let first = provider.delete(victim_key).await.expect("delete failed");
            let second = provider.delete(victim_key).await.expect("delete failed");
            let remaining = provider.get_all().await.expect("get_all failed");
            (first, second, remaining)
        });

        prop_assert_eq!(first, DeleteResult::Deleted);
        prop_assert_eq!(second, DeleteResult::NotFound);

        let mut expected: HashMap<String, String> = entries.iter().cloned().collect();
        expected.remove(&entries[victim].0);
        let actual: HashMap<String, String> = remaining
            .into_iter()
            .map(|secret| (secret.key, secret.value))
            .collect();
        prop_assert_eq!(&actual, &expected, "delete disturbed another key");
    }

    /// End to end through the engine: a generated DAG written to a real `.env`
    /// file produces a report whose counts are exactly the oracle's
    /// (FR-VAL-6 — dependency skips are warnings, missing secrets are errors).
    #[test]
    fn validate_stage_report_matches_the_oracle((m, present) in model::model_with_present()) {
        let dir = TempDir::new().unwrap();
        let provider = provider(&dir);
        let schema = model::parse_model(&m);
        let deps = m.deps();

        let report = block_on(async {
            for name in &present {
                provider.set(name, "value").await.expect("set failed");
            }
            validate_stage(&schema, "local", &provider)
                .await
                .expect("validate_stage failed")
        });

        let mut expected_errors = 0usize;
        let mut expected_warnings = 0usize;
        for (index, name) in m.names.iter().enumerate() {
            match model::expected_issue(name, &deps[index], &present) {
                model::ExpectedIssue::Missing => expected_errors += 1,
                model::ExpectedIssue::Skipped(_) => expected_warnings += 1,
                model::ExpectedIssue::Nothing => {}
            }
        }

        prop_assert_eq!(report.total_secrets, m.names.len());
        prop_assert_eq!(report.present_count, present.len());
        prop_assert_eq!(report.error_count, expected_errors, "issues: {:?}", report.issues);
        prop_assert_eq!(report.warning_count, expected_warnings, "issues: {:?}", report.issues);
        prop_assert_eq!(report.passed, expected_errors == 0);
    }
}
