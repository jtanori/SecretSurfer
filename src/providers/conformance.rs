//! Shared behavioral test suite for provider implementations.
//!
//! Every provider must pass the same contract so that `push`/`pull`/`diff`
//! behave identically no matter the backend. Call [`run_suite`] from each
//! provider's `#[cfg(test)]` module.
//!
//! Write-only providers (GitHub Actions, `values_readable() == false`) do
//! **not** implement this suite: `get` returns a masked placeholder by
//! design, so value round-trip assertions cannot hold. They must instead
//! prove presence semantics (`exists`, `list_keys`, `delete`) and
//! encryption-on-the-wire with a mock HTTP layer — see
//! `src/providers/github_actions.rs` tests.
//!
//! ```ignore
//! #[tokio::test]
//! async fn passes_conformance_suite() {
//!     let provider = EnvFileProvider::new(temp_path, true);
//!     crate::providers::conformance::run_suite(&provider).await;
//! }
//! ```

use super::traits::*;

pub async fn run_suite(p: &dyn SecretProvider) {
    conformance_health_check(p).await;
    conformance_set_get_update(p).await;
    conformance_exists(p).await;
    conformance_list_keys(p).await;
    conformance_delete(p).await;
    conformance_special_characters(p).await;
}

async fn conformance_health_check(p: &dyn SecretProvider) {
    p.health_check().await.expect("health_check should succeed");
}

async fn conformance_set_get_update(p: &dyn SecretProvider) {
    let key = test_key("SET");

    let created = p.set(&key, "hello").await.expect("set should succeed");
    assert_eq!(created, WriteResult::Created, "first set should be Created");

    let value = p
        .get(&key)
        .await
        .expect("get should succeed")
        .expect("get should return the value we just set");
    assert_eq!(value.value, "hello");

    let updated = p.set(&key, "world").await.expect("update should succeed");
    assert_eq!(
        updated,
        WriteResult::Updated,
        "second set should be Updated"
    );
    assert_eq!(p.get(&key).await.unwrap().unwrap().value, "world");

    let _ = p.delete(&key).await;
}

async fn conformance_exists(p: &dyn SecretProvider) {
    let key = test_key("EXS");
    assert!(
        !p.exists(&key).await.unwrap(),
        "absent key must report false"
    );
    p.set(&key, "value").await.unwrap();
    assert!(
        p.exists(&key).await.unwrap(),
        "present key must report true"
    );
    let _ = p.delete(&key).await;
}

async fn conformance_list_keys(p: &dyn SecretProvider) {
    let key = test_key("LST");
    p.set(&key, "value").await.unwrap();
    let keys = p.list_keys().await.unwrap();
    assert!(keys.contains(&key), "list_keys must include the new key");
    let _ = p.delete(&key).await;
}

async fn conformance_delete(p: &dyn SecretProvider) {
    let key = test_key("DEL");
    p.set(&key, "value").await.unwrap();
    assert_eq!(p.delete(&key).await.unwrap(), DeleteResult::Deleted);
    assert!(
        !p.exists(&key).await.unwrap(),
        "key must be gone after delete"
    );
    assert_eq!(p.delete(&key).await.unwrap(), DeleteResult::NotFound);
}

async fn conformance_special_characters(p: &dyn SecretProvider) {
    let key = test_key("SPC");
    let value = "space separated # hash = equals 'quote' \"double\"";
    p.set(&key, value).await.expect("set should succeed");
    let got = p
        .get(&key)
        .await
        .expect("get should succeed")
        .expect("get should return the value");
    assert_eq!(got.value, value, "value must survive the round trip");
    let _ = p.delete(&key).await;
}

fn test_key(tag: &str) -> String {
    format!(
        "CONF_{}_{}",
        tag,
        uuid::Uuid::new_v4().simple().to_string().to_uppercase()
    )
}
