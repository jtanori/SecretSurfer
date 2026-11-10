//! Fuzz target: structured input → dependency graph (issue #53, FR-SCH-5).
//!
//! Random bytes almost never survive `parse_schema`, so `parse_schema` alone
//! would leave the graph code uncovered. This target derives a graph model
//! from the bytes with `arbitrary`, renders it as a schema document that *does*
//! parse, and then checks the same invariants. Cyclic, acyclic, self-looping,
//! duplicate-edge and unknown-dependency shapes are all reachable.
//!
//! Run it with `scripts/fuzz.sh graph_model [seconds]`.
#![no_main]

#[path = "../common/mod.rs"]
mod common;

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use secretweaver::schema::parser::parse_schema;

/// At most this many secrets per document: enough for interesting graphs,
/// small enough to keep every execution cheap.
const MAX_SECRETS: usize = 12;

#[derive(Arbitrary, Debug)]
struct GraphInput {
    /// Number of secrets (taken modulo `MAX_SECRETS`, plus one).
    secret_count: u8,
    /// `(dependent, dependency)` index pairs, each taken modulo the count — so
    /// self-loops, duplicates and cycles are all reachable.
    edges: Vec<(u8, u8)>,
    /// Extra dependencies on names that are *not* declared.
    ghosts: Vec<u8>,
}

fuzz_target!(|input: GraphInput| {
    let count = (usize::from(input.secret_count) % MAX_SECRETS) + 1;
    // `S`-prefixed so no generated name can be read by YAML as a number, bool
    // or null instead of a string.
    let names: Vec<String> = (0..count).map(|index| format!("S{index}")).collect();

    let mut secrets: Vec<(String, Vec<String>)> = names
        .iter()
        .map(|name| (name.clone(), Vec::new()))
        .collect();
    for &(dependent, dependency) in &input.edges {
        let dependent = usize::from(dependent) % count;
        let dependency = usize::from(dependency) % count;
        secrets[dependent].1.push(names[dependency].clone());
    }
    // An unknown reference must be reported by name (and wins over any cycle).
    for ghost in &input.ghosts {
        let dependent = usize::from(*ghost) % count;
        secrets[dependent].1.push(format!("GHOST{ghost}"));
    }

    let yaml = common::schema_yaml(&secrets);
    let schema = parse_schema(&yaml)
        .unwrap_or_else(|error| panic!("a generated schema must parse: {error}\n{yaml}"));

    common::assert_graph_invariants(&schema);
});
