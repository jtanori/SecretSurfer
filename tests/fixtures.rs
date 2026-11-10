//! Fixture-backed tests: the example schemas and env files in
//! tests/fixtures must stay valid and exercise the public library API.

mod common;

use secretweaver::engine::checker::validate_stage;
use secretweaver::providers::env_file::EnvFileProvider;
use secretweaver::providers::traits::SecretProvider;
use secretweaver::schema::dependency::{DependencyError, DependencyGraph};
use secretweaver::schema::parser::parse_schema;

#[test]
fn fixture_minimal_parses() {
    let yaml = common::read_fixture("schemas/minimal.yaml");
    let schema = parse_schema(&yaml).unwrap();
    assert_eq!(schema.project.name, "minimal-test");
}

#[test]
fn fixture_full_featured_parses() {
    let yaml = common::read_fixture("schemas/full_featured.yaml");
    let schema = parse_schema(&yaml).unwrap();
    assert_eq!(schema.stages.len(), 3);
    assert_eq!(schema.secrets.len(), 8);
    assert_eq!(schema.groups.len(), 2);
}

#[test]
fn fixture_full_featured_dependency_graph_is_acyclic() {
    let yaml = common::read_fixture("schemas/full_featured.yaml");
    let schema = parse_schema(&yaml).unwrap();
    let graph = DependencyGraph::build(&schema).unwrap();
    assert_eq!(graph.topological_sort().len(), schema.secrets.len());
}

#[test]
fn fixture_dependencies_and_conditionals_parse() {
    let dep = common::read_fixture("schemas/with_dependencies.yaml");
    let schema = parse_schema(&dep).unwrap();
    let order = DependencyGraph::build(&schema).unwrap().topological_sort();
    let pos = |n: &str| order.iter().position(|x| x.as_str() == n).unwrap();
    assert!(pos("PARENT_A") < pos("CHILD"));
    assert!(pos("CHILD") < pos("GRANDCHILD"));

    let cond = common::read_fixture("schemas/with_conditionals.yaml");
    let schema = parse_schema(&cond).unwrap();
    assert_eq!(schema.secrets["CONDITIONAL_KEY"].required_when.len(), 1);
}

#[test]
fn fixture_unknown_stage_is_rejected() {
    let yaml = common::read_fixture("schemas/invalid_unknown_stage.yaml");
    assert!(parse_schema(&yaml).is_err());
}

#[test]
fn fixture_cycle_is_rejected_by_graph() {
    let yaml = common::read_fixture("schemas/with_cycle.yaml");
    let schema = parse_schema(&yaml).unwrap();
    assert!(matches!(
        DependencyGraph::build(&schema),
        Err(DependencyError::CyclicDependency)
    ));
}

#[tokio::test]
async fn fixture_valid_local_env_passes_local_validation() {
    let yaml = common::read_fixture("schemas/full_featured.yaml");
    let schema = parse_schema(&yaml).unwrap();
    let env_path = common::fixture_path("env_files/valid_local.env");
    let provider = EnvFileProvider::new(env_path.to_string_lossy().into_owned(), false);

    let report = validate_stage(&schema, "local", &provider).await.unwrap();
    assert_eq!(report.error_count, 0, "issues: {:?}", report.issues);
    assert!(report.passed);
}

#[tokio::test]
async fn fixture_invalid_format_env_fails_local_validation() {
    let yaml = common::read_fixture("schemas/full_featured.yaml");
    let schema = parse_schema(&yaml).unwrap();
    let env_path = common::fixture_path("env_files/invalid_format.env");
    let provider = EnvFileProvider::new(env_path.to_string_lossy().into_owned(), false);

    let report = validate_stage(&schema, "local", &provider).await.unwrap();
    assert!(!report.passed);
    // DATABASE_URL (url), API_SECRET_KEY (min_length), ENABLE_BILLING (boolean),
    // LOG_LEVEL (enum) are all broken in this fixture.
    assert!(
        report.error_count >= 4,
        "expected at least 4 errors, got {}",
        report.error_count
    );
}

#[tokio::test]
async fn fixture_missing_required_env_fails_local_validation() {
    let yaml = common::read_fixture("schemas/full_featured.yaml");
    let schema = parse_schema(&yaml).unwrap();
    let env_path = common::fixture_path("env_files/missing_required.env");
    let provider = EnvFileProvider::new(env_path.to_string_lossy().into_owned(), false);

    let report = validate_stage(&schema, "local", &provider).await.unwrap();
    assert!(!report.passed);
    // API_SECRET_KEY (required, local) is absent from the fixture.
    assert!(report
        .issues
        .iter()
        .any(|i| matches!(i, secretweaver::schema::dependency::ValidationIssue::Missing { secret, .. } if secret.as_str() == "API_SECRET_KEY")));
}

#[tokio::test]
async fn provider_roundtrip_against_fixture_copy() {
    // Copy a fixture into a temp dir so we can mutate it safely.
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join(".env.local");
    std::fs::copy(common::fixture_path("env_files/valid_local.env"), &path).unwrap();

    let provider = EnvFileProvider::new(path.to_string_lossy().into_owned(), true);
    provider.set("LOG_LEVEL", "info").await.unwrap();
    let value = provider.get("LOG_LEVEL").await.unwrap().unwrap();
    assert_eq!(value.value, "info");
}
