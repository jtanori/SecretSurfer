use secretweaver::providers::{
    github_actions::GitHubActionsProvider, traits::SecretProvider, vercel::VercelProvider,
};
use serde_json::json;
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};

fn github(server: &MockServer) -> GitHubActionsProvider {
    GitHubActionsProvider::new("org/repo", Some("production".into()), "synthetic-token")
        .unwrap()
        .with_api_base(&server.uri())
}
fn vercel(server: &MockServer) -> VercelProvider {
    // This test-only environment variable has a fixed synthetic value across tests.
    std::env::set_var("TEST_DISCOVER_VERCEL", "synthetic-token");
    VercelProvider::new(
        "prj_test",
        Some("team_test".into()),
        vec!["production".into(), "preview".into()],
        "TEST_DISCOVER_VERCEL",
    )
    .unwrap()
    .with_api_base(&server.uri())
}

#[tokio::test]
async fn github_discovery_lists_exact_selected_scope_and_raw_provider_names() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/actions/secrets"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"total_count":2,"secrets":[{"name":"Z_KEY"},{"name":"A_KEY"}]}),
            ),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/environments/production/secrets"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"total_count":1,"secrets":[{"name":"ENV_KEY"}]})),
        )
        .mount(&server)
        .await;
    let p = github(&server);
    assert_eq!(
        p.discover_names("repository").await.unwrap(),
        ["A_KEY", "Z_KEY"]
    );
    assert_eq!(p.discover_names("environment").await.unwrap(), ["ENV_KEY"]);
    assert!(p.discover_names("bad").await.is_err());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|r| r.method.as_str() == "GET"));
}

#[tokio::test]
async fn github_discovery_refuses_partial_duplicate_and_bad_names() {
    for response in [
        json!({"total_count":2,"secrets":[{"name":"ONLY"}]}),
        json!({"total_count":2,"secrets":[{"name":"DUP"},{"name":"dup"}]}),
        json!({"total_count":1,"secrets":[{"name":"bad\nsecret-value"}]}),
        json!({"secrets":[{"name":null}]}),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/org/repo/actions/secrets"))
            .respond_with(ResponseTemplate::new(200).set_body_json(response))
            .mount(&server)
            .await;
        assert!(github(&server).discover_names("repository").await.is_err());
    }
}

#[tokio::test]
async fn vercel_discovery_filters_target_and_excludes_branch_records() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"envs":[
            {"id":"1","key":"A","target":["production"],"value":"synthetic-private"},
            {"id":"2","key":"B","target":["preview"],"value":"synthetic-private-2"},
            {"id":"3","key":"BRANCH","target":["production"],"gitBranch":"feature"},
            {"id":"4","key":"BOTH","target":["production","preview"]}
        ]})))
        .mount(&server)
        .await;
    let p = vercel(&server);
    assert_eq!(p.discover_names("production").await.unwrap(), ["A", "BOTH"]);
    assert_eq!(p.discover_names("preview").await.unwrap(), ["B", "BOTH"]);
    assert!(p.discover_names("development").await.is_err());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests
        .iter()
        .all(|r| r.url.query().unwrap().contains("teamId=team_test")));
}

#[tokio::test]
async fn vercel_discovery_refuses_unknown_partial_and_ambiguous_metadata() {
    for response in [
        json!({"envs":[],"pagination":{"next":123}}),
        json!({"envs":[{"id":"1","key":"A","target":null}]}),
        json!({"envs":[{"id":"1","key":"A","target":["future"]}]}),
        json!({"envs":[{"id":"1","key":"A","target":["production","production"]}]}),
        json!({"envs":[{"id":"1","key":"A","target":["production"]},{"id":"2","key":"A","target":["production"]}]}),
        json!({"envs":[{"id":"1","key":"A","target":["production"]},{"id":"1","key":"B","target":["preview"]}]}),
        json!({"envs":[{"id":"1","key":"bad value","target":["production"]}]}),
        json!({"envs":[{"id":"1","key":"A","target":["production"],"gitBranch":true}]}),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v10/projects/prj_test/env"))
            .respond_with(ResponseTemplate::new(200).set_body_json(response))
            .mount(&server)
            .await;
        assert!(vercel(&server).discover_names("production").await.is_err());
    }
}

