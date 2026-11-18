//! Vercel provider end-to-end through the CLI (issue #13).
//!
//! `check_vercel_fields_and_unknown_rejection` pins the AC that `check`
//! accepts `token_env_var` and still rejects unknown fields (ADR-0012).

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn sw() -> Command {
    Command::cargo_bin("secretweaver").unwrap()
}

#[test]
fn pull_leaves_out_values_the_api_withholds() {
    // F1: `pull` must never write the masked placeholder into the output
    // file — the next `push` would PATCH it over the real secret. A value
    // the API withholds (e.g. a `sensitive` record) is skipped with a
    // warning instead.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e1", "key": "PLAIN", "value": "readable", "type": "plain",
                         "target": ["production"]},
                        {"id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let out_file = dir.path().join("pulled.env");
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-pull-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PULL"
secrets:
  PLAIN:
    required: [production]
  WITHHELD:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "pull",
        "--stage",
        "production",
        "--output",
        out_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PULL", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("not pulled"))
    .stdout(predicate::str::contains("WITHHELD"));

    let content = fs::read_to_string(&out_file).unwrap();
    assert!(content.contains("PLAIN=readable"), "{content}");
    assert!(!content.contains("****"), "placeholder written: {content}");
    assert!(
        !content.contains("WITHHELD"),
        "withheld key written: {content}"
    );
}

