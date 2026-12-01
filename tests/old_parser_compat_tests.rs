//! Routing must fail closed on the parser that shipped before this work.
#[allow(dead_code)]
#[path = "fixtures/old-parser-76bcef5/mod.rs"]
mod old_parser;

const LEGACY: &str = r#"
version: "1"
project: {name: test}
stages:
  local:
    providers:
      - {type: env_file, path: .env}
secrets:
  KEY: {required: [local]}
"#;

#[test]
fn old_parser_accepts_legacy_and_rejects_explicit_routing_before_operations() {
    assert!(old_parser::parser::parse_schema(LEGACY).is_ok());
    let routed = LEGACY.replace("type: env_file, path:", "type: env_file, id: file, path:")
        + "\nrouting:\n  version: \"1\"\n  stages:\n    local:\n      KEY: [file]\n";
    assert!(secretweaver::schema::routing::validate_candidate(&routed).is_ok());
    let error = old_parser::parser::parse_schema(&routed)
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown field 'routing'"), "{error}");
}

#[test]
fn old_parser_rejects_ids_without_routing_and_null_marker() {
    let id_only = LEGACY.replace("type: env_file, path:", "type: env_file, id: file, path:");
    assert!(old_parser::parser::parse_schema(&id_only).is_err());
    let null_marker = format!("{LEGACY}\nrouting: null\n");
    assert!(old_parser::parser::parse_schema(&null_marker).is_err());
}
