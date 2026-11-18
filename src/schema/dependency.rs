//! Dependency graph between secrets.
//!
//! `depends_on` edges express "this secret only makes sense when its
//! dependencies are present" (e.g. `STRIPE_WEBHOOK_SECRET` depends on
//! `STRIPE_SECRET_KEY`). The graph is used to:
//!
//! - reject unknown references and cyclic definitions (`check`),
//! - compute a stable topological resolution order,
//! - report a *skipped* warning instead of an error for secrets whose
//!   dependencies are absent (`validate`).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::types::SecretWeaverSchema;

#[derive(Debug)]
pub struct DependencyGraph {
    edges: HashMap<String, HashSet<String>>,
    reverse_edges: HashMap<String, HashSet<String>>,
    all_nodes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DependencyError {
    #[error("Secret '{secret}' depends on '{dependency}' which is not defined")]
    UnknownDependency { secret: String, dependency: String },

    #[error("Cyclic dependency detected")]
    CyclicDependency,
}

#[derive(Debug)]
pub enum ValidationIssue {
    Missing {
        secret: String,
        stage: String,
    },
    ConditionalMissing {
        secret: String,
        stage: String,
        condition: String,
    },
    SkippedDueToDependency {
        secret: String,
        stage: String,
        missing_dep: String,
    },
    InvalidFormat {
        secret: String,
        expected: String,
        got_len: usize,
    },
    PatternMismatch {
        secret: String,
        pattern: String,
    },
    TooShort {
        secret: String,
        min: usize,
        actual: usize,
    },
    TooLong {
        secret: String,
        max: usize,
        actual: usize,
    },
    InvalidEnum {
        secret: String,
        allowed: Vec<String>,
        got_len: usize,
    },
}

impl ValidationIssue {
    /// Errors fail validation; warnings (dependency skips) do not
    /// unless `--strict` is passed to `secretweaver validate`.
    pub fn is_error(&self) -> bool {
        !matches!(self, Self::SkippedDueToDependency { .. })
    }

    pub fn secret_name(&self) -> &str {
        match self {
            Self::Missing { secret, .. }
            | Self::ConditionalMissing { secret, .. }
            | Self::SkippedDueToDependency { secret, .. }
            | Self::InvalidFormat { secret, .. }
            | Self::PatternMismatch { secret, .. }
            | Self::TooShort { secret, .. }
            | Self::TooLong { secret, .. }
            | Self::InvalidEnum { secret, .. } => secret,
        }
    }
}

impl DependencyGraph {
    pub fn build(schema: &SecretWeaverSchema) -> Result<Self, DependencyError> {
        let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
        let mut reverse_edges: HashMap<String, HashSet<String>> = HashMap::new();
        let all_nodes: Vec<String> = schema.secrets.keys().cloned().collect();

        for (name, def) in &schema.secrets {
            let deps: HashSet<String> = def.depends_on.iter().cloned().collect();
            for dep in &deps {
                if !schema.secrets.contains_key(dep) {
                    return Err(DependencyError::UnknownDependency {
                        secret: name.clone(),
                        dependency: dep.clone(),
                    });
                }
                reverse_edges
                    .entry(dep.clone())
                    .or_default()
                    .insert(name.clone());
            }
            edges.insert(name.clone(), deps);
        }

        let graph = Self {
            edges,
            reverse_edges,
            all_nodes,
        };
        graph.check_cycles()?;
        Ok(graph)
    }

    fn check_cycles(&self) -> Result<(), DependencyError> {
        if self.topological_sort().len() != self.all_nodes.len() {
            return Err(DependencyError::CyclicDependency);
        }
        Ok(())
    }

