//! Routing is validated in isolation but intentionally remains disabled in
//! the normal parser and all provider operations until enforcement is complete.
use secretweaver::schema::{parser::parse_schema, routing::validate_candidate};

const DRAFT: &str = r#"
version: "1"
project: {name: example}
stages:
  base:
    providers:
      - {type: env_file, id: local-file, path: .env.base}
      - {type: shell, id: shell-adapter, name: existing-shell-name, push_command: "unused", pull_command: "unused", list_command: "unused"}
  dev:
    inherits_from: base
    providers:
      - {type: github_actions, id: github-dev, repository: owner/repo}
      - {type: vercel, id: vercel-dev, project_id: project, target: [preview]}
  prod:
    providers:
      - {type: env_file, id: production-file, path: .env.prod}
secrets:
  REQUIRED: {required: [base]}
  OPTIONAL: {optional: [dev]}
  CONDITIONAL:
    required_when:
      - {condition: "REQUIRED exists", stages: [base]}
routing:
  version: "1"
  stages:
    base:
      REQUIRED: [local-file]
      CONDITIONAL: []
    dev:
      REQUIRED: [github-dev]
      OPTIONAL: [vercel-dev, local-file]
      CONDITIONAL: []
    prod: {}
"#;

#[test]
fn validates_inheritance_conditional_and_empty_routes_without_accepting_schema() {
    let plan = validate_candidate(DRAFT).unwrap();
    assert_eq!(
        plan.destinations("dev", "REQUIRED").unwrap(),
        ["github-dev"]
    );
    assert_eq!(
        plan.destinations("dev", "OPTIONAL").unwrap(),
        ["vercel-dev", "local-file"]
    );
    assert!(plan.destinations("dev", "CONDITIONAL").unwrap().is_empty());
    assert!(plan.destinations("prod", "REQUIRED").is_none());
    let error = parse_schema(DRAFT).unwrap_err().to_string();
    assert!(error.contains("unknown field 'routing'"), "{error}");
}

#[test]
fn identities_do_not_depend_on_provider_order() {
    let swapped = DRAFT.replace(
        "      - {type: env_file, id: local-file, path: .env.base}\n      - {type: shell, id: shell-adapter, name: existing-shell-name, push_command: \"unused\", pull_command: \"unused\", list_command: \"unused\"}",
        "      - {type: shell, id: shell-adapter, name: existing-shell-name, push_command: \"unused\", pull_command: \"unused\", list_command: \"unused\"}\n      - {type: env_file, id: local-file, path: .env.base}",
    );
    assert_ne!(swapped, DRAFT);
    let a = validate_candidate(DRAFT).unwrap();
    let b = validate_candidate(&swapped).unwrap();
    assert_eq!(
        a.destinations("dev", "OPTIONAL"),
        b.destinations("dev", "OPTIONAL")
    );
}

#[test]
fn invalid_ids_and_dangling_or_ineffective_routes_are_rejected() {
    let cases = [
        DRAFT.replace("id: local-file, ", ""),
        DRAFT.replace("id: shell-adapter", "id: local-file"),
        DRAFT.replace("id: local-file", "id: 'bad id'"),
        DRAFT.replace("REQUIRED: [github-dev]", "REQUIRED: [missing]"),
        DRAFT.replace("REQUIRED: [github-dev]", "REQUIRED: [production-file]"),
        DRAFT.replace(
            "OPTIONAL: [vercel-dev, local-file]",
            "OPTIONAL: [vercel-dev, vercel-dev]",
        ),
    ];
    for candidate in cases {
        assert!(
            validate_candidate(&candidate).is_err(),
            "invalid routing accepted"
        );
        assert!(
            parse_schema(&candidate).is_err(),
            "normal parser accepted routing"
        );
    }
}

#[test]
fn missing_conditional_routes_and_unknown_entries_are_rejected() {
    let cases = [
        DRAFT.replace("      CONDITIONAL: []\n    prod", "    prod"),
        DRAFT.replace("    prod: {}", "    other: {}"),
        DRAFT.replace("    prod: {}", "    prod:\n      EXTRA: []"),
        DRAFT.replace("version: \"1\"\n  stages:", "version: \"2\"\n  stages:"),
        DRAFT.replace(
            "  version: \"1\"\n  stages:",
            "  version: \"1\"\n  surprise: true\n  stages:",
        ),
        DRAFT.replace(
            "      REQUIRED: [local-file]",
            "      REQUIRED: [local-file]\n      REQUIRED: []",
        ),
    ];
    for candidate in cases {
        assert!(
            validate_candidate(&candidate).is_err(),
            "invalid routing accepted"
        );
    }
}

#[test]
fn null_missing_or_non_string_ids_and_null_routes_do_not_fall_back() {
    let cases = [
        DRAFT.replace("id: local-file", "id: null"),
        DRAFT.replace("id: local-file", "id: 123"),
        DRAFT.replace("CONDITIONAL: []", "CONDITIONAL: null"),
        DRAFT.replace("    prod: {}", "    prod: null"),
        DRAFT.replace("OPTIONAL: [vercel-dev, local-file]", "OPTIONAL: [123]"),
        DRAFT.replace("routing:\n", "routing: null\nignored-routing:\n"),
    ];
    for (index, candidate) in cases.iter().enumerate() {
        assert!(
            validate_candidate(candidate).is_err(),
            "invalid routing case {index} accepted"
        );
    }
}

#[test]
fn all_provider_variants_can_have_distinct_ids_without_construction() {
    let draft = r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, id: file-a, path: .env.a}
      - {type: env_file, id: file-b, path: .env.b}
      - {type: github_actions, id: gh, repository: owner/repo}
      - {type: aws_secrets_manager, id: aws, region: example, prefix: example}
      - {type: hashicorp_vault, id: vault, address: example, path: example}
      - {type: vercel, id: vercel, project_id: example}
      - {type: shell, id: shell, name: shell-name, push_command: bad, pull_command: bad, list_command: bad}
secrets:
  KEY: {required: [local]}
routing:
  version: "1"
  stages:
    local:
      KEY: [file-b, aws, vault, shell]
"#;
    let validated = validate_candidate(draft).unwrap();
    assert_eq!(
        validated.destinations("local", "KEY").unwrap(),
        ["file-b", "aws", "vault", "shell"]
    );
    assert!(parse_schema(draft).is_err());
}

#[test]
fn candidate_errors_do_not_echo_schema_literals() {
    let cases = [
        DRAFT.replace("project: {name: example}", "project: [synthetic-secret"),
        DRAFT.replace(
            "OPTIONAL: {optional: [dev]}",
            "OPTIONAL: {optional: [dev], pattern: '[synthetic-secret'}",
        ),
        DRAFT.replace(
            "  version: \"1\"\n  stages:",
            "  version: \"1\"\n  synthetic-secret: true\n  stages:",
        ),
    ];
    for candidate in cases {
        let error = validate_candidate(&candidate).unwrap_err();
        assert!(!format!("{error:#}").contains("synthetic-secret"));
    }
}

#[test]
fn legacy_parser_still_rejects_provider_id_without_routing() {
    let legacy = r#"
version: "1"
project: {name: example}
stages:
  local:
    providers:
      - {type: env_file, id: local, path: .env}
secrets: {}
"#;
    assert!(parse_schema(legacy).is_err());
    assert!(validate_candidate(legacy).is_err());
}
