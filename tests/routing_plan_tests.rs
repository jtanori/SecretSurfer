//! Names-only routing plans remain isolated from CLI/provider writes.
use secretweaver::schema::{routing::validate_candidate, types::ProviderConfig};

const SCHEMA: &str = r#"
version: "1"
project: {name: example}
stages:
  base:
    providers:
      - {type: env_file, id: base-file, path: base.env}
      - {type: env_file, id: second-file, path: second.env}
  dev:
    inherits_from: base
    providers:
      - {type: github_actions, id: dev-gh, repository: owner/repo}
      - {type: env_file, id: dev-file, path: dev.env}
  other:
    providers:
      - {type: env_file, id: other-file, path: other.env}
secrets:
  A: {required: [base]}
  B: {optional: [dev]}
  NO_WRITE: {required: [dev]}
  OUTSIDE: {optional: [other]}
routing:
  version: "1"
  stages:
    base:
      A: [base-file]
    dev:
      A: [dev-file, base-file]
      B: [second-file]
      NO_WRITE: []
    other:
      OUTSIDE: [other-file]
"#;

fn keys(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

#[test]
fn plans_only_exact_bound_instances_in_base_first_order() {
    let routing = validate_candidate(SCHEMA).unwrap();
    let plan = routing
        .plan_writes("dev", &keys(&["A", "B", "NO_WRITE"]))
        .unwrap();
    let entries = plan.entries();
    assert_eq!(
        entries.iter().map(|p| p.key()).collect::<Vec<_>>(),
        ["A", "B", "NO_WRITE"]
    );
    let a = entries[0].destinations();
    assert_eq!(
        a.iter().map(|p| p.id()).collect::<Vec<_>>(),
        ["base-file", "dev-file"]
    );
    assert!(matches!(a[0].config(), ProviderConfig::EnvFile { path, .. } if path == "base.env"));
    assert!(matches!(a[1].config(), ProviderConfig::EnvFile { path, .. } if path == "dev.env"));
    let b = entries[1].destinations();
    assert_eq!(
        b.iter().map(|p| p.id()).collect::<Vec<_>>(),
        ["second-file"]
    );
    assert!(matches!(b[0].config(), ProviderConfig::EnvFile { path, .. } if path == "second.env"));
    assert!(entries[2].destinations().is_empty());
}

#[test]
fn every_destination_subset_is_respected_without_fan_out() {
    let ids = ["base-file", "second-file", "dev-gh", "dev-file"];
    for mask in 0..(1 << ids.len()) {
        // Reverse the input order to ensure it does not alter provider order.
        let requested: Vec<_> = ids
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(i, id)| {
                if mask & (1 << i) != 0 {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        let schema = SCHEMA.replace(
            "A: [dev-file, base-file]",
            &format!("A: [{}]", requested.join(", ")),
        );
        let routing = validate_candidate(&schema).unwrap();
        let plan = routing.plan_writes("dev", &keys(&["A"])).unwrap();
        let actual: Vec<_> = plan.entries()[0]
            .destinations()
            .iter()
            .map(|p| p.id())
            .collect();
        let expected: Vec<_> = ids
            .iter()
            .enumerate()
            .filter_map(|(i, id)| {
                if mask & (1 << i) != 0 {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(actual, expected, "mask {mask}");
    }
}

#[test]
fn rejects_all_input_when_any_key_is_undeclared_unrouted_or_duplicate() {
    let routing = validate_candidate(SCHEMA).unwrap();
    for input in [
        keys(&["A", "GHOST"]),
        keys(&["A", "OUTSIDE"]),
        keys(&["A", "A"]),
    ] {
        assert!(routing.plan_writes("dev", &input).is_err());
    }
    assert!(routing.plan_writes("missing", &keys(&["A"])).is_err());
    assert!(routing
        .plan_writes("dev", &[])
        .unwrap()
        .entries()
        .is_empty());
}

#[test]
fn reordered_instances_keep_their_id_to_configuration_binding() {
    let reordered = SCHEMA.replace(
        "      - {type: env_file, id: base-file, path: base.env}\n      - {type: env_file, id: second-file, path: second.env}",
        "      - {type: env_file, id: second-file, path: second.env}\n      - {type: env_file, id: base-file, path: base.env}",
    );
    assert_ne!(reordered, SCHEMA);
    let routing = validate_candidate(&reordered).unwrap();
    let plan = routing.plan_writes("dev", &keys(&["A", "B"])).unwrap();
    let a = plan.entries()[0].destinations();
    assert_eq!(a[0].id(), "base-file");
    assert!(matches!(a[0].config(), ProviderConfig::EnvFile { path, .. } if path == "base.env"));
    let b = plan.entries()[1].destinations();
    assert_eq!(b[0].id(), "second-file");
    assert!(matches!(b[0].config(), ProviderConfig::EnvFile { path, .. } if path == "second.env"));
}

#[test]
fn debugging_plan_or_errors_does_not_echo_values_or_names() {
    let schema = SCHEMA.replace("name: example", "name: schema-sensitive-literal");
    let routing = validate_candidate(&schema).unwrap();
    assert!(!format!("{routing:?}").contains("schema-sensitive-literal"));
    let plan = routing.plan_writes("dev", &keys(&["A"])).unwrap();
    assert!(!format!("{plan:?}").contains("base.env"));
    let error = routing
        .plan_writes("dev", &keys(&["synthetic-sensitive-input"]))
        .unwrap_err();
    assert!(!format!("{error:#}").contains("synthetic-sensitive-input"));
}