#[tokio::test]
async fn redirects_never_forward_credentials_to_other_endpoint() {
    let source = MockServer::start().await;
    let sink = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/actions/secrets"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("Location", format!("{}/stolen", sink.uri())),
        )
        .mount(&source)
        .await;
    Mock::given(method("GET"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(
            ResponseTemplate::new(307).insert_header("Location", format!("{}/stolen", sink.uri())),
        )
        .mount(&source)
        .await;
    assert!(github(&source).discover_names("repository").await.is_err());
    assert!(vercel(&source).discover_names("production").await.is_err());
    assert_eq!(source.received_requests().await.unwrap().len(), 2);
    assert!(sink.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn oversized_remote_collections_fail_without_echoing_response_body() {
    let server = MockServer::start().await;
    let large = "synthetic_sensitive_payload".repeat(400_000);
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/actions/secrets"))
        .respond_with(ResponseTemplate::new(200).set_body_string(large.clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(ResponseTemplate::new(200).set_body_string(large))
        .mount(&server)
        .await;
    for error in [
        github(&server)
            .discover_names("repository")
            .await
            .unwrap_err(),
        vercel(&server)
            .discover_names("production")
            .await
            .unwrap_err(),
    ] {
        let text = error.to_string();
        assert!(text.contains("too large"));
        assert!(!text.contains("synthetic_sensitive_payload"));
    }
}

#[tokio::test]
async fn same_origin_redirects_are_not_followed_either() {
    let source = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/actions/secrets"))
        .respond_with(
            ResponseTemplate::new(301).insert_header("Location", format!("{}/other", source.uri())),
        )
        .mount(&source)
        .await;
    Mock::given(method("GET"))
        .and(path("/v10/projects/prj_test/env"))
        .respond_with(
            ResponseTemplate::new(308).insert_header("Location", format!("{}/other", source.uri())),
        )
        .mount(&source)
        .await;
    assert!(github(&source).discover_names("repository").await.is_err());
    assert!(vercel(&source).discover_names("production").await.is_err());
    let requests = source.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|r| r.url.path() != "/other"));
}

#[tokio::test]
async fn github_discovery_follows_same_origin_pagination_without_mixing_scopes() {
    use wiremock::matchers::query_param;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/actions/secrets"))
        .and(query_param("page", "1"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "Link",
                    format!(
                        "<{}/repos/org/repo/actions/secrets?per_page=100&page=2>; rel=\"next\"",
                        server.uri()
                    ),
                )
                .set_body_json(json!({"total_count":2,"secrets":[{"name":"FIRST"}]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/actions/secrets"))
        .and(query_param("page", "2"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"total_count":2,"secrets":[{"name":"SECOND"}]})),
        )
        .mount(&server)
        .await;
    assert_eq!(
        github(&server).discover_names("repository").await.unwrap(),
        ["FIRST", "SECOND"]
    );
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests
        .iter()
        .all(|r| r.url.path() == "/repos/org/repo/actions/secrets"));
}

#[tokio::test]
async fn github_discovery_rejects_same_origin_links_outside_selected_scope() {
    for suffix in [
        "/repos/other/repo/actions/secrets?per_page=100&page=2",
        "/repos/org/repo/environments/production/secrets?per_page=100&page=2",
        "/repos/org/repo/actions/secrets?per_page=100&page=2&other=1",
        "/repos/org/repo/actions/secrets?per_page=100&page=2&page=3",
        "/repos/org/repo/actions/secrets?per_page=100&page=1",
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/org/repo/actions/secrets"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Link", format!("<{}{suffix}>; rel=\"next\"", server.uri()))
                    .set_body_json(json!({"total_count":2,"secrets":[{"name":"FIRST"}]})),
            )
            .mount(&server)
            .await;
        assert!(github(&server).discover_names("repository").await.is_err());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}
