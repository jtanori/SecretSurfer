//! Bound source snapshots are preview-only; none of these tests calls a provider.
use secretweaver::schema::routing::{validate_candidate, SourceValueState};

const SCHEMA: &str = r#"
version: "1"
project: {name: test}
stages:
  base:
    providers:
      - {type: env_file, id: local, path: base.env}
      - {type: github_actions, id: gh, repository: owner/repo}
  dev:
    inherits_from: base
    providers:
      - {type: env_file, id: devfile, path: dev.env}
secrets:
  FIRST: {required: [base]}
  EMPTY: {optional: [dev]}
  MASK: {optional: [dev]}
  UNUSED: {optional: [dev]}
routing:
  version: "1"
  stages:
    base: {FIRST: [local]}
    dev:
      FIRST: [devfile, local]
      EMPTY: [gh]
      MASK: [gh, local]
      UNUSED: []
"#;

#[test]
fn values_are_bound_to_original_snapshot_and_exact_selected_instances() {
    let validated = validate_candidate(SCHEMA).unwrap();
    let mut source = String::from(
        "FIRST=\"synthetic\\nsecret\"\nEMPTY=   \nMASK= **** \nUNUSED=unused-secret\n",
    );
    let plan = validated.prepare_dotenv_push("dev", &source).unwrap();
    // The caller may mutate or drop its input; the prepared plan retains the
    // actual reviewed value, not a later read of the source file or string.
    source.clear();
    source.push_str("FIRST=changed\n");
    let entries: Vec<_> = plan.entries().collect();
    assert_eq!(
        entries
            .iter()
            .map(|e| e.planned().key())
            .collect::<Vec<_>>(),
        ["FIRST", "EMPTY", "MASK", "UNUSED"]
    );
    assert_eq!(entries[0].usable_value(), Some("synthetic\nsecret"));
    assert_eq!(entries[0].value_state(), SourceValueState::Usable);
    assert_eq!(
        entries[0]
            .planned()
            .destinations()
            .iter()
            .map(|p| p.id())
            .collect::<Vec<_>>(),
        ["local", "devfile"]
    );
    assert_eq!(entries[1].value_state(), SourceValueState::Empty);
    assert_eq!(entries[1].usable_value(), None);
    assert_eq!(entries[2].value_state(), SourceValueState::Masked);
    assert_eq!(entries[2].usable_value(), None);
    assert_eq!(entries[3].value_state(), SourceValueState::Usable);
    assert_eq!(entries[3].usable_value(), None);
    assert!(entries[3].planned().destinations().is_empty());
    assert_eq!(plan.possible_overlaps().unwrap().warnings().len(), 0);
    for text in [format!("{plan:?}"), format!("{:?}", entries[0])] {
        assert!(!text.contains("synthetic"));
        assert!(!text.contains("secret"));
        assert!(!text.contains("FIRST"));
    }
}

#[test]
fn whole_source_is_refused_for_any_malformed_duplicate_unknown_or_unrouted_key() {
    let validated = validate_candidate(SCHEMA).unwrap();
    for source in [
        "FIRST=synthetic-private\nFIRST=other\n",
        "FIRST=synthetic-private\nUNKNOWN=synthetic-private\n",
        "FIRST=synthetic-private\nMASK=unrouted\n", // mask has no base route
        "FIRST=\"synthetic-private\n",
        "FIRST=synthetic-private\nnot dotenv\n",
        "FIRST=synthetic-private\0\n",
    ] {
        let error = validated.prepare_dotenv_push("base", source).unwrap_err();
        assert!(!format!("{error:?}").contains("synthetic-private"));
        assert!(!format!("{error}").contains("synthetic-private"));
    }
    assert!(validated
        .prepare_dotenv_push("unknown", "FIRST=private\n")
        .is_err());
}

#[test]
fn malformed_otherwise_usable_snapshot_never_produces_partial_plan() {
    let validated = validate_candidate(SCHEMA).unwrap();
    for source in [
        "FIRST=valid\nFIRST=other\n",
        "FIRST=valid\nBAD-NAME=private\n",
        "FIRST=valid\nMASK='missing\n",
    ] {
        assert!(validated.prepare_dotenv_push("dev", source).is_err());
    }
}

#[test]
fn empty_and_masked_values_are_never_exposed_for_any_destination_kind() {
    let validated = validate_candidate(SCHEMA).unwrap();
    for mask in ["***", "****", "  ***  ", "\" **** \""] {
        let source = format!("FIRST={mask}\n");
        let plan = validated.prepare_dotenv_push("dev", &source).unwrap();
        let entry = plan.entries().next().unwrap();
        assert_eq!(entry.value_state(), SourceValueState::Masked);
        assert_eq!(entry.usable_value(), None);
    }
    for empty in ["", "  ", "''", "\" \""] {
        let source = format!("FIRST={empty}\n");
        let plan = validated.prepare_dotenv_push("dev", &source).unwrap();
        let entry = plan.entries().next().unwrap();
        assert_eq!(entry.value_state(), SourceValueState::Empty);
        assert_eq!(entry.usable_value(), None);
    }
}

#[test]
fn bounded_source_and_candidate_are_rejected_without_echo() {
    let validated = validate_candidate(SCHEMA).unwrap();
    let over = format!("FIRST={}\n", "x".repeat(1_048_576));
    assert!(validated.prepare_dotenv_push("dev", &over).is_err());
    let many: String = (0..4_097).map(|n| format!("NAME_{n}=secret\n")).collect();
    let err = validated
        .prepare_dotenv_push("dev", &many)
        .unwrap_err()
        .to_string();
    assert!(err.contains("oversized"));
    assert!(!err.contains("secret"));
    let candidate = format!("{SCHEMA}# {}", "x".repeat(8 * 1_048_576));
    assert!(validate_candidate(&candidate).is_err());
}

#[test]
fn oversized_route_and_destination_counts_fail_closed() {
    let routes: String = (0..25_001).map(|n| format!("      K{n}: []\n")).collect();
    let candidate = format!("version: '1'\nproject: {{name: x}}\nstages: {{local: {{providers: []}}}}\nsecrets: {{}}\nrouting:\n  version: '1'\n  stages:\n    local:\n{routes}");
    let err = validate_candidate(&candidate).unwrap_err().to_string();
    assert!(err.contains("exceeds validation limits"));
    let destinations = vec!["id"; 100_001].join(",");
    let candidate = format!("version: '1'\nproject: {{name: x}}\nstages: {{local: {{providers: []}}}}\nsecrets: {{}}\nrouting: {{version: '1', stages: {{local: {{KEY: [{destinations}]}}}}}}\n");
    let err = validate_candidate(&candidate).unwrap_err().to_string();
    assert!(err.contains("exceeds validation limits"));
}
