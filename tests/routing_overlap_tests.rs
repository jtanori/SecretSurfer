//! Obvious overlap warnings are advisory and never prove safety.
use secretweaver::schema::routing::{validate_candidate, OverlapKind};

const DRAFT: &str = r#"
version: "1"
project: {name: test}
stages:
  local:
    providers:
      - {type: env_file, id: file-a, path: .env}
      - {type: env_file, id: file-b, path: .env}
      - {type: github_actions, id: gh-a, repository: Owner/Repo, environment: Stage}
      - {type: github_actions, id: gh-b, repository: owner/repo, environment: other}
      - {type: vercel, id: vercel-a, project_id: project, team_id: team-a, target: [production]}
      - {type: vercel, id: vercel-b, project_id: project, target: [preview]}
secrets:
  FIRST:
    required: [local]
    provider_options:
      github_actions: {scope: repository, key_name: SHARED}
  SECOND:
    optional: [local]
    provider_options:
      github_actions: {scope: repository, key_name: shared}
routing:
  version: "1"
  stages:
    local:
      FIRST: [file-a, file-b, gh-a, gh-b, vercel-a, vercel-b]
      SECOND: [gh-a]
"#;

#[test]
fn detects_obvious_shared_targets_including_key_overrides() {
    let routing = validate_candidate(DRAFT).unwrap();
    let plan = routing
        .plan_writes("local", &["FIRST".into(), "SECOND".into()])
        .unwrap();
    let report = plan.possible_overlaps().unwrap();
    let warnings = report.warnings();
    assert_eq!(warnings.len(), 5);
    assert!(warnings.iter().any(|w| w.kind == OverlapKind::EnvFile
        && w.left_provider == "file-a"
        && w.right_provider == "file-b"));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.kind == OverlapKind::GitHubActions)
            .count(),
        3
    );
    assert!(warnings.iter().any(|w| w.kind == OverlapKind::GitHubActions
        && w.left_secret == "FIRST"
        && w.right_secret == "SECOND"));
    assert!(warnings.iter().any(|w| w.kind == OverlapKind::Vercel
        && w.left_provider == "vercel-a"
        && w.right_provider == "vercel-b"));
    assert!(!format!("{report:?}").contains("FIRST"));
}

#[test]
fn github_environment_scope_is_resolved_per_secret_and_case_insensitive() {
    let draft = DRAFT
        .replace(
            "repository: owner/repo, environment: other",
            "repository: owner/repo, environment: stage",
        )
        .replace("scope: repository", "scope: environment");
    let routing = validate_candidate(&draft).unwrap();
    let plan = routing.plan_writes("local", &["FIRST".into()]).unwrap();
    let report = plan.possible_overlaps().unwrap();
    assert!(report
        .warnings()
        .iter()
        .any(|w| w.kind == OverlapKind::GitHubActions));
}

#[test]
fn distinct_or_unresolvable_configuration_never_proves_safety() {
    let draft = DRAFT
        .replace("id: file-b, path: .env", "id: file-b, path: ./alias.env")
        .replace(
            "repository: owner/repo, environment: other",
            "repository: another/repo, environment: other",
        )
        .replace(
            "id: vercel-b, project_id: project",
            "id: vercel-b, project_id: project-alias",
        );
    let routing = validate_candidate(&draft).unwrap();
    let plan = routing.plan_writes("local", &["FIRST".into()]).unwrap();
    let report = plan.possible_overlaps().unwrap();
    assert!(report.warnings().is_empty());
    // The API deliberately has no 'safe' or 'complete' result: real targets,
    // filesystem aliases and provider behavior still require other checks.
}

#[test]
fn too_many_destinations_fail_instead_of_returning_partial_warnings() {
    let mut secrets = String::new();
    let mut routes = String::new();
    let mut keys = Vec::new();
    for i in 0..513 {
        let name = format!("KEY_{i}");
        secrets.push_str(&format!("  {name}: {{required: [local]}}\n"));
        routes.push_str(&format!("      {name}: [file]\n"));
        keys.push(name);
    }
    let draft = format!("version: \"1\"\nproject: {{name: test}}\nstages:\n  local:\n    providers:\n      - {{type: env_file, id: file, path: .env}}\nsecrets:\n{secrets}routing:\n  version: \"1\"\n  stages:\n    local:\n{routes}");
    let routing = validate_candidate(&draft).unwrap();
    let plan = routing.plan_writes("local", &keys).unwrap();
    assert!(plan.possible_overlaps().is_err());
}
