//! Migration planning is local and does not serialize or modify a schema.
use secretweaver::schema::{migration::propose, types::ProviderConfig};

const LEGACY: &str = r#"
# This comment must not be rewritten by planning.
version: "1"
project: {name: test}
stages:
  base:
    providers:
      - {type: env_file, path: base.env}
      - {type: github_actions, repository: owner/repo}
  child:
    inherits_from: base
    providers:
      - {type: env_file, path: child.env}
  other:
    providers:
      - {type: shell, name: other-shell, push_command: danger, pull_command: danger, list_command: danger}
secrets:
  BASE_KEY: {required: [base]}
  OTHER_KEY: {required: [other]}
  CONDITIONAL:
    required_when:
      - {condition: "BASE_KEY exists", stages: [child]}
"#;

#[test]
fn migration_exposes_base_first_fanout_for_all_declared_keys() {
    let plan = propose(LEGACY).unwrap();
    assert_eq!(plan.providers().len(), 4);
    assert!(
        matches!(plan.providers()["provider-1"].config(), ProviderConfig::EnvFile {path, ..} if path == "base.env")
    );
    assert_eq!(plan.providers()["provider-4"].owner_stage(), "other");
    let child = &plan.stages()["child"];
    assert_eq!(
        child.provider_ids(),
        ["provider-1", "provider-2", "provider-3"]
    );
    for key in ["BASE_KEY", "OTHER_KEY", "CONDITIONAL"] {
        assert_eq!(
            child.routes()[key],
            ["provider-1", "provider-2", "provider-3"]
        );
    }
    assert_eq!(plan.stages()["other"].routes()["BASE_KEY"], ["provider-4"]);
    assert!(!format!("{plan:?}").contains("danger"));
}

#[test]
fn explicit_selection_is_validated_before_changing_any_route() {
    let mut plan = propose(LEGACY).unwrap();
    let selected = |names: &[&str]| names.iter().map(|v| v.to_string()).collect::<Vec<_>>();
    assert!(plan
        .select_destinations("child", "BASE_KEY", &selected(&["provider-4"]))
        .is_err());
    assert!(plan
        .select_destinations(
            "child",
            "BASE_KEY",
            &selected(&["provider-1", "provider-1"])
        )
        .is_err());
    assert!(plan.select_destinations("child", "UNKNOWN", &[]).is_err());
    assert!(plan
        .select_destinations("unknown", "BASE_KEY", &[])
        .is_err());
    assert_eq!(
        plan.stages()["child"].routes()["BASE_KEY"],
        ["provider-1", "provider-2", "provider-3"]
    );
    plan.select_destinations(
        "child",
        "BASE_KEY",
        &selected(&["provider-3", "provider-1"]),
    )
    .unwrap();
    assert_eq!(
        plan.stages()["child"].routes()["BASE_KEY"],
        ["provider-1", "provider-3"]
    );
    plan.select_destinations("child", "BASE_KEY", &[]).unwrap();
    assert!(plan.stages()["child"].routes()["BASE_KEY"].is_empty());
}

fn candidate() -> String {
    let text = LEGACY
        .replace(
            "type: env_file, path: base.env",
            "id: provider-1, type: env_file, path: base.env",
        )
        .replace(
            "type: github_actions, repository: owner/repo",
            "id: provider-2, type: github_actions, repository: owner/repo",
        )
        .replace(
            "type: env_file, path: child.env",
            "id: provider-3, type: env_file, path: child.env",
        )
        .replace(
            "type: shell, name: other-shell",
            "id: provider-4, type: shell, name: other-shell",
        );
    format!("{text}\nrouting:\n  version: \"1\"\n  stages:\n    base:\n      BASE_KEY: [provider-1, provider-2]\n      OTHER_KEY: [provider-1, provider-2]\n      CONDITIONAL: [provider-1, provider-2]\n    child:\n      BASE_KEY: [provider-1, provider-2, provider-3]\n      OTHER_KEY: [provider-1, provider-2, provider-3]\n      CONDITIONAL: [provider-1, provider-2, provider-3]\n    other:\n      BASE_KEY: [provider-4]\n      OTHER_KEY: [provider-4]\n      CONDITIONAL: [provider-4]\n")
}

