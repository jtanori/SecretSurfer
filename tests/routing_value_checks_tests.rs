//! Offline per-value checks on a bound snapshot; never constructs providers.
use secretweaver::schema::routing::{
    validate_candidate, SourceCheckFailure as F, SourceCheckStatus as S,
};

const SCHEMA: &str = r#"
version: '1'
project: {name: demo}
stages:
  base:
    providers: [{type: env_file, id: file, path: output.env}]
  dev:
    inherits_from: base
secrets:
  URL: {required: [dev], format: url}
  FLAG: {optional: [dev], format: boolean}
  COUNT: {optional: [dev], format: integer}
  JSON: {optional: [dev], format: json}
  B64: {optional: [dev], format: base64}
  HEX: {optional: [dev], format: hex}
  ENUM: {optional: [dev], format: enum, enum_values: [alpha, beta]}
  PAT: {optional: [dev], pattern: '^ok$', min_length: 2, max_length: 3}
  EMPTY: {optional: [dev], format: integer}
  MASK: {optional: [dev], format: integer}
  UNUSED: {optional: [dev], format: integer}
routing:
  version: '1'
  stages:
    base: {}
    dev: {URL: [file], FLAG: [file], COUNT: [file], JSON: [file], B64: [file], HEX: [file], ENUM: [file], PAT: [file], EMPTY: [file], MASK: [file], UNUSED: []}
"#;

#[test]
fn formats_and_constraints_use_the_same_bound_snapshot() {
    let schema = validate_candidate(SCHEMA).unwrap();
    let source = "URL=not-url\nFLAG=maybe\nCOUNT=1.1\nJSON='{bad}'\nB64='!'\nHEX=zz\nENUM=gamma\nPAT=x\nEMPTY=\nMASK=****\nUNUSED=not-an-integer\n";
    let plan = schema.prepare_dotenv_push("dev", source).unwrap();
    let checks = plan.check_source_values().unwrap();
    let results: Vec<_> = checks.iter().map(|c| (c.key(), c.status())).collect();
    for (key, status) in &results[..6] {
        assert_eq!(**status, S::Checked(vec![F::Format]), "{key}");
    }
    assert_eq!(*results[6].1, S::Checked(vec![F::Enum]));
    assert_eq!(
        *results[7].1,
        S::Checked(vec![F::Pattern, F::MinimumLength])
    );
    assert_eq!(*results[8].1, S::Empty);
    assert_eq!(*results[9].1, S::Masked);
    assert_eq!(*results[10].1, S::NoDestinations);
    assert!(!format!("{:?}", checks[0]).contains("not-url"));
    assert!(!format!("{:?}", checks[0]).contains("URL"));
    assert!(!format!("{:?}", checks[7].status()).contains("^ok$"));
}

#[test]
fn valid_values_pass_and_inherited_instances_remain_selected() {
    let schema = validate_candidate(SCHEMA).unwrap();
    let source = "URL=https://example.invalid\nFLAG=yes\nCOUNT=-2\nJSON='{}'\nB64=YQ==\nHEX=ab01\nENUM=alpha\nPAT=ok\n";
    let plan = schema.prepare_dotenv_push("dev", source).unwrap();
    for check in plan.check_source_values().unwrap() {
        assert_eq!(check.status(), &S::Checked(vec![]));
    }
    assert!(plan
        .entries()
        .all(|e| e.planned().destinations()[0].id() == "file"));
}

#[test]
fn too_long_and_redacted_pattern_limits_fail_safely() {
    let schema = validate_candidate(SCHEMA).unwrap();
    let plan = schema
        .prepare_dotenv_push("dev", "PAT=synthetic-private\n")
        .unwrap();
    let checks = plan.check_source_values().unwrap();
    assert_eq!(
        checks[0].status(),
        &S::Checked(vec![F::Pattern, F::MaximumLength])
    );
    // A schema pattern can compile in normal validation but exceed the
    // independent per-source budget; do not return partial classifications.
    let pattern = format!("^{}$", "a".repeat(65_536));
    let source = SCHEMA.replace("'^ok$'", &format!("'{pattern}'"));
    let schema = validate_candidate(&source).unwrap();
    let plan = schema
        .prepare_dotenv_push(
            "dev",
            "URL=https://example.invalid\nPAT=synthetic-private\n",
        )
        .unwrap();
    let error = plan.check_source_values().unwrap_err();
    assert!(!format!("{error:#}").contains("synthetic-private"));
    assert!(!format!("{error:#}").contains(&pattern));
}
