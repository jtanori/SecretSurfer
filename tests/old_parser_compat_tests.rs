//! Routing must fail closed on the strict parser that shipped before #142.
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

const ROUTED: &str = r#"
version: "1"
project: {name: test}
stages:
  local:
    providers:
      - {type: env_file, id: file, path: .env}
secrets:
  KEY:
    required: [local]
    destinations:
      local: file
"#;

#[test]
fn old_parser_accepts_legacy_and_rejects_routed_schema_before_operations() {
    assert!(old_parser::parser::parse_schema(LEGACY).is_ok());
    assert!(secretweaver::schema::parser::parse_schema(LEGACY).is_ok());
    assert!(secretweaver::schema::parser::parse_schema(ROUTED).is_ok());
    let error = old_parser::parser::parse_schema(ROUTED)
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown field 'id'"), "{error}");
}

#[test]
fn old_parser_rejects_destinations_and_obsolete_routing_marker() {
    let destinations_only = LEGACY.replace(
        "  KEY: {required: [local]}",
        "  KEY:\n    required: [local]\n    destinations:\n      local: file",
    );
    let error = old_parser::parser::parse_schema(&destinations_only)
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown field 'destinations'"), "{error}");

    let routing = LEGACY.replace(
        "secrets:",
        "routing:\n  version: \"1\"\n  stages:\n    local:\n      KEY: [file]\nsecrets:",
    );
    let error = old_parser::parser::parse_schema(&routing)
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown field 'routing'"), "{error}");
}