#[test]
fn semantic_check_binds_ids_all_routes_and_every_legacy_field() {
    let mut plan = propose(LEGACY).unwrap();
    let original = candidate();
    plan.verify_candidate_semantics(&original).unwrap();
    for wrong in [
        original.replace("path: base.env", "path: different.env"),
        original.replace("name: test", "name: synthetic-private-value"),
        original.replace("id: provider-1", "id: provider-2"),
        original.replace(
            "BASE_KEY: [provider-1, provider-2, provider-3]",
            "BASE_KEY: [provider-1]",
        ),
        original.replace("OTHER_KEY: [provider-4]", "OTHER_KEY: null"),
        original.replace("version: \"1\"\n  stages:", "version: \"2\"\n  stages:"),
        format!("{original}\nproject: {{name: duplicate}}\n"),
    ] {
        let error = plan
            .verify_candidate_semantics(&wrong)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("synthetic-private-value"));
        assert!(!error.contains("different.env"));
    }
    plan.select_destinations("child", "BASE_KEY", &["provider-3".into()])
        .unwrap();
    assert!(plan.verify_candidate_semantics(&original).is_err());
    let narrowed = original.replace(
        "BASE_KEY: [provider-1, provider-2, provider-3]",
        "BASE_KEY: [provider-3]",
    );
    plan.verify_candidate_semantics(&narrowed).unwrap();
    plan.select_destinations("other", "OTHER_KEY", &[]).unwrap();
    let narrowed = narrowed.replace("OTHER_KEY: [provider-4]", "OTHER_KEY: []");
    plan.verify_candidate_semantics(&narrowed).unwrap();
    // This check deliberately does not certify lossless editing: a separate
    // editor/byte-preservation gate must reject changed comments before writes.
    plan.verify_candidate_semantics(&narrowed.replace(
        "# This comment must not be rewritten by planning.",
        "# changed comment",
    ))
    .unwrap();
    let different_snapshot = propose(&LEGACY.replace("name: test", "name: other")).unwrap();
    assert!(different_snapshot
        .verify_candidate_semantics(&original)
        .is_err());
}

#[test]
fn migration_plan_binds_the_exact_in_memory_source_bytes() {
    let plan = propose(LEGACY).unwrap();
    assert!(plan.source_matches(LEGACY));
    assert!(!plan.source_matches(&LEGACY.replace("# This comment", "# A changed comment")));
    assert!(!plan.source_matches(&LEGACY.replace("\n", "\r\n")));
    assert!(!plan.source_matches("synthetic-private-value"));
    assert!(!format!("{plan:?}").contains("danger"));
}

#[test]
fn semantic_check_rejects_malformed_and_oversized_candidates_without_echo() {
    let plan = propose(LEGACY).unwrap();
    let error = plan
        .verify_candidate_semantics("synthetic-private-value: [\n")
        .unwrap_err()
        .to_string();
    assert!(!error.contains("synthetic-private-value"));
    assert!(plan
        .verify_candidate_semantics(&" ".repeat(8 * 1_048_576 + 1))
        .is_err());
}

#[test]
fn migration_rejects_oversized_route_expansion() {
    let mut stages = String::new();
    let mut secrets = String::new();
    for i in 0..160 {
        stages.push_str(&format!(
            "  stage_{i}: {{providers: [{{type: env_file, path: .env}}]}}\n"
        ));
        secrets.push_str(&format!("  KEY_{i}: {{required: [stage_0]}}\n"));
    }
    let yaml =
        format!("version: \"1\"\nproject: {{name: test}}\nstages:\n{stages}secrets:\n{secrets}");
    assert!(propose(&yaml).is_err());
}

#[test]
fn migration_bounds_expanded_route_name_bytes() {
    let mut stages = String::new();
    for i in 0..500 {
        stages.push_str(&format!(
            "  stage_{i}: {{providers: [{{type: env_file, path: .env}}]}}\n"
        ));
    }
    let mut secrets = String::new();
    for i in 0..20 {
        let key = format!("KEY_{i}_{}", "X".repeat(900));
        secrets.push_str(&format!("  {key}: {{required: [stage_0]}}\n"));
    }
    let yaml =
        format!("version: \"1\"\nproject: {{name: test}}\nstages:\n{stages}secrets:\n{secrets}");
    let error = propose(&yaml).unwrap_err().to_string();
    assert!(error.contains("route name bytes"));
}

#[test]
fn invalid_or_already_routed_schema_never_echoes_values() {
    let invalid = LEGACY.replace("name: test", "name: [synthetic-sensitive-literal");
    let error = propose(&invalid).unwrap_err().to_string();
    assert!(!error.contains("synthetic-sensitive-literal"));
    assert!(propose(&(LEGACY.to_owned() + "\nrouting: {}\n")).is_err());
}

