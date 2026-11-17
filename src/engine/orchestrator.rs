//! Multi-provider orchestration (FR-PRV-7).
//!
//! An [`Orchestrator`] drives every provider of a stage in schema order
//! (base first through [`crate::stage::resolver::effective_providers`]).
//! `push` writes to all of them ([`Orchestrator::push_all`]); `list` and
//! `diff` see the merged view ([`Orchestrator::get_all_merged`],
//! [`Orchestrator::list_all_keys`]); `validate` reads the merged view of
//! readable providers (plan decision D2 in
//! `plans/phase-2-completion.md`). `pull` merges the readable providers
//! only — it never reads from a write-only provider.
//!
//! Later providers override earlier ones in the merged views: a child
//! stage's value wins over its base's. Write-only providers (GitHub
//! Actions) contribute masked placeholder keys so `list` and `diff` can
//! show them.
//!
//! Deviations from the proposal (`plans/proposals/phase-2-environment-featured.md`),
//! both required by "a single-provider stage behaves as before": read
//! failures are **propagated with the provider's name** rather than
//! silently skipped, and `list_all_keys` propagates for the same reason.
//! `validate` reads the merged view rather than the first readable
//! provider (decision D2; the proposal's own `multi_provider_inheritance`
//! test requires it).

use std::collections::HashMap;

use indexmap::IndexMap;

use crate::providers::traits::{ProviderError, SecretProvider, SecretValue, WriteResult};

/// Orchestrates operations across multiple providers for a single stage.
pub struct Orchestrator {
    providers: Vec<Box<dyn SecretProvider>>,
}

impl Orchestrator {
    pub fn new(providers: Vec<Box<dyn SecretProvider>>) -> Self {
        Self { providers }
    }

    pub fn provider_count(&self) -> usize {
        self.providers.len()
    }

    pub fn provider_names(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|p| p.name().to_string())
            .collect()
    }

    /// Push a secret to ALL providers. Failures are reported per provider
    /// name alongside the successes — the caller decides the exit code.
    pub async fn push_all(
        &self,
        key: &str,
        value: &str,
    ) -> Vec<(String, Result<WriteResult, ProviderError>)> {
        let mut results = Vec::new();
        for p in &self.providers {
            results.push((p.name().to_string(), p.set(key, value).await));
        }
        results
    }

    /// Pull a secret from the FIRST readable provider that has it.
    /// Write-only providers are never read.
    pub async fn pull_first(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
        for p in &self.providers {
            if !p.capabilities().can_read_values {
                continue;
            }
            if let Some(v) = p.get(key).await? {
                return Ok(Some(v));
            }
        }
        Ok(None)
    }

    /// All secrets merged across providers: later providers override
    /// earlier ones. Write-only providers contribute their keys as masked
    /// placeholders (`***`, `write_only=true` metadata) — and only where no
    /// readable provider supplied the key.
    ///
    /// A read failure is propagated with the provider's name rather than
    /// skipped (see the module docs).
    pub async fn get_all_merged(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let mut map: IndexMap<String, SecretValue> = IndexMap::new();

        for p in &self.providers {
            if !p.capabilities().can_read_values {
                // Write-only providers contribute masked keys only.
                if p.capabilities().can_list_keys {
                    let keys = p.list_keys().await.map_err(|e| named(p.name(), e))?;
                    for k in keys {
                        map.entry(k.clone()).or_insert_with(|| SecretValue {
                            key: k,
                            value: "***".into(),
                            metadata: HashMap::from([("write_only".into(), "true".into())]),
                        });
                    }
                }
                continue;
            }

            for s in p.get_all().await.map_err(|e| named(p.name(), e))? {
                map.insert(s.key.clone(), s);
            }
        }

        Ok(map.into_values().collect())
    }

    /// The merged view of the **readable** providers only (same override
    /// order). Used by `pull`: it never reads from a write-only provider.
    pub async fn get_all_merged_readable(&self) -> Result<Vec<SecretValue>, ProviderError> {
        let mut map: IndexMap<String, SecretValue> = IndexMap::new();
        for p in &self.providers {
            if !p.capabilities().can_read_values {
                continue;
            }
            for s in p.get_all().await.map_err(|e| named(p.name(), e))? {
                map.insert(s.key.clone(), s);
            }
        }
        Ok(map.into_values().collect())
    }

    /// All unique keys across all providers, sorted. Read failures are
    /// propagated with the provider's name (see the module docs).
    pub async fn list_all_keys(&self) -> Result<Vec<String>, ProviderError> {
        let mut keys = std::collections::HashSet::new();
        for p in &self.providers {
            keys.extend(p.list_keys().await.map_err(|e| named(p.name(), e))?);
        }
        let mut sorted: Vec<String> = keys.into_iter().collect();
        sorted.sort();
        Ok(sorted)
    }

    /// Health check every provider, tagged by name.
    pub async fn health_check_all(&self) -> Vec<(String, Result<(), ProviderError>)> {
        let mut results = Vec::new();
        for p in &self.providers {
            results.push((p.name().to_string(), p.health_check().await));
        }
        results
    }

    /// The first provider that can read values.
    pub fn first_readable(&self) -> Option<&dyn SecretProvider> {
        self.providers
            .iter()
            .find(|p| p.capabilities().can_read_values)
            .map(|p| p.as_ref())
    }

    /// The first provider.
    pub fn first(&self) -> Option<&dyn SecretProvider> {
        self.providers.first().map(|p| p.as_ref())
    }
}