    /// Topological order: dependencies come before their dependents.
    /// Returns fewer nodes than exist iff the graph contains a cycle.
    ///
    /// The order is deterministic. Among the secrets whose dependencies are
    /// already satisfied, the one declared first in the schema is emitted
    /// first. `HashMap`/`HashSet` iteration order is randomized in Rust, so
    /// the walk is driven by declaration indices rather than by the maps
    /// themselves — otherwise two runs of the same command could print
    /// different orders (and the "topological order is a fixpoint" property
    /// in `tests/property/graph.rs` could not hold).
    pub fn topological_sort(&self) -> Vec<String> {
        let index_of: HashMap<&str, usize> = self
            .all_nodes
            .iter()
            .enumerate()
            .map(|(index, name)| (name.as_str(), index))
            .collect();

        // Number of dependencies still unsatisfied, per declaration index.
        let mut pending: Vec<usize> = self
            .all_nodes
            .iter()
            .map(|name| self.edges.get(name).map_or(0, |deps| deps.len()))
            .collect();

        // Min-heap of declaration indices: `Reverse` turns `BinaryHeap` into a
        // priority queue that always yields the earliest-declared ready node.
        let mut ready: BinaryHeap<Reverse<usize>> = pending
            .iter()
            .enumerate()
            .filter(|(_, &count)| count == 0)
            .map(|(index, _)| Reverse(index))
            .collect();

        let mut result = Vec::with_capacity(self.all_nodes.len());
        while let Some(Reverse(index)) = ready.pop() {
            let node = &self.all_nodes[index];
            result.push(node.clone());

            if let Some(dependents) = self.reverse_edges.get(node) {
                for dependent in dependents {
                    if let Some(&dependent_index) = index_of.get(dependent.as_str()) {
                        pending[dependent_index] -= 1;
                        if pending[dependent_index] == 0 {
                            ready.push(Reverse(dependent_index));
                        }
                    }
                }
            }
        }
        result
    }

    /// Evaluate which secrets are missing for a stage, downgrading a missing
    /// secret to a warning when the dependency that gates it is also missing.
    pub fn evaluate_requirements(
        &self,
        present: &HashMap<String, String>,
        schema: &SecretWeaverSchema,
        stage: &str,
    ) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();

        // Requirements inherit through `inherits_from` base-first (FR-SCH-6).
        // The parser rejects unknown stages and cycles, so this cannot fail
        // for a schema that passed `check`; fall back to the plain stage.
        let chain = crate::stage::resolver::inheritance_chain(schema, stage)
            .unwrap_or_else(|_| vec![stage.to_string()]);
        let in_chain = |s: &str| chain.iter().any(|c| c == s);

        for (name, def) in &schema.secrets {
            if present.contains_key(name) {
                continue;
            }

            let is_required = def.required.iter().any(|s| in_chain(s));

            if is_required {
                let deps_met = def.depends_on.iter().all(|d| present.contains_key(d));

                if def.depends_on.is_empty() || deps_met {
                    issues.push(ValidationIssue::Missing {
                        secret: name.clone(),
                        stage: stage.to_string(),
                    });
                } else {
                    let missing_dep = def
                        .depends_on
                        .iter()
                        .find(|d| !present.contains_key(*d))
                        .cloned()
                        .unwrap_or_default();
                    issues.push(ValidationIssue::SkippedDueToDependency {
                        secret: name.clone(),
                        stage: stage.to_string(),
                        missing_dep,
                    });
                }
            }

            for cond in &def.required_when {
                if cond.stages.iter().any(|s| in_chain(s))
                    && evaluate_condition(&cond.condition, present)
                {
                    issues.push(ValidationIssue::ConditionalMissing {
                        secret: name.clone(),
                        stage: stage.to_string(),
                        condition: cond.condition.clone(),
                    });
                }
            }
        }

        issues
    }
}