#[test]
fn insertion_witness_binds_exact_old_bytes_and_semantics() {
    use secretweaver::schema::migration::MigrationInsertion;
    let plan = propose(LEGACY).unwrap();
    let result = candidate();
    let routing_offset = result.find("\nrouting:\n").unwrap();
    let routing = &result[routing_offset..];
    let offsets = [
        LEGACY.find("type: env_file, path: base.env").unwrap(),
        LEGACY
            .find("type: github_actions, repository: owner/repo")
            .unwrap(),
        LEGACY.find("type: env_file, path: child.env").unwrap(),
        LEGACY.find("type: shell, name: other-shell").unwrap(),
    ];
    let edits = [
        MigrationInsertion::new(offsets[0], "id: provider-1, "),
        MigrationInsertion::new(offsets[1], "id: provider-2, "),
        MigrationInsertion::new(offsets[2], "id: provider-3, "),
        MigrationInsertion::new(offsets[3], "id: provider-4, "),
        MigrationInsertion::new(LEGACY.len(), routing),
    ];
    plan.verify_candidate_insertions(&result, &edits).unwrap();
    let replaced_comment = result.replace(
        "# This comment must not be rewritten by planning.",
        "# changed",
    );
    // Semantic verification alone tolerates comment changes; witness doesn't.
    plan.verify_candidate_semantics(&replaced_comment).unwrap();
    assert!(plan
        .verify_candidate_insertions(&replaced_comment, &edits)
        .is_err());
    assert!(plan
        .verify_candidate_insertions(
            &result.replace("path: base.env", "path: alternate.env"),
            &edits
        )
        .is_err());
    assert!(plan
        .verify_candidate_insertions(
            &result.replace("provider-1, type", "provider-9, type"),
            &edits
        )
        .is_err());
    assert!(!format!("{:?}", edits[0]).contains("provider-1"));
}

#[test]
fn insertion_witness_rejects_unordered_duplicate_invalid_and_forged_offsets() {
    use secretweaver::schema::migration::MigrationInsertion;
    let unicode = LEGACY.replace("name: test", "name: 'café'");
    let plan = propose(&unicode).unwrap();
    let marker = unicode.find("é").unwrap();
    let candidates = [
        vec![MigrationInsertion::new(marker + 1, "synthetic-private")],
        vec![MigrationInsertion::new(usize::MAX, "synthetic-private")],
        vec![MigrationInsertion::new(0, "")],
        vec![
            MigrationInsertion::new(1, "a"),
            MigrationInsertion::new(1, "b"),
        ],
        vec![
            MigrationInsertion::new(2, "a"),
            MigrationInsertion::new(1, "b"),
        ],
        vec![MigrationInsertion::new(0, "synthetic-private")],
    ];
    for edits in candidates {
        let err = plan
            .verify_candidate_insertions("synthetic-private", &edits)
            .unwrap_err()
            .to_string();
        assert!(!err.contains("synthetic-private"));
    }
    let too_many: Vec<_> = (0..4097).map(|_| MigrationInsertion::new(0, "a")).collect();
    assert!(plan.verify_candidate_insertions("", &too_many).is_err());
}

#[test]
fn insertion_witness_does_not_claim_comment_attachment_or_construct_safety() {
    use secretweaver::schema::migration::MigrationInsertion;
    let source = LEGACY.replace("name: test", "name: &anchor test");
    let plan = propose(&source).unwrap();
    let result = candidate().replace("name: test", "name: &anchor test");
    let routing_offset = result.find("\nrouting:\n").unwrap();
    let routing = &result[routing_offset..];
    let edits = [
        MigrationInsertion::new(
            source.find("type: env_file, path: base.env").unwrap(),
            "id: provider-1, ",
        ),
        MigrationInsertion::new(
            source
                .find("type: github_actions, repository: owner/repo")
                .unwrap(),
            "id: provider-2, ",
        ),
        MigrationInsertion::new(
            source.find("type: env_file, path: child.env").unwrap(),
            "id: provider-3, ",
        ),
        MigrationInsertion::new(
            source.find("type: shell, name: other-shell").unwrap(),
            "id: provider-4, ",
        ),
        MigrationInsertion::new(source.len(), routing),
    ];
    // This result documents a limitation, not a supported migration: separate
    // editor and YAML-construct gates still need to reject anchors and review
    // comment attachment before any writer can be enabled.
    plan.verify_candidate_insertions(&result, &edits).unwrap();
}