fn named(provider: &str, e: ProviderError) -> ProviderError {
    ProviderError::Other(format!("provider '{provider}': {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::traits::{DeleteResult, ProviderCapabilities};
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory provider. `reads == false` models a write-only backend:
    /// `get`/`get_all` panic if the suite ever calls them.
    struct Stub {
        name: String,
        reads: bool,
        lists: bool,
        store: std::sync::Arc<Mutex<HashMap<String, String>>>,
    }

    impl Stub {
        fn readable(name: &str, pairs: &[(&str, &str)]) -> Self {
            Self {
                name: name.into(),
                reads: true,
                lists: true,
                store: std::sync::Arc::new(Mutex::new(
                    pairs
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                )),
            }
        }

        fn write_only(name: &str, keys: &[&str]) -> Self {
            Self {
                name: name.into(),
                reads: false,
                lists: true,
                store: std::sync::Arc::new(Mutex::new(
                    keys.iter()
                        .map(|k| (k.to_string(), "underlying".into()))
                        .collect(),
                )),
            }
        }
    }

    #[async_trait::async_trait]
    impl SecretProvider for Stub {
        fn name(&self) -> &str {
            &self.name
        }

        fn capabilities(&self) -> ProviderCapabilities {
            ProviderCapabilities {
                can_read_values: self.reads,
                can_list_keys: self.lists,
                can_delete: true,
                supports_scoping: false,
            }
        }

        async fn health_check(&self) -> Result<(), ProviderError> {
            Ok(())
        }

        async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
            assert!(self.reads, "must not read from write-only provider");
            Ok(self.store.lock().unwrap().get(key).map(|v| SecretValue {
                key: key.to_string(),
                value: v.clone(),
                metadata: HashMap::new(),
            }))
        }

        async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
            assert!(self.reads, "must not read from write-only provider");
            Ok(self
                .store
                .lock()
                .unwrap()
                .iter()
                .map(|(k, v)| SecretValue {
                    key: k.clone(),
                    value: v.clone(),
                    metadata: HashMap::new(),
                })
                .collect())
        }

        async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
            let mut store = self.store.lock().unwrap();
            let result = if store.contains_key(key) {
                WriteResult::Updated
            } else {
                WriteResult::Created
            };
            store.insert(key.to_string(), value.to_string());
            Ok(result)
        }

        async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
            self.store.lock().unwrap().remove(key);
            Ok(DeleteResult::Deleted)
        }

        async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
            Ok(self.store.lock().unwrap().contains_key(key))
        }

        async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
            let mut keys: Vec<String> = self.store.lock().unwrap().keys().cloned().collect();
            keys.sort();
            Ok(keys)
        }
    }

    fn merged_map(values: Vec<SecretValue>) -> HashMap<String, SecretValue> {
        values.into_iter().map(|s| (s.key.clone(), s)).collect()
    }

    #[tokio::test]
    async fn push_all_fans_out_to_every_provider() {
        let a = Stub::readable("a", &[]);
        let b = Stub::write_only("b", &[]);
        let store_a = a.store.clone();
        let store_b = b.store.clone();
        let orch = Orchestrator::new(vec![Box::new(a), Box::new(b)]);
        let results = orch.push_all("K", "v").await;
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, "a");
        assert_eq!(results[1].0, "b");
        assert!(results.iter().all(|(_, r)| r.is_ok()));
        assert_eq!(
            store_a.lock().unwrap().get("K").map(String::as_str),
            Some("v")
        );
        assert_eq!(
            store_b.lock().unwrap().get("K").map(String::as_str),
            Some("v")
        );
    }

    #[tokio::test]
    async fn pull_first_returns_first_readable_hit() {
        // Write-only first: its `get` must never run (the stub panics).
        let orch = Orchestrator::new(vec![
            Box::new(Stub::write_only("wo", &["K"])),
            Box::new(Stub::readable("first", &[("K", "one"), ("OTHER", "x")])),
            Box::new(Stub::readable("second", &[("K", "two")])),
        ]);
        let hit = orch.pull_first("K").await.unwrap().unwrap();
        assert_eq!(hit.value, "one");
        // Skips readable providers that do not have the key.
        let only_second = orch.pull_first("ONLY_SECOND");
        assert!(only_second.await.unwrap().is_none());
        let orch2 = Orchestrator::new(vec![
            Box::new(Stub::readable("first", &[])),
            Box::new(Stub::readable("second", &[("K", "two")])),
        ]);
        assert_eq!(orch2.pull_first("K").await.unwrap().unwrap().value, "two");
    }

    #[tokio::test]
    async fn get_all_merged_later_overrides_earlier() {
        let orch = Orchestrator::new(vec![
            Box::new(Stub::readable(
                "base",
                &[("SHARED", "from_base"), ("BASE_ONLY", "b")],
            )),
            Box::new(Stub::readable(
                "child",
                &[("SHARED", "from_child"), ("CHILD_ONLY", "c")],
            )),
        ]);
        let merged = merged_map(orch.get_all_merged().await.unwrap());
        assert_eq!(merged["SHARED"].value, "from_child");
        assert_eq!(merged["BASE_ONLY"].value, "b");
        assert_eq!(merged["CHILD_ONLY"].value, "c");
    }

    #[tokio::test]
    async fn get_all_merged_masks_write_only_keys() {
        let orch = Orchestrator::new(vec![
            Box::new(Stub::write_only("wo", &["GHA_ONLY", "ALSO_REAL"])),
            Box::new(Stub::readable(
                "env",
                &[("ALSO_REAL", "real"), ("ENV_ONLY", "e")],
            )),
        ]);
        let merged = merged_map(orch.get_all_merged().await.unwrap());
        // Write-only-only key: masked placeholder, never the underlying value.
        assert_eq!(merged["GHA_ONLY"].value, "***");
        assert_eq!(
            merged["GHA_ONLY"]
                .metadata
                .get("write_only")
                .map(String::as_str),
            Some("true")
        );
        // A readable provider's real value wins over the placeholder.
        assert_eq!(merged["ALSO_REAL"].value, "real");
        assert_eq!(merged["ENV_ONLY"].value, "e");
    }

    #[tokio::test]
    async fn get_all_merged_readable_skips_write_only_entirely() {
        let orch = Orchestrator::new(vec![
            Box::new(Stub::write_only("wo", &["GHA_ONLY"])),
            Box::new(Stub::readable("env", &[("K", "v")])),
        ]);
        // The write-only stub panics on reads: reaching here at all proves
        // `pull`'s view never touches it.
        let merged = merged_map(orch.get_all_merged_readable().await.unwrap());
        assert_eq!(merged.len(), 1);
        assert_eq!(merged["K"].value, "v");
    }

    #[tokio::test]
    async fn list_all_keys_unions_and_sorts() {
        let orch = Orchestrator::new(vec![
            Box::new(Stub::readable("a", &[("Z", "1"), ("M", "2")])),
            Box::new(Stub::write_only("b", &["A", "M"])),
        ]);
        assert_eq!(orch.list_all_keys().await.unwrap(), vec!["A", "M", "Z"]);
    }

    #[tokio::test]
    async fn health_check_all_reports_by_name() {
        let orch = Orchestrator::new(vec![
            Box::new(Stub::readable("a", &[])),
            Box::new(Stub::write_only("b", &[])),
        ]);
        let results = orch.health_check_all().await;
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, "a");
        assert!(results.iter().all(|(_, r)| r.is_ok()));
    }
}
