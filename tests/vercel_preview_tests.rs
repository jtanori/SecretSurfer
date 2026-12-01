//! The new previewed Vercel mutation path uses mock servers only.
use secretweaver::providers::{
    traits::{DeleteResult, WriteResult},
    vercel::{MutationAction, VercelProvider},
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, Request, ResponseTemplate,
};

fn provider(server: &MockServer, targets: &[&str]) -> VercelProvider {
    let token_name = format!("SW_TEST_TOKEN_{}", uuid::Uuid::new_v4().simple());
    std::env::set_var(&token_name, "synthetic-test-token");
    let p = VercelProvider::new(
        "prj_test",
        None,
        targets.iter().map(|t| t.to_string()).collect(),
        &token_name,
    )
    .unwrap()
    .with_api_base(&server.uri());
    std::env::remove_var(token_name);
    p
}

fn record(id: &str, targets: &[&str]) -> Value {
    json!({"id":id,"key":"KEY","target":targets,"type":"sensitive","value":"synthetic-value-must-not-leak"})
}

async fn list(server: &MockServer, body: Value) {
    Mock::given(method("GET"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn retarget_requires_two_confirmations_and_preserves_protection() {
    let server = MockServer::start().await;
    list(&server, json!({"envs":[record("e1", &["production"])]})).await;
    Mock::given(method("PATCH"))
        .and(path("/v9/projects/prj_test/env/e1"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let p = provider(&server, &["preview"]);
    let preview = p.preview_write("KEY").await.unwrap();
    assert_eq!(preview.action(), MutationAction::Retarget);
    assert_eq!(preview.current_targets(), ["production"]);
    assert_eq!(preview.requested_targets(), ["preview"]);
    assert!(!format!("{preview:?}").contains("synthetic-value"));
    assert!(p
        .apply_previewed_write(preview, "replacement", true, false)
        .await
        .is_err());
    let preview = p.preview_write("KEY").await.unwrap();
    assert!(p
        .apply_previewed_write(preview, "replacement", false, true)
        .await
        .is_err());
    let preview = p.preview_write("KEY").await.unwrap();
    assert_eq!(
        p.apply_previewed_write(preview, "replacement", true, true)
            .await
            .unwrap(),
        WriteResult::Updated
    );
    let requests = server.received_requests().await.unwrap();
    let patch = requests
        .iter()
        .find(|r| r.method.as_str() == "PATCH")
        .unwrap();
    let body: Value = serde_json::from_slice(&patch.body).unwrap();
    assert_eq!(body["type"], "sensitive");
    assert_eq!(body["target"], json!(["preview"]));
    assert!(!requests.iter().any(|r| r.method.as_str() == "DELETE"));
}

#[tokio::test]
async fn delete_shows_all_targets_and_refuses_impact_outside_scope() {
    let server = MockServer::start().await;
    list(
        &server,
        json!({"envs":[record("e1", &["production", "preview"])]}),
    )
    .await;
    Mock::given(method("DELETE"))
        .and(path("/v9/projects/prj_test/env/e1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let narrow = provider(&server, &["production"]);
    let preview = narrow.preview_delete("KEY").await.unwrap();
    assert_eq!(preview.action(), MutationAction::Delete);
    assert_eq!(preview.current_targets(), ["preview", "production"]);
    assert!(narrow.apply_previewed_delete(preview, true).await.is_err());
    let wide = provider(&server, &["production", "preview"]);
    let preview = wide.preview_delete("KEY").await.unwrap();
    assert!(wide.apply_previewed_delete(preview, false).await.is_err());
    let preview = wide.preview_delete("KEY").await.unwrap();
    assert_eq!(
        wide.apply_previewed_delete(preview, true).await.unwrap(),
        DeleteResult::Deleted
    );
}

#[tokio::test]
async fn changed_record_between_preview_and_mutation_fails_closed() {
    let server = MockServer::start().await;
    let count = Arc::new(AtomicUsize::new(0));
    let observed = count.clone();
    Mock::given(method("GET"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(move |_req: &Request| {
            let targets = if observed.fetch_add(1, Ordering::SeqCst) == 0 {
                vec!["production"]
            } else {
                vec!["production", "preview"]
            };
            ResponseTemplate::new(200).set_body_json(json!({"envs":[record("e1", &targets)]}))
        })
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let p = provider(&server, &["production"]);
    let preview = p.preview_write("KEY").await.unwrap();
    assert_eq!(preview.action(), MutationAction::Update);
    assert!(p
        .apply_previewed_write(preview, "replacement", true, false)
        .await
        .is_err());
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn stale_deletion_and_late_creation_never_mutate() {
    for delete in [true, false] {
        let server = MockServer::start().await;
        let counter = Arc::new(AtomicUsize::new(0));
        let observed = counter.clone();
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(move |_req: &Request| {
                let first = observed.fetch_add(1, Ordering::SeqCst) == 0;
                let records = if delete {
                    if first {
                        vec![record("old-id", &["production"])]
                    } else {
                        vec![record("new-id", &["production"])]
                    }
                } else if first {
                    vec![]
                } else {
                    vec![record("new-id", &["production"])]
                };
                ResponseTemplate::new(200).set_body_json(json!({"envs":records}))
            })
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(201))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .respond_with(ResponseTemplate::new(204))
            .expect(0)
            .mount(&server)
            .await;
        let p = provider(&server, &["production"]);
        if delete {
            let preview = p.preview_delete("KEY").await.unwrap();
            assert!(p.apply_previewed_delete(preview, true).await.is_err());
        } else {
            let preview = p.preview_write("KEY").await.unwrap();
            assert!(p
                .apply_previewed_write(preview, "replacement", true, false)
                .await
                .is_err());
        }
        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }
}

#[tokio::test]
async fn incomplete_or_ambiguous_remote_metadata_never_implies_absence() {
    for body in [
        json!({"envs":[], "has_next_page":true}),
        json!({"envs":[{"id":"e1","key":"KEY","target":null,"type":"sensitive"}]}),
        json!({"envs":[{"id":"e1","key":"KEY","target":["production"],"type":"future-type"}]}),
        json!({"envs":[record("e1", &["production"]), record("e2", &["production", "preview"])]}),
        json!({"envs":[record("e1", &["production"]), record("e2", &["preview"])]}),
        json!({"envs":[record("e1", &["production"]), {"id":"e1","key":"OTHER","target":["preview"],"type":"sensitive"}]}),
        json!({"envs":[{"id":"e1","key":"KEY","target":["preview"],"type":"sensitive","gitBranch":"branch"}]}),
    ] {
        let server = MockServer::start().await;
        list(&server, body).await;
        let p = provider(&server, &["development"]);
        assert!(p.preview_write("KEY").await.is_err());
        assert!(p.preview_delete("KEY").await.is_err());
        assert!(server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET"));
    }
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403).set_body_string("sensitive-server-text"))
        .mount(&server)
        .await;
    let p = provider(&server, &["production"]);
    let err = p.preview_write("KEY").await.unwrap_err().to_string();
    assert!(!err.contains("sensitive-server-text"));
}

#[tokio::test]
async fn create_masks_and_cross_instance_previews_are_safe() {
    let server = MockServer::start().await;
    list(&server, json!({"envs":[]})).await;
    Mock::given(method("POST"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&server)
        .await;
    let p = provider(&server, &["production"]);
    let other = provider(&server, &["production"]);
    let preview = p.preview_write("KEY").await.unwrap();
    assert!(other
        .apply_previewed_write(preview, "replacement", true, false)
        .await
        .is_err());
    let preview = p.preview_write("KEY").await.unwrap();
    assert!(p
        .apply_previewed_write(preview, "****", true, false)
        .await
        .is_err());
    let preview = p.preview_write("KEY").await.unwrap();
    assert_eq!(preview.action(), MutationAction::Create);
    assert_eq!(
        p.apply_previewed_write(preview, "replacement", true, false)
            .await
            .unwrap(),
        WriteResult::Created
    );
}