#[test]
fn pull_treats_mask_text_returned_by_the_api_as_withheld() {
    // Live finding (Vercel live checks): the API can return the literal
    // mask string in `value` — Vercel's value-masking — instead of null.
    // Mask text is never a value anywhere (the frozen invariant): such a
    // record is exactly as withheld as a null-valued one. The H1
    // regression this pins: `pull` wrote `****` over a real local value,
    // destroying a human-entered secret.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e1", "key": "PLAIN", "value": "readable", "type": "plain",
                         "target": ["production"]},
                        {"id": "e2", "key": "MASKED_API", "value": null, "type": "sensitive",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "MASKED_API", "value": "****", "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let out_file = dir.path().join("pulled.env");
    // The human workaround for a withheld key: a real local value.
    fs::write(&out_file, "MASKED_API=real-local-value\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-mask-pull-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_MASK"
secrets:
  PLAIN:
    required: [production]
  MASKED_API:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "pull",
        "--stage",
        "production",
        "--output",
        out_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_MASK", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("not pulled"))
    .stdout(predicate::str::contains("MASKED_API (vercel)"));

    let content = fs::read_to_string(&out_file).unwrap();
    assert!(content.contains("PLAIN=readable"), "{content}");
    assert!(
        content.contains("MASKED_API=real-local-value"),
        "real local value destroyed by mask text: {content}"
    );
    assert!(
        !content.contains("****"),
        "mask text written as a value: {content}"
    );
}

#[test]
fn pull_never_writes_a_stored_form_over_a_real_local_value() {
    // LIVE regression (run 5, 2026-11-18): the list carries Vercel's
    // *stored forms* — `""` for a `sensitive` value and the base64
    // `{"v":…,"c":…,"k":[…]}` envelope for an `encrypted` one — and a
    // token without decrypt scope gets those forms back on the per-record
    // read too. `pull` wrote them over real local values, destroying two
    // human-entered secrets. A stored form is not a value: the local value
    // must survive and the keys must be reported as not pulled.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        use base64::Engine as _;
        let envelope = base64::engine::general_purpose::STANDARD
            .encode(r#"{"v":"v2","c":"Y2lwaGVydGV4dA","k":[184,1,2,3]}"#);
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e1", "key": "SWLIVE_G1", "value": "", "type": "sensitive",
                         "target": ["production"]},
                        {"id": "e2", "key": "SWLIVE_R", "value": envelope, "type": "encrypted",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e1"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e1", "key": "SWLIVE_G1", "value": null, "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "SWLIVE_R", "value": null, "type": "encrypted",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let out_file = dir.path().join("pulled.env");
    // The run-5 state: real local values for both keys (the human
    // workaround for keys the API will not return).
    fs::write(
        &out_file,
        "SWLIVE_G1=real-local-value-keep\nSWLIVE_R=real-local-value-keep\n",
    )
    .unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-stored-form-pull-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_STORED"
secrets:
  SWLIVE_G1:
    required: [production]
  SWLIVE_R:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "pull",
        "--stage",
        "production",
        "--output",
        out_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_STORED", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("not pulled"))
    .stdout(predicate::str::contains("SWLIVE_G1 (vercel)"))
    .stdout(predicate::str::contains("SWLIVE_R (vercel)"));

    let content = fs::read_to_string(&out_file).unwrap();
    assert!(
        content.contains("SWLIVE_G1=real-local-value-keep"),
        "empty read-back destroyed the local value: {content}"
    );
    assert!(
        content.contains("SWLIVE_R=real-local-value-keep"),
        "undecrypted envelope destroyed the local value: {content}"
    );
    assert!(
        !content.contains("SWLIVE_G1=\n"),
        "empty read-back written as a value: {content}"
    );
    assert!(
        !content.contains("SWLIVE_R=ey"),
        "undecrypted envelope written as a value: {content}"
    );
}

#[test]
fn check_vercel_fields_and_unknown_rejection() {
    let dir = TempDir::new().unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");

    // `check` accepts project_id, team_id, target and token_env_var.
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-fields"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        team_id: "team_1"
        target: ["production", "preview"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI"
secrets:
  MY_SECRET:
    description: "A test secret"
    required: [production]
    sensitive: true
"#,
    )
    .unwrap();
    sw().args(["-c", schema_path.to_str().unwrap(), "check"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Schema is valid"));

    // ...and still rejects unknown fields (ADR-0012).
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-fields"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        bogus_field: "nope"
secrets:
  MY_SECRET:
    description: "A test secret"
    required: [production]
    sensitive: true
"#,
    )
    .unwrap();
    sw().args(["-c", schema_path.to_str().unwrap(), "check"])
        .assert()
        .failure()
        .stdout(predicate::str::contains("bogus_field"));
}

#[test]
fn pull_removes_a_stale_placeholder_from_the_output_file() {
    // Review 6940896610, G1: a pre-fix build left `WITHHELD=****` in the
    // output file; a re-pull must delete it, or the next `push` sends the
    // placeholder over the real secret.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e1", "key": "PLAIN", "value": "readable", "type": "plain",
                         "target": ["production"]},
                        {"id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let out_file = dir.path().join("pulled.env");
    fs::write(&out_file, "PLAIN=old\nWITHHELD=****\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-pull-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PULL"
secrets:
  PLAIN:
    required: [production]
  WITHHELD:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "pull",
        "--stage",
        "production",
        "--output",
        out_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PULL", "test-token")
    .assert()
    .success();

    let content = fs::read_to_string(&out_file).unwrap();
    assert!(content.contains("PLAIN=readable"), "{content}");
    assert!(
        !content.contains("WITHHELD"),
        "stale placeholder survived the re-pull: {content}"
    );
}

#[test]
fn push_never_writes_a_placeholder_value() {
    // Review 6940896610, G4: the write side guards placeholder text no
    // matter how it got into the source file.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": []
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(wiremock::ResponseTemplate::new(201).set_body_json(
                serde_json::json!({"id": "e1", "key": "A_KEY", "value": "good",
                    "type": "encrypted", "target": ["production"]}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "A_KEY=good\nB_KEY=****\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-push-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PUSH"
secrets:
  A_KEY:
    required: [production]
  B_KEY:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains(
        "the value is not a real secret: B_KEY (placeholder)",
    ));

    // Exactly one POST, and it carries the real value, never the
    // placeholder (the `expect(1)` on the POST mock plus the body check).
    let requests = rt.block_on(server.received_requests()).unwrap();
    let posts: Vec<_> = requests.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(posts.len(), 1, "{requests:?}");
    let body: serde_json::Value = serde_json::from_slice(&posts[0].body).unwrap();
    assert_eq!(body["key"], "A_KEY");
    assert_eq!(body["value"], "good");
}

#[test]
fn pull_keeps_a_real_local_value_for_a_withheld_key() {
    // Review 6941819310, H1: G1's cleanup deleted ANY value left for a
    // withheld key — including a real secret a human typed locally,
    // precisely because `pull` cannot fill that key in. Deleting it
    // destroys a human-entered value with no way to restore it. Only
    // placeholder text may be removed.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e1", "key": "PLAIN", "value": "readable", "type": "plain",
                         "target": ["production"]},
                        {"id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "WITHHELD", "value": null, "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let out_file = dir.path().join("pulled.env");
    fs::write(
        &out_file,
        "PLAIN=old\nWITHHELD=the-real-secret-i-keep-locally\n",
    )
    .unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-pull-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PULL"
secrets:
  PLAIN:
    required: [production]
  WITHHELD:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "pull",
        "--stage",
        "production",
        "--output",
        out_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PULL", "test-token")
    .assert()
    .success();

    let content = fs::read_to_string(&out_file).unwrap();
    assert!(content.contains("PLAIN=readable"), "{content}");
    assert!(
        content.contains("WITHHELD=the-real-secret-i-keep-locally"),
        "pull destroyed a human-entered local value: {content}"
    );
}

#[test]
fn push_fails_when_every_value_is_a_placeholder() {
    // Review 6941819310, H2: a source whose values are ALL placeholder
    // text must fail, not print "No secrets found" and exit 0 — CI would
    // go green having written nothing. An actually-empty source still
    // exits 0.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "B_KEY=****\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-push-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PUSH"
secrets:
  B_KEY:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .failure()
    .stderr(
        predicate::str::contains("every value in").and(predicate::str::contains(
            "is not a real secret: B_KEY (placeholder)",
        )),
    );

    // Nothing reached the API — the guard fires before any network call.
    let requests = rt.block_on(server.received_requests()).unwrap();
    assert!(requests.is_empty(), "{requests:?}");

    // An empty source is still "nothing to push", not an error.
    fs::write(&from_file, "").unwrap();
    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("No secrets found"));
}

#[test]
fn push_skips_an_empty_value() {
    // Review 6945186505, I1: `KEY=` (empty) is the stub shape the
    // withheld-key warning itself invites, and any push before it is
    // filled in destroyed the provider's copy — the record holding
    // REAL-PRODUCTION-SECRET became "". Empty values are not real
    // secrets and are never written; the skip line names the reason per
    // key, since the remedies differ (fill it in vs copy a value).
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": []
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(wiremock::ResponseTemplate::new(201).set_body_json(
                serde_json::json!({"id": "e1", "key": "GOOD", "value": "fine",
                    "type": "encrypted", "target": ["production"]}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "GOOD=fine\nHOLD=\nB_KEY=****\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-push-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PUSH"
secrets:
  GOOD:
    required: [production]
  HOLD:
    required: [production]
  B_KEY:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains(
        "HOLD (empty), B_KEY (placeholder)",
    ));

    // Exactly one POST, carrying the real value; the empty and the
    // placeholder keys never reach the API (the `expect(1)` on the POST
    // mock plus the body check).
    let requests = rt.block_on(server.received_requests()).unwrap();
    let posts: Vec<_> = requests.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(posts.len(), 1, "{requests:?}");
    let body: serde_json::Value = serde_json::from_slice(&posts[0].body).unwrap();
    assert_eq!(body["key"], "GOOD");
    assert_eq!(body["value"], "fine");
}

#[test]
fn push_fails_when_every_value_is_empty() {
    // Review 6945186505, I1: the H2 rule covers the whole family — a
    // source whose every value is empty is a broken source (all keys are
    // unfilled stubs), not an empty one. It fails; a genuinely empty
    // source still exits 0.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "HOLD=\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-push-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PUSH"
secrets:
  HOLD:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .failure()
    .stderr(
        predicate::str::contains("every value in").and(predicate::str::contains(
            "is not a real secret: HOLD (empty)",
        )),
    );

    // The guard fires before any network call.
    let requests = rt.block_on(server.received_requests()).unwrap();
    assert!(requests.is_empty(), "{requests:?}");

    // An empty source is still "nothing to push", not an error.
    fs::write(&from_file, "").unwrap();
    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("No secrets found"));
}

#[test]
fn push_skips_a_whitespace_only_value() {
    // Review 6945786332, J1: whitespace-only is empty after trim — a
    // stub that picked up indentation, a "${UNSET}" render, a padded
    // template must not overwrite the provider's copy of a real secret.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": []
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(wiremock::ResponseTemplate::new(201).set_body_json(
                serde_json::json!({"id": "e1", "key": "GOOD", "value": "fine",
                    "type": "encrypted", "target": ["production"]}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "GOOD=fine\nW1=\"   \"\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-push-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PUSH"
secrets:
  GOOD:
    required: [production]
  W1:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("W1 (empty)"));

    // Exactly one POST carrying the real value; the whitespace stub
    // never reaches the API.
    let requests = rt.block_on(server.received_requests()).unwrap();
    let posts: Vec<_> = requests.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(posts.len(), 1, "{requests:?}");
    let body: serde_json::Value = serde_json::from_slice(&posts[0].body).unwrap();
    assert_eq!(body["key"], "GOOD");
    assert_eq!(body["value"], "fine");
}

#[test]
fn push_skips_a_padded_placeholder_and_keeps_padded_values() {
    // Review 6945786332, J2: classification trims, never the write. A
    // padded mask (" **** ") is placeholder text and is skipped; a real
    // value with surrounding whitespace keeps it exactly.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": []
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(wiremock::ResponseTemplate::new(201).set_body_json(
                serde_json::json!({"id": "e1", "key": "PAD", "value": "  real value  ",
                    "type": "encrypted", "target": ["production"]}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    let from_file = dir.path().join("s.env");
    fs::write(&from_file, "W2=\" **** \"\nPAD=\"  real value  \"\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-push-test"
stages:
  production:
    providers:
      - type: vercel
        project_id: "prj_test"
        target: ["production"]
        token_env_var: "VERCEL_TOKEN_TEST_CLI_PUSH"
secrets:
  W2:
    required: [production]
  PAD:
    required: [production]
"#,
    )
    .unwrap();

    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "push",
        "--stage",
        "production",
        "--from",
        from_file.to_str().unwrap(),
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_PUSH", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("W2 (placeholder)"));

    // Exactly one POST, and the padded real value is written verbatim —
    // the classification trim never alters what is written.
    let requests = rt.block_on(server.received_requests()).unwrap();
    let posts: Vec<_> = requests.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(posts.len(), 1, "{requests:?}");
    let body: serde_json::Value = serde_json::from_slice(&posts[0].body).unwrap();
    assert_eq!(body["key"], "PAD");
    assert_eq!(body["value"], "  real value  ");
}

#[test]
fn a_later_withheld_value_does_not_mask_an_earlier_readable_value() {
    // Review 6946832606: a later provider's withheld record (`****`)
    // overwrote an earlier provider's real value in the general merged
    // view — `list --show-values` displayed `****` instead of the real
    // value, and `validate` skipped the value's constraints. A masked
    // placeholder never overrides a readable value.
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (server_uri, _server) = rt.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v10/projects/prj_test/env"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "envs": [
                        {"id": "e2", "key": "KEY", "value": null, "type": "sensitive",
                         "target": ["production"]},
                    ]
                })),
            )
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/v9/projects/prj_test/env/e2"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "e2", "key": "KEY", "value": null, "type": "sensitive",
                    "target": ["production"]
                })),
            )
            .mount(&server)
            .await;
        (server.uri(), server)
    });

    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("readable.env"), "KEY=the-real-value\n").unwrap();
    let schema_path = dir.path().join("secretweaver.yaml");
    fs::write(
        &schema_path,
        r#"version: "1"
project:
  name: "vercel-merge-test"
stages:
  production:
    providers:
      - type: env_file
        path: "readable.env"
      - type: vercel
        project_id: "prj_test"
        token_env_var: "VERCEL_TOKEN_TEST_CLI_MERGE"
secrets:
  KEY:
    required: [production]
    pattern: "^https://"
"#,
    )
    .unwrap();

    // list --show-values shows the readable value, not the mask.
    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "list",
        "--stage",
        "production",
        "--show-values",
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_MERGE", "test-token")
    .assert()
    .success()
    .stdout(predicate::str::contains("the-real-value"))
    .stdout(predicate::str::contains("****").not());

    // validate checks the readable value's constraints (the real value
    // violates `pattern` — masked, it would have been skipped).
    sw().args([
        "-c",
        schema_path.to_str().unwrap(),
        "validate",
        "--stage",
        "production",
    ])
    .env("SW_VERCEL_API_URL", &server_uri)
    .env("VERCEL_TOKEN_TEST_CLI_MERGE", "test-token")
    .assert()
    .failure()
    .stdout(predicate::str::contains("pattern mismatch"));
}
