//! Requirement-evaluation properties (issue #27, FR-VAL-2 and FR-VAL-6).
//!
//! The generated models declare every secret as required in the single `local`
//! stage and use no `required_when`, so the oracle can predict the exact issue
//! list; a fixed two-secret schema covers the conditional branch separately.

use std::collections::HashMap;

use proptest::prelude::*;

use secretweaver::schema::dependency::{evaluate_condition, DependencyGraph, ValidationIssue};
use secretweaver::schema::parser::parse_schema;

use crate::model::{self, ExpectedIssue};

/// A secret gated on a condition, to exercise the `required_when` branch of
/// `evaluate_requirements` (generated models have none).
const CONDITIONAL_SCHEMA: &str = r#"version: "1"
project:
  name: "proptest-conditional"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  FLAG:
    required: [local]
  GATED:
    required_when:
      - condition: "FLAG == on"
        stages: [local]
"#;

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Exactly one presence issue per absent secret, of the predicted kind
    /// (FR-VAL-6): `Missing` — an error — when every dependency is present,
    /// and a `skipped` warning naming the first absent dependency otherwise.
    /// A present secret is never reported.
    #[test]
    fn requirements_match_the_oracle((m, present) in model::model_with_present()) {
        let schema = model::parse_model(&m);
        let graph = DependencyGraph::build(&schema).expect("a DAG always builds");
        let values: HashMap<String, String> = present
            .iter()
            .map(|name| (name.clone(), "value".to_string()))
            .collect();

        let issues = graph.evaluate_requirements(&values, &schema, "local");
        let deps = m.deps();

        prop_assert_eq!(
            issues.len(),
            m.names.len() - present.len(),
            "one presence issue per absent secret, got {:?}",
            issues
        );

        for (index, name) in m.names.iter().enumerate() {
            let reported: Vec<&ValidationIssue> = issues
                .iter()
                .filter(|issue| issue.secret_name() == name.as_str())
                .collect();

            match model::expected_issue(name, &deps[index], &present) {
                ExpectedIssue::Nothing => {
                    prop_assert!(
                        reported.is_empty(),
                        "present secret {name} reported: {reported:?}"
                    );
                }
                ExpectedIssue::Missing => {
                    prop_assert_eq!(reported.len(), 1, "expected one issue for {}", name);
                    prop_assert!(
                        matches!(reported[0], ValidationIssue::Missing { .. }),
                        "expected Missing for {name}, got {:?}",
                        reported[0]
                    );
                    prop_assert!(
                        reported[0].is_error(),
                        "a missing secret must fail validation"
                    );
                }
                ExpectedIssue::Skipped(absent_dep) => {
                    prop_assert_eq!(reported.len(), 1, "expected one issue for {}", name);
                    match reported[0] {
                        ValidationIssue::SkippedDueToDependency {
                            missing_dep, stage, ..
                        } => {
                            prop_assert_eq!(missing_dep, &absent_dep, "wrong dependency blamed");
                            prop_assert_eq!(stage, "local");
                        }
                        other => panic!("expected a dependency skip for {name}, got {other:?}"),
                    }
                    prop_assert!(
                        !reported[0].is_error(),
                        "a dependency skip is a warning, not an error (FR-VAL-6)"
                    );
                }
            }
        }
    }

    /// The four supported condition forms agree with a direct oracle for every
    /// provider state (FR-VAL-2).
    #[test]
    fn condition_evaluation_matches_the_oracle(case in model::condition_case()) {
        prop_assert_eq!(
            evaluate_condition(&case.condition, &case.secrets),
            case.holds,
            "condition {:?} against {:?}",
            case.condition,
            case.secrets
        );
    }

    /// `==`/`!=` are exact complements, and so are `exists`/`not_exists`: the
    /// evaluator can never require a secret both ways, or neither way.
    #[test]
    fn complementary_conditions_never_agree(
        name in model::secret_name(),
        value in model::value_token(),
        secrets in model::present_map()
    ) {
        let equal = evaluate_condition(&format!("{name} == {value}"), &secrets);
        let unequal = evaluate_condition(&format!("{name} != {value}"), &secrets);
        prop_assert!(
            equal != unequal,
            "`{name} == {value}` and `!=` both returned {equal}"
        );

        let exists = evaluate_condition(&format!("{name} exists"), &secrets);
        let absent = evaluate_condition(&format!("{name} not_exists"), &secrets);
        prop_assert!(
            exists != absent,
            "`{name} exists` and `not_exists` both returned {exists}"
        );
        prop_assert_eq!(exists, secrets.contains_key(&name));
    }

    /// Anything that is not one of the four supported forms fails safe: it
    /// evaluates to false, so it can never make a secret required.
    #[test]
    fn unsupported_conditions_fail_safe(
        condition in model::unsupported_condition(),
        secrets in model::present_map()
    ) {
        prop_assert!(
            !evaluate_condition(&condition, &secrets),
            "unsupported condition {condition:?} held against {secrets:?}"
        );
    }

    /// A `required_when` condition gates exactly the secrets it selects:
    /// `ConditionalMissing` appears iff the condition holds and the secret is
    /// absent.
    ///
    /// The flag is not `any::<Option<String>>()`. That draw yields `Some("on")`
    /// essentially never, so `condition_holds` below was always false and the
    /// branch asserting one `ConditionalMissing` never ran — the property looked
    /// like it covered both halves of the "iff" and only ever tested one. Two of
    /// the three cases are pinned deliberately so the holds-branch is reached
    /// about a third of the time; the third keeps arbitrary values, which must
    /// all leave the condition false.
    #[test]
    fn conditional_requirements_follow_the_condition(
        flag in prop_oneof![
            Just(None::<Option<String>>),
            Just(Some::<String>("on".to_string())),
            any::<String>().prop_map(|value| Some::<String>(value))
        ],
        gated_present in any::<bool>()
    ) {
        let schema = parse_schema(CONDITIONAL_SCHEMA).expect("the static schema must parse");
        let graph = DependencyGraph::build(&schema).expect("the static schema is acyclic");

        let mut values: HashMap<String, String> = HashMap::new();
        if let Some(value) = &flag {
            values.insert("FLAG".to_string(), value.clone());
        }
        if gated_present {
            values.insert("GATED".to_string(), "value".to_string());
        }

        let issues = graph.evaluate_requirements(&values, &schema, "local");
        let conditional: Vec<&ValidationIssue> = issues
            .iter()
            .filter(|issue| matches!(issue, ValidationIssue::ConditionalMissing { .. }))
            .collect();

        // The condition is `FLAG == on`, evaluated against present values only.
        let condition_holds = flag.as_deref() == Some("on");
        if gated_present || !condition_holds {
            prop_assert!(
                conditional.is_empty(),
                "unexpected conditional issue: {conditional:?}"
            );
        } else {
            prop_assert_eq!(conditional.len(), 1, "conditional issues: {:?}", conditional);
        }

        // FLAG is required and has no dependencies: absent means `Missing`.
        let flag_missing = issues.iter().any(|issue| {
            issue.secret_name() == "FLAG" && matches!(issue, ValidationIssue::Missing { .. })
        });
        prop_assert_eq!(flag_missing, flag.is_none());
    }
}
