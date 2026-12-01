//! Synthetic differential tests only; none of these parsers is a production
//! safety gate. Keep all diagnostics independent of user-supplied YAML.

use secretweaver::schema::migration::propose;
use serde_json::{json, Value};

const BLOCK: &str = "# header\nversion: '1'\nproject: {name: 'café'}\nstages:\n  local:\n    providers:\n      - type: env_file # kind\n        path: '.env.local' # path\nsecrets:\n  API_KEY: {required: [local], description: 'false'}\n";
const FLOW: &str = "# header\nversion: '1'\nproject: {name: 'café'}\nstages: {local: {providers: [{type: env_file, path: '.env.local'}]}} # stages\nsecrets: {API_KEY: {required: [local], description: 'false'}}\n";

fn expected_source() -> Value {
    json!({
        "version": "1", "project": {"name": "café"},
        "stages": {"local": {"providers": [{"type": "env_file", "path": ".env.local"}]}},
        "secrets": {"API_KEY": {"required": ["local"], "description": "false"}}
    })
}

fn expected_candidate() -> Value {
    let mut expected = expected_source();
    expected["stages"]["local"]["providers"][0]["id"] = json!("provider-1");
    expected["routing"] = json!({"version": "1", "stages": {"local": {"API_KEY": ["provider-1"]}}});
    expected
}

// The shared JSON data model covers this explicit string-keyed JSON-compatible
// subset only. It intentionally cannot establish agreement for arbitrary YAML
// tags, non-string keys, merge keys, non-finite numbers, or alias identity.
fn compare_document(source: &str, expected: &Value) {
    let production_backend: Value = serde_yaml::from_str(source).expect("synthetic serde_yaml parse");
    let comparator: Value = saneyaml::from_str(source).expect("synthetic saneyaml parse");
    assert_eq!(&production_backend, expected);
    assert_eq!(&comparator, expected);
}

#[test]
fn accepted_candidates_match_independent_semantic_oracles() {
    for fixture in [BLOCK, FLOW] {
        for newline in ["\n", "\r\n"] {
            let source = fixture.replace('\n', newline);
            compare_document(&source, &expected_source());
            let plan = propose(&source).expect("synthetic legacy schema");
            let candidate = secretweaver_yaml_edit_probe::candidate_with_plan(&source, &plan)
                .expect("synthetic in-memory candidate");
            plan.verify_candidate_semantics(&candidate).unwrap();
            compare_document(&candidate, &expected_candidate());
        }
    }
}

#[test]
fn repository_example_agrees_before_and_after_candidate() {
    let source = include_str!("../../../examples/secretweaver.example.yaml").replace("\r\n", "\n");
    let plan = propose(&source).expect("example plan");
    let candidate = secretweaver_yaml_edit_probe::candidate_with_plan(&source, &plan)
        .expect("example candidate");
    plan.verify_candidate_semantics(&candidate).unwrap();
    for text in [&source, &candidate] {
        let prod: Value = serde_yaml::from_str(text).expect("example production backend");
        let other: Value = saneyaml::from_str(text).expect("example comparator");
        assert_eq!(prod, other);
        assert_eq!(prod["project"]["name"], "my-saas-app");
    }
}

#[test]
fn refused_inputs_are_not_silently_promoted_by_parser_acceptance() {
    // All fixtures are synthetic and small. Invoking the unguarded parsers here
    // is solely to observe their behavior; never do so on untrusted documents.
    let cases = [
        ("raw_nul", BLOCK.replace("café", "ca\0fé")),
        ("anchor", BLOCK.replace("stages:\n", "stages: &a\n")),
        ("alias", BLOCK.replace("project: {name: 'café'}", "project: *a")),
        ("tag", BLOCK.replace("'café'", "!custom 'café'")),
        ("multidoc", format!("{BLOCK}---\nx: y\n")),
        ("malformed", BLOCK.replace("'café'", "'unterminated")),
        ("tail_comment", format!("{BLOCK}# trailing synthetic comment\n")),
    ];
    for (name, source) in cases {
        let actual_planner_accepts = propose(&source).is_ok();
        let backend_accepts = serde_yaml::from_str::<Value>(&source).is_ok();
        let comparator_accepts = saneyaml::from_str::<Value>(&source).is_ok();
        let error = secretweaver_yaml_edit_probe::candidate(&source)
            .expect_err("fixture must be refused by the in-memory probe");
        assert!(!error.contains("café"));
        println!("refused={name} planner={actual_planner_accepts} serde_yaml={backend_accepts} saneyaml={comparator_accepts} reason={error}");
        if name == "tail_comment" {
            // Both semantic parsers can accept this while the editor refuses
            // it: syntax acceptance does not preserve comment association.
            assert!(actual_planner_accepts && backend_accepts && comparator_accepts);
            assert_eq!(error, "comment attachment may change");
        }
        if name == "raw_nul" {
            assert_eq!(error, "unsupported control character");
        }
    }
}

#[test]
fn duplicate_keys_show_parser_acceptance_without_editor_refusal_gate() {
    // Duplicate keys highlight parser disagreement: the production backend
    // (serde_yaml) accepts the last value, while the comparator (saneyaml)
    // rejects duplicates with DuplicateKey. The current probe does not yet
    // reject them. Parser acceptance must not be mistaken for editor safety;
    // a future gate should refuse this before any parser.
    let source = BLOCK.replacen("version: '1'", "version: '1'\nversion: '1'", 1);
    let backend: Value = serde_yaml::from_str(&source).expect("backend accepts duplicate");
    assert_eq!(backend["version"], "1");
    let comparator_err = saneyaml::from_str::<Value>(&source).expect_err("comparator should reject duplicate");
    assert!(format!("{comparator_err:?}").contains("duplicate"));
    // The current probe accepts this; the test documents the gap rather than
    // asserting a refusal that does not yet exist.
    let probe_result = secretweaver_yaml_edit_probe::candidate(&source);
    println!("duplicate probe result: {}", if probe_result.is_ok() { "accepted (gap)" } else { "refused" });
}
