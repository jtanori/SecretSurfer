//! Shared behavioral test suite for provider implementations.
//!
//! Every provider must pass the same contract so that `push`/`pull`/`diff`
//! behave identically no matter the backend. Call [`run_suite`] from each
//! provider's `#[cfg(test)]` module; it is **capability-gated** (FR-PRV-9):
//! each provider runs the checks its [`ProviderCapabilities`] declare and
//! nothing else, and the suite returns its failures instead of panicking, so
//! every provider can run the checks that apply to it.
//!
//! | Check | Requires |
//! |---|---|
//! | health check, set semantics (`Created`/`Updated`), `exists` | always |
//! | value round trip, special characters | `can_read_values` |
//! | `list_keys` | `can_list_keys` |
//! | `delete` | `can_delete` |
//!
//! Write-only providers (GitHub Actions, `can_read_values == false`) skip
//! the round-trip checks: `get` returns a masked placeholder by design.
//! They still prove presence semantics (`exists`, `list_keys`, `delete`)
//! here or — where a network layer is involved — with a mock HTTP server,
//! see `src/providers/github_actions.rs` tests.
//!
//! ```ignore
//! #[tokio::test]
//! async fn passes_conformance_suite() {
//!     let provider = EnvFileProvider::new(temp_path, true);
//!     let failures = crate::providers::conformance::run_suite(&provider).await;
//!     assert!(failures.is_empty(), "{failures:#?}");
//! }
//! ```

use super::traits::*;

/// Run every check that `p`'s capabilities declare. Returns one line per
/// failure; an empty vector means the provider conforms.
pub async fn run_suite(p: &dyn SecretProvider) -> Vec<String> {
    let caps = p.capabilities();
    let mut failures = Vec::new();
    failures.extend(conformance_health_check(p).await);
    failures.extend(conformance_set_semantics(p).await);
    if caps.can_read_values {
        failures.extend(conformance_get_roundtrip(p).await);
        failures.extend(conformance_special_characters(p).await);
    }
    failures.extend(conformance_exists(p).await);
    if caps.can_list_keys {
        failures.extend(conformance_list_keys(p).await);
    }
    if caps.can_delete {
        failures.extend(conformance_delete(p).await);
    }
    failures
}

/// Best-effort cleanup; only for providers that declare `can_delete`.
async fn cleanup(p: &dyn SecretProvider, key: &str) {
    if p.capabilities().can_delete {
        let _ = p.delete(key).await;
    }
}

async fn conformance_health_check(p: &dyn SecretProvider) -> Vec<String> {
    match p.health_check().await {
        Ok(()) => vec![],
        Err(e) => vec![format!("health_check: should succeed, got {e}")],
    }
}

/// The write-result contract, without reading values back.
async fn conformance_set_semantics(p: &dyn SecretProvider) -> Vec<String> {
    let key = test_key("SET");
    let mut out = Vec::new();
    match p.set(&key, "hello").await {
        Ok(WriteResult::Created) => {}
        Ok(other) => out.push(format!(
            "set_semantics: first set should be Created, got {other}"
        )),
        Err(e) => out.push(format!("set_semantics: first set should succeed, got {e}")),
    }
    match p.set(&key, "world").await {
        Ok(WriteResult::Updated) => {}
        Ok(other) => out.push(format!(
            "set_semantics: second set should be Updated, got {other}"
        )),
        Err(e) => out.push(format!("set_semantics: second set should succeed, got {e}")),
    }
    cleanup(p, &key).await;
    out
}