/// Minimal condition evaluator for `required_when`.
///
/// Supported: `NAME == value`, `NAME != value`, `NAME exists`, `NAME not_exists`.
/// Anything else evaluates to false (fail safe: do not require).
pub fn evaluate_condition(condition: &str, secrets: &HashMap<String, String>) -> bool {
    let parts: Vec<&str> = condition.split_whitespace().collect();
    match parts.as_slice() {
        [name, "==", value] => secrets.get(*name).is_some_and(|v| v.as_str() == *value),
        [name, "!=", value] => secrets.get(*name).is_none_or(|v| v.as_str() != *value),
        [name, "exists"] => secrets.contains_key(*name),
        [name, "not_exists"] => !secrets.contains_key(*name),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::parser::parse_schema;

    fn make_schema(secrets_yaml: &str) -> SecretWeaverSchema {
        let full = format!(
            r#"
version: "1"
project:
  name: "test"
stages:
  local:
    providers:
      - type: env_file
        path: ".env"
secrets:
{}
"#,
            secrets_yaml
        );
        parse_schema(&full).unwrap()
    }

    #[test]
    fn no_deps() {
        let schema = make_schema("  A:\n    required: [local]\n  B:\n    required: [local]\n");
        let g = DependencyGraph::build(&schema).unwrap();
        assert_eq!(g.topological_sort().len(), 2);
    }

    #[test]
    fn linear_chain_order() {
        let schema = make_schema(
            "  A:\n    required: [local]\n  B:\n    required: [local]\n    depends_on: [A]\n  C:\n    required: [local]\n    depends_on: [B]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let order = g.topological_sort();
        let pos = |n: &str| order.iter().position(|x| x.as_str() == n).unwrap();
        assert!(pos("A") < pos("B"));
        assert!(pos("B") < pos("C"));
    }

    #[test]
    fn diamond_dependency() {
        let schema = make_schema(
            "  A:\n    required: [local]\n  B:\n    required: [local]\n    depends_on: [A]\n  C:\n    required: [local]\n    depends_on: [A]\n  D:\n    required: [local]\n    depends_on: [B, C]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let order = g.topological_sort();
        let pos = |n: &str| order.iter().position(|x| x.as_str() == n).unwrap();
        assert!(pos("A") < pos("D"));
        assert!(pos("B") < pos("D"));
        assert!(pos("C") < pos("D"));
    }

    #[test]
    fn topological_sort_is_deterministic() {
        // A, B are independent; C depends on A. Kahn's algorithm driven by
        // HashMap iteration order would return a different (still valid)
        // order on every call — see the doc comment on topological_sort.
        let schema = make_schema(
            "  A:\n    required: [local]\n  B:\n    required: [local]\n  C:\n    required: [local]\n    depends_on: [A]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let first = g.topological_sort();
        for _ in 0..16 {
            assert_eq!(first, g.topological_sort());
        }
        assert_eq!(first, vec!["A", "B", "C"]);
    }

    #[test]
    fn topological_sort_ties_break_on_declaration_order() {
        // Z is declared first but is blocked on A; Y and A are both ready
        // immediately, and Y is declared before A, so the order is Y, A, Z.
        // A queue driven by HashMap iteration order would not be stable here.
        let schema = make_schema(
            "  Z:\n    required: [local]\n    depends_on: [A]\n  Y:\n    required: [local]\n  A:\n    required: [local]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        assert_eq!(g.topological_sort(), vec!["Y", "A", "Z"]);
    }

    #[test]
    fn duplicate_depends_on_entries_count_once() {
        let schema = make_schema(
            "  A:\n    required: [local]\n  B:\n    required: [local]\n    depends_on: [A, A, A]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        assert_eq!(g.topological_sort(), vec!["A", "B"]);
    }

    #[test]
    fn detect_direct_cycle() {
        let schema = make_schema(
            "  A:\n    required: [local]\n    depends_on: [B]\n  B:\n    required: [local]\n    depends_on: [A]\n",
        );
        assert!(matches!(
            DependencyGraph::build(&schema),
            Err(DependencyError::CyclicDependency)
        ));
    }

    #[test]
    fn detect_self_cycle() {
        let schema = make_schema("  A:\n    required: [local]\n    depends_on: [A]\n");
        assert!(matches!(
            DependencyGraph::build(&schema),
            Err(DependencyError::CyclicDependency)
        ));
    }

    #[test]
    fn detect_unknown_dep() {
        let schema = make_schema("  A:\n    required: [local]\n    depends_on: [GHOST]\n");
        let err = DependencyGraph::build(&schema).unwrap_err();
        assert!(matches!(err, DependencyError::UnknownDependency { .. }));
    }

    #[test]
    fn missing_required_reported() {
        let schema = make_schema("  A:\n    required: [local]\n  B:\n    required: [local]\n");
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::from([("A".into(), "v".into())]);
        let issues = g.evaluate_requirements(&present, &schema, "local");
        assert!(issues.iter().any(
            |i| matches!(i, ValidationIssue::Missing { secret, .. } if secret.as_str() == "B")
        ));
    }

    #[test]
    fn skipped_when_dep_missing() {
        let schema = make_schema(
            "  P:\n    required: [local]\n  C:\n    required: [local]\n    depends_on: [P]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::new();
        let issues = g.evaluate_requirements(&present, &schema, "local");
        assert!(issues.iter().any(
            |i| matches!(i, ValidationIssue::Missing { secret, .. } if secret.as_str() == "P")
        ));
        assert!(issues.iter().any(|i| matches!(i, ValidationIssue::SkippedDueToDependency { secret, .. } if secret.as_str() == "C")));
    }

    #[test]
    fn skipped_is_warning_not_error() {
        let schema = make_schema(
            "  P:\n    required: [local]\n  C:\n    required: [local]\n    depends_on: [P]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::new();
        let issues = g.evaluate_requirements(&present, &schema, "local");
        let skipped = issues
            .iter()
            .find(|i| matches!(i, ValidationIssue::SkippedDueToDependency { secret, .. } if secret.as_str() == "C"))
            .unwrap();
        assert!(!skipped.is_error());
    }

    #[test]
    fn condition_evaluation() {
        let secrets = HashMap::from([("FLAG".into(), "true".into())]);
        assert!(evaluate_condition("FLAG == true", &secrets));
        assert!(!evaluate_condition("FLAG == false", &secrets));
        assert!(evaluate_condition("FLAG != false", &secrets));
        assert!(evaluate_condition("FLAG exists", &secrets));
        assert!(evaluate_condition("OTHER not_exists", &secrets));
        assert!(!evaluate_condition("MISSING == true", &HashMap::new()));
        assert!(!evaluate_condition("", &secrets));
    }

    #[test]
    fn inherited_required_is_reported_in_child() {
        let full = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  BASE_ONLY:
    required: [base]
"#;
        let schema = parse_schema(full).unwrap();
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::new();
        let issues = g.evaluate_requirements(&present, &schema, "staging");
        assert!(issues.iter().any(
            |i| matches!(i, ValidationIssue::Missing { secret, .. } if secret.as_str() == "BASE_ONLY")
        ));
    }

    #[test]
    fn conditional_inherited_from_parent_is_reported() {
        let full = r#"
version: "1"
project:
  name: "test"
stages:
  base:
    providers:
      - type: env_file
        path: ".env.base"
  staging:
    inherits_from: base
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  ENABLE:
    required: [base]
    format: boolean
  GATED:
    required_when:
      - condition: "ENABLE == true"
        stages: [base]
"#;
        let schema = parse_schema(full).unwrap();
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::from([("ENABLE".into(), "true".into())]);
        let issues = g.evaluate_requirements(&present, &schema, "staging");
        assert!(issues.iter().any(|i| matches!(i, ValidationIssue::ConditionalMissing { secret, .. } if secret.as_str() == "GATED")));
    }

    #[test]
    fn conditional_missing_flagged() {
        let schema = make_schema(
            "  ENABLE_BILLING:\n    required: [local]\n    format: boolean\n  STRIPE_KEY:\n    required_when:\n      - condition: \"ENABLE_BILLING == true\"\n        stages: [local]\n",
        );
        let g = DependencyGraph::build(&schema).unwrap();
        let present = HashMap::from([("ENABLE_BILLING".into(), "true".into())]);
        let issues = g.evaluate_requirements(&present, &schema, "local");
        assert!(issues.iter().any(|i| matches!(i, ValidationIssue::ConditionalMissing { secret, .. } if secret.as_str() == "STRIPE_KEY")));

        let off = HashMap::from([("ENABLE_BILLING".into(), "false".into())]);
        let issues = g.evaluate_requirements(&off, &schema, "local");
        assert!(!issues.iter().any(|i| matches!(i, ValidationIssue::ConditionalMissing { secret, .. } if secret.as_str() == "STRIPE_KEY")));
    }
}
