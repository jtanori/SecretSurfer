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
    /// readable provider supplied the key. A masked placeholder never
    /// overrides a readable value (review 6946832606): a later provider's
    /// withheld record must not erase an earlier provider's real value in
    /// the general merged view (`list`, `validate`).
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
                if crate::providers::is_mask_placeholder(&s.value)
                    && map.get(&s.key).is_some_and(|existing| {
                        !crate::providers::is_mask_placeholder(&existing.value)
                    })
                {
                    continue;
                }
                map.insert(s.key.clone(), s);
            }
        }

        Ok(map.into_values().collect())
    }

    /// The merged view of the **readable** providers only (same override
    /// order), split into (readable, withheld). Used by `pull`: it never
    /// reads from a write-only provider, and it never writes a value the
    /// backend withholds — those entries carry only a masked placeholder
    /// (`****`), which is not a secret value and must not reach a file a
    /// later `push` would send back over the real secret.
    ///
    /// A withheld entry never overrides a readable one for the same key
    /// (review 6940896610, G2): one withholding provider must not erase
    /// another provider's readable value. A readable entry evicts an
    /// earlier withheld entry; only keys with no readable source anywhere
    /// are reported as withheld. Each entry is stamped with the `provider`
    /// metadata the `pull` warning names (G3).
    pub async fn get_all_merged_readable_and_withheld(
        &self,
    ) -> Result<(Vec<SecretValue>, Vec<SecretValue>), ProviderError> {
        let mut readable: IndexMap<String, SecretValue> = IndexMap::new();
        let mut withheld: IndexMap<String, SecretValue> = IndexMap::new();
        for p in &self.providers {
            if !p.capabilities().can_read_values {
                continue;
            }
            for mut s in p.get_all().await.map_err(|e| named(p.name(), e))? {
                s.metadata
                    .insert("provider".to_string(), p.name().to_string());
                if is_withheld(&s) {
                    if !readable.contains_key(&s.key) {
                        withheld.insert(s.key.clone(), s);
                    }
                } else {
                    withheld.shift_remove(&s.key);
                    readable.insert(s.key.clone(), s);
                }
            }
        }
        Ok((
            readable.into_values().collect(),
            withheld.into_values().collect(),
        ))
    }

    /// The merged readable view without the withheld entries (thin
    /// wrapper; callers that do not need the withheld half use this).
    pub async fn get_all_merged_readable(&self) -> Result<Vec<SecretValue>, ProviderError> {
        Ok(self.get_all_merged_readable_and_withheld().await?.0)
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

/// A merged entry whose value the backend withholds: it carries only the
/// masked placeholder. Keyed on the `masked`/`write_only` metadata that
/// providers set on such entries (see `github_actions`, `vercel`), and —
/// the frozen invariant, "mask text is never a value anywhere" — on the
/// value itself: an entry that is only mask text is withheld no matter
/// which provider produced it.
fn is_withheld(s: &SecretValue) -> bool {
    crate::providers::is_mask_placeholder(&s.value)
        || s.metadata.get("masked").map(String::as_str) == Some("true")
        || s.metadata.get("write_only").map(String::as_str) == Some("true")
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
    /// `get`/`get_all` panic if the suite ever calls them. `withheld` keys
    /// model a readable provider whose backend withholds some values
    /// (Vercel `sensitive` records): they come back as masked placeholders.
    struct Stub {
        name: String,
        reads: bool,
        lists: bool,
        store: std::sync::Arc<Mutex<HashMap<String, String>>>,
        withheld: Vec<String>,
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
                withheld: Vec::new(),
            }
        }

        fn readable_with_withheld(name: &str, pairs: &[(&str, &str)], withheld: &[&str]) -> Self {
            let mut s = Self::readable(name, pairs);
            s.withheld = withheld.iter().map(|k| k.to_string()).collect();
            s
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
                withheld: Vec::new(),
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
                .map(|(k, v)| {
                    if self.withheld.iter().any(|w| w == k) {
                        SecretValue {
                            key: k.clone(),
                            value: "****".to_string(),
                            metadata: HashMap::from([
                                ("masked".to_string(), "true".to_string()),
                                ("write_only".to_string(), "true".to_string()),
                            ]),
                        }
                    } else {
                        SecretValue {
                            key: k.clone(),
                            value: v.clone(),
                            metadata: HashMap::new(),
                        }
                    }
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
    async fn get_all_merged_readable_skips_withheld_values() {
        // A readable provider that withholds one value (Vercel `sensitive`):
        // the withheld entry must never appear in the readable half —
        // `pull` writes that half to a file a later `push` would send back.
        let orch = Orchestrator::new(vec![Box::new(Stub::readable_with_withheld(
            "vercel",
            &[("PLAIN", "readable"), ("WITHHELD", "real-secret")],
            &["WITHHELD"],
        ))]);
        let (readable, withheld) = orch.get_all_merged_readable_and_withheld().await.unwrap();
        let readable = merged_map(readable);
        assert_eq!(readable.len(), 1);
        assert_eq!(readable["PLAIN"].value, "readable");
        assert_eq!(withheld.len(), 1);
        assert_eq!(withheld[0].key, "WITHHELD");
        // The wrapper keeps the old contract for other callers.
        let wrapped = merged_map(orch.get_all_merged_readable().await.unwrap());
        assert_eq!(wrapped.len(), 1);
    }

    #[tokio::test]
    async fn a_withheld_entry_does_not_erase_an_earlier_readable_value() {
        // Review 6940896610, G2: one withholding provider must not veto a
        // readable value another provider already holds for the same key.
        let orch = Orchestrator::new(vec![
            Box::new(Stub::readable("env", &[("SHARED", "local-copy")])),
            Box::new(Stub::readable_with_withheld(
                "vercel",
                &[("SHARED", "real-secret")],
                &["SHARED"],
            )),
        ]);
        let (readable, withheld) = orch.get_all_merged_readable_and_withheld().await.unwrap();
        let readable = merged_map(readable);
        assert_eq!(readable.len(), 1);
        assert_eq!(
            readable["SHARED"].value, "local-copy",
            "the readable value must survive a later withholding provider"
        );
        assert!(
            withheld.is_empty(),
            "nothing is withheld here: {withheld:?}"
        );
        // G3: entries carry the provider name the pull warning prints.
        assert_eq!(
            readable["SHARED"]
                .metadata
                .get("provider")
                .map(String::as_str),
            Some("env")
        );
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