/// Values written must come back unchanged.
async fn conformance_get_roundtrip(p: &dyn SecretProvider) -> Vec<String> {
    let key = test_key("GET");
    let mut out = Vec::new();
    if let Err(e) = p.set(&key, "hello").await {
        out.push(format!("get_roundtrip: set should succeed, got {e}"));
        return out;
    }
    match p.get(&key).await {
        Ok(Some(v)) if v.value == "hello" => {}
        Ok(Some(v)) => out.push(format!(
            "get_roundtrip: get must return the value we just set, got {:?}",
            v.value
        )),
        Ok(None) => {
            out.push("get_roundtrip: get must return the value we just set, got None".into())
        }
        Err(e) => out.push(format!("get_roundtrip: get should succeed, got {e}")),
    }
    if let Err(e) = p.set(&key, "world").await {
        out.push(format!("get_roundtrip: update should succeed, got {e}"));
    } else {
        match p.get(&key).await {
            Ok(Some(v)) if v.value == "world" => {}
            Ok(Some(v)) => out.push(format!(
                "get_roundtrip: get must return the updated value, got {:?}",
                v.value
            )),
            Ok(None) => {
                out.push("get_roundtrip: get must return the updated value, got None".into())
            }
            Err(e) => out.push(format!("get_roundtrip: get should succeed, got {e}")),
        }
    }
    cleanup(p, &key).await;
    out
}

async fn conformance_exists(p: &dyn SecretProvider) -> Vec<String> {
    let key = test_key("EXS");
    let mut out = Vec::new();
    match p.exists(&key).await {
        Ok(false) => {}
        Ok(true) => out.push("exists: absent key must report false".into()),
        Err(e) => out.push(format!("exists: absent key check should succeed, got {e}")),
    }
    if let Err(e) = p.set(&key, "value").await {
        out.push(format!("exists: set should succeed, got {e}"));
    } else {
        match p.exists(&key).await {
            Ok(true) => {}
            Ok(false) => out.push("exists: present key must report true".into()),
            Err(e) => out.push(format!("exists: present key check should succeed, got {e}")),
        }
    }
    cleanup(p, &key).await;
    out
}

async fn conformance_list_keys(p: &dyn SecretProvider) -> Vec<String> {
    let key = test_key("LST");
    let mut out = Vec::new();
    if let Err(e) = p.set(&key, "value").await {
        out.push(format!("list_keys: set should succeed, got {e}"));
        return out;
    }
    match p.list_keys().await {
        Ok(keys) if keys.contains(&key) => {}
        Ok(keys) => out.push(format!(
            "list_keys: must include the new key {key:?}, got {keys:?}"
        )),
        Err(e) => out.push(format!("list_keys: should succeed, got {e}")),
    }
    cleanup(p, &key).await;
    out
}

async fn conformance_delete(p: &dyn SecretProvider) -> Vec<String> {
    let key = test_key("DEL");
    let mut out = Vec::new();
    if let Err(e) = p.set(&key, "value").await {
        out.push(format!("delete: set should succeed, got {e}"));
        return out;
    }
    match p.delete(&key).await {
        Ok(DeleteResult::Deleted) => {}
        Ok(other) => out.push(format!(
            "delete: delete of a present key should be Deleted, got {other:?}"
        )),
        Err(e) => out.push(format!("delete: delete should succeed, got {e}")),
    }
    match p.exists(&key).await {
        Ok(false) => {}
        Ok(true) => out.push("delete: key must be gone after delete".into()),
        Err(e) => out.push(format!(
            "delete: post-delete exists check should succeed, got {e}"
        )),
    }
    match p.delete(&key).await {
        Ok(DeleteResult::NotFound) => {}
        Ok(other) => out.push(format!(
            "delete: second delete should be NotFound, got {other:?}"
        )),
        Err(e) => out.push(format!("delete: second delete should succeed, got {e}")),
    }
    out
}

/// Values with whitespace, quotes and comment characters must survive the
/// round trip (the hardening of #17).
async fn conformance_special_characters(p: &dyn SecretProvider) -> Vec<String> {
    let key = test_key("SPC");
    let value = "space separated # hash = equals 'quote' \"double\"";
    let mut out = Vec::new();
    if let Err(e) = p.set(&key, value).await {
        out.push(format!("special_characters: set should succeed, got {e}"));
        return out;
    }
    match p.get(&key).await {
        Ok(Some(v)) if v.value == value => {}
        Ok(Some(v)) => out.push(format!(
            "special_characters: value must survive the round trip, got {:?}",
            v.value
        )),
        Ok(None) => out.push("special_characters: get must return the value, got None".into()),
        Err(e) => out.push(format!("special_characters: get should succeed, got {e}")),
    }
    cleanup(p, &key).await;
    out
}

