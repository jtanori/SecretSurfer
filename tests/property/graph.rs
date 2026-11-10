//! Dependency-graph properties (issue #27, FR-SCH-5).
//!
//! Every property compares [`DependencyGraph`] against the independent oracles
//! in [`crate::model`]: a naive three-colour DFS for cycles and a brute-force
//! position check for the topological order.

use proptest::prelude::*;

use secretweaver::schema::dependency::{DependencyError, DependencyGraph};
use secretweaver::schema::parser::parse_schema;

use crate::model::{self, dag_model, graph_model};

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Sanity check on the generator itself: every rendered model is a valid
    /// schema document. Without this, a generator bug would surface as a
    /// mysterious failure of the properties below.
    #[test]
    fn rendered_models_always_parse(m in graph_model()) {
        let schema = model::parse_model(&m);
        prop_assert_eq!(schema.stages.len(), 1);
        prop_assert_eq!(schema.secrets.len(), m.names.len());
        for name in &m.names {
            prop_assert!(schema.secrets.contains_key(name), "lost secret {name}");
        }
    }

    /// No input yields a cyclic graph that is reported as acyclic — and no
    /// acyclic graph is rejected as cyclic. `build` and the DFS oracle must
    /// agree on every generated graph.
    #[test]
    fn cycle_detection_agrees_with_the_oracle(m in graph_model()) {
        let schema = model::parse_model(&m);
        let deps = m.deps();
        let cyclic = model::has_cycle(&m.names, &deps);

        match DependencyGraph::build(&schema) {
            Ok(graph) => {
                prop_assert!(!cyclic, "accepted a cyclic graph: {:?}", deps);
                prop_assert_eq!(graph.topological_sort().len(), m.names.len());
            }
            Err(DependencyError::CyclicDependency) => {
                prop_assert!(cyclic, "reported a cycle that the oracle does not find: {:?}", deps);
            }
            Err(DependencyError::UnknownDependency { secret, dependency }) => {
                panic!("every dependency is declared, yet {secret} -> {dependency} was reported");
            }
        }
    }

    /// A topological order lists every secret exactly once and places every
    /// dependency before its dependent.
    #[test]
    fn topological_order_respects_every_edge(m in graph_model()) {
        let schema = model::parse_model(&m);
        if let Ok(graph) = DependencyGraph::build(&schema) {
            let order = graph.topological_sort();
            prop_assert!(
                model::is_topological_order(&m.names, &m.deps(), &order),
                "order {order:?} violates edges {:?}",
                m.deps()
            );
        }
    }

    /// Sorting is a fixpoint: the same graph sorted twice gives the same
    /// order, and re-declaring the secrets in topological order returns that
    /// very order. (This is what makes `secretweaver`'s resolution order
    /// reproducible across runs.)
    #[test]
    fn topological_order_is_a_fixpoint(m in graph_model()) {
        let schema = model::parse_model(&m);
        if let Ok(graph) = DependencyGraph::build(&schema) {
            let order = graph.topological_sort();
            let sorted_again = graph.topological_sort();
            prop_assert_eq!(&sorted_again, &order, "sorting the same graph twice differs");

            let reordered = model::schema_yaml(&m.secrets_in_order(&order));
            let reparsed = parse_schema(&reordered).expect("a re-ordered schema must parse");
            let rebuilt =
                DependencyGraph::build(&reparsed).expect("re-ordering cannot create a cycle");
            let re_sorted = rebuilt.topological_sort();
            prop_assert_eq!(
                &re_sorted,
                &order,
                "re-declaring secrets in topological order moved them:\n{}",
                reordered
            );
        }
    }

    /// Positive control: a graph that is acyclic by construction is never
    /// rejected, and always sorts completely.
    #[test]
    fn acyclic_by_construction_models_always_sort(m in dag_model()) {
        let schema = model::parse_model(&m);
        let graph = DependencyGraph::build(&schema)
            .unwrap_or_else(|error| panic!("acyclic model rejected: {error:?}"));
        let order = graph.topological_sort();
        prop_assert_eq!(order.len(), m.names.len());
        prop_assert!(model::is_topological_order(&m.names, &m.deps(), &order));
    }

    /// An edge to an undeclared secret is reported as `UnknownDependency`,
    /// naming both ends — and that check wins over any cycle in the same graph.
    #[test]
    fn unknown_dependency_is_reported((m, dependent, ghost) in model::model_with_ghost()) {
        let mut secrets = m.secrets();
        secrets[dependent].1.push(ghost.clone());
        let yaml = model::schema_yaml(&secrets);
        let schema = parse_schema(&yaml).expect("the parser does not check dependency targets");

        match DependencyGraph::build(&schema) {
            Err(DependencyError::UnknownDependency { secret, dependency }) => {
                // Compared as &str: `prop_assert_eq!` binds its operands by
                // value, and `m.names[dependent]` cannot be moved out of.
                prop_assert_eq!(dependency.as_str(), ghost.as_str());
                prop_assert_eq!(secret.as_str(), m.names[dependent].as_str());
            }
            other => panic!("expected UnknownDependency for {ghost}, got {other:?}"),
        }
    }
}
