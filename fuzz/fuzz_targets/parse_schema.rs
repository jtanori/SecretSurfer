//! Fuzz target: arbitrary bytes → `secretweaver.yaml` → parser + dependency
//! graph (issue #53, FR-SCH-1).
//!
//! Anything that parses must satisfy the invariants in `common`; a violation
//! is written to `fuzz/artifacts/parse_schema/` as a crash. Random bytes
//! almost never parse, which is why the committed corpus is seeded from
//! `tests/fixtures/schemas` (see `scripts/fuzz_seed.sh`).
//!
//! Run it with `scripts/fuzz.sh parse_schema [seconds]`.
#![no_main]

#[path = "../common/mod.rs"]
mod common;

use libfuzzer_sys::fuzz_target;
use secretweaver::schema::parser::parse_schema;

fuzz_target!(|data: &[u8]| {
    // A schema document is UTF-8 text; the CLI reports anything else as a read
    // or parse error before the schema types are involved.
    let Ok(yaml) = std::str::from_utf8(data) else {
        return;
    };
    // Rejecting invalid input is the parser's job — an `Err` here is a normal,
    // expected outcome, not a finding.
    let Ok(schema) = parse_schema(yaml) else {
        return;
    };

    // A schema that parsed must survive serialize → parse unchanged. The
    // comparison goes through serde_json::Value, whose maps are sorted, so the
    // HashMap-backed fields (`default`, `provider_options`) compare
    // deterministically.
    let remarshalled = serde_yaml::to_string(&schema).expect("a parsed schema must serialize");
    let reparsed = parse_schema(&remarshalled).expect("a re-serialized schema must parse again");
    assert_eq!(
        serde_json::to_value(&schema).expect("schema to json"),
        serde_json::to_value(&reparsed).expect("schema to json"),
        "YAML round trip changed the schema"
    );

    common::assert_graph_invariants(&schema);
});