fn test_key(tag: &str) -> String {
    format!(
        "CONF_{}_{}",
        tag,
        uuid::Uuid::new_v4().simple().to_string().to_uppercase()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory provider that panics on any call its declared capabilities
    /// do not cover, so an empty failure list proves the suite skipped what
    /// it must skip.
    struct Stub {
        caps: ProviderCapabilities,
        corrupt_get: bool,
        store: Mutex<HashMap<String, String>>,
    }

    impl Stub {
        fn new(caps: ProviderCapabilities) -> Self {
            Self {
                caps,
                corrupt_get: false,
                store: Mutex::new(HashMap::new()),
            }
        }

        fn corrupt() -> Self {
            let caps = ProviderCapabilities {
                can_read_values: true,
                can_list_keys: true,
                can_delete: true,
                supports_scoping: false,
            };
            Self {
                caps,
                corrupt_get: true,
                store: Mutex::new(HashMap::new()),
            }
        }
    }

    #[async_trait]
    impl SecretProvider for Stub {
        fn name(&self) -> &str {
            "stub"
        }

        fn capabilities(&self) -> ProviderCapabilities {
            self.caps
        }

        async fn health_check(&self) -> Result<(), ProviderError> {
            Ok(())
        }

        async fn get(&self, key: &str) -> Result<Option<SecretValue>, ProviderError> {
            assert!(self.caps.can_read_values, "suite must not call get");
            let v = self.store.lock().unwrap().get(key).cloned();
            Ok(v.map(|mut value| {
                if self.corrupt_get {
                    value = "corrupted".into();
                }
                SecretValue {
                    key: key.to_string(),
                    value,
                    metadata: HashMap::new(),
                }
            }))
        }

        async fn get_all(&self) -> Result<Vec<SecretValue>, ProviderError> {
            assert!(self.caps.can_read_values, "suite must not call get_all");
            Ok(vec![])
        }

        async fn set(&self, key: &str, value: &str) -> Result<WriteResult, ProviderError> {
            let mut store = self.store.lock().unwrap();
            let r = if store.insert(key.to_string(), value.to_string()).is_some() {
                WriteResult::Updated
            } else {
                WriteResult::Created
            };
            Ok(r)
        }

        async fn delete(&self, key: &str) -> Result<DeleteResult, ProviderError> {
            assert!(self.caps.can_delete, "suite must not call delete");
            Ok(if self.store.lock().unwrap().remove(key).is_some() {
                DeleteResult::Deleted
            } else {
                DeleteResult::NotFound
            })
        }

        async fn exists(&self, key: &str) -> Result<bool, ProviderError> {
            Ok(self.store.lock().unwrap().contains_key(key))
        }

        async fn list_keys(&self) -> Result<Vec<String>, ProviderError> {
            assert!(self.caps.can_list_keys, "suite must not call list_keys");
            Ok(self.store.lock().unwrap().keys().cloned().collect())
        }
    }

    #[tokio::test]
    async fn full_capabilities_pass() {
        let stub = Stub::new(ProviderCapabilities {
            can_read_values: true,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: false,
        });
        let failures = run_suite(&stub).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[tokio::test]
    async fn write_only_skips_value_checks() {
        // get/get_all panic when called; the suite must not call them.
        let stub = Stub::new(ProviderCapabilities {
            can_read_values: false,
            can_list_keys: true,
            can_delete: true,
            supports_scoping: true,
        });
        let failures = run_suite(&stub).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[tokio::test]
    async fn no_delete_skips_delete_checks() {
        // delete panics when called; the suite must not call it, not even
        // for cleanup.
        let stub = Stub::new(ProviderCapabilities {
            can_read_values: true,
            can_list_keys: false,
            can_delete: false,
            supports_scoping: false,
        });
        let failures = run_suite(&stub).await;
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[tokio::test]
    async fn failures_are_returned_not_panics() {
        let stub = Stub::corrupt();
        let failures = run_suite(&stub).await;
        assert!(!failures.is_empty(), "a broken round trip must be reported");
        assert!(
            failures.iter().any(|f| f.contains("get_roundtrip")),
            "{failures:#?}"
        );
    }
}
