//! Shared helpers for the fuzz targets (issue #53).
//!
//! cargo-fuzz builds every target as its own binary crate, so this file is
//! pulled in from each target with `#[path = "../common/mod.rs"] mod common;`.
//!
//! The cycle oracle below is a deliberate duplicate of the one in
//! `tests/property/model.rs`: the fuzz workspace must not depend on the test
//! harness (which pulls in proptest), and an *independent* implementation is
//! the whole point — a bug shared by the oracle and the code under test would
//! make the check worthless.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use secretweaver::schema::dependency::{DependencyError, DependencyGraph};
use secretweaver::schema::parser::parse_schema;
use secretweaver::schema::types::SecretWeaverSchema;

/// Everything before `secrets:` in a generated schema document.
const SCHEMA_PREAMBLE: &str = r#"version: "1"
project:
  name: "fuzz"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.fuzz"
secrets:
"#;

/// Render a schema document from `(secret name, depends_on)` pairs.
///
/// Keys go through `yaml_scalar` rather than being emitted bare. On the
/// `parse_schema` path the names come out of the fuzzed document, so anything
/// the parser accepted can arrive here — including `*alias`, `&anchor`,
/// `#comment` and `a: b`, which are only legal as quoted scalars. Emitting those
/// bare made the *re-rendered* document unparseable, so `assert_graph_invariants`
/// panicked on a bug in this helper instead of one in the product: a false
/// positive that, now the corpus replay is blocking, would fail CI on a
/// checked-in seed with nothing to fix.
///
/// Every key comes out quoted, so the document differs textually from the old
/// bare form (`"S0":` rather than `S0:`) while parsing to the same name. The
/// committed corpus is unaffected: `scripts/fuzz_seed.sh` writes its seeds
/// directly and never calls this helper.
pub fn schema_yaml(secrets: &[(String, Vec<String>)]) -> String {
    let mut yaml = String::from(SCHEMA_PREAMBLE);
    if secrets.is_empty() {
        yaml.push_str("  {}\n");
    }
    for (name, depends_on) in secrets {
        yaml.push_str(&format!(
            "  {}:\n    required: [local]\n",
            yaml_scalar(name)
        ));
        if !depends_on.is_empty() {
            // Dependencies are names too, and reach here from the same document.
            let deps: Vec<String> = depends_on.iter().map(|dep| yaml_scalar(dep)).collect();
            yaml.push_str(&format!("    depends_on: [{}]\n", deps.join(", ")));
        }
    }
    yaml
}

/// Render `value` as a YAML scalar that is safe to splice into a mapping.
///
/// Delegated to `serde_json`, not `serde_yaml`, and the choice is load-bearing.
/// `serde_yaml::to_string` is a *document* serializer: it picks whatever style
/// libyaml prefers, and for a value containing a line break that is a
/// single-quoted scalar folded across several lines. Perfectly correct at the
/// top level of a document — but this output is spliced after two spaces of
/// indentation inside a mapping, where a continuation line changes the document's
/// meaning or makes it unparseable. The result was that `assert_graph_invariants`
/// panicked on a name the product had already accepted: the same false positive
/// this helper was added to remove, now reachable through a different door, and
/// one the blocking corpus replay would fail CI on with nothing to fix.
///
/// A JSON string literal is also a valid YAML double-quoted scalar, so it splices
/// by construction rather than by inspection of what one serializer happened to
/// emit for the inputs thought of in advance.
///
/// "Always one line" is nevertheless a property of JSON's rules, not YAML's, and
/// the loop below closes the difference. `serde_json` escapes only characters
/// below U+0020, while YAML has more line breaks and a narrower repertoire:
///
/// - U+2028 and U+2029 are *line breaks* to YAML, so emitted literally the
///   scalar spans lines again and the splice fails exactly as it did above.
/// - U+007F..=U+009F and U+FFFE/U+FFFF are refused outright by YAML's reader
///   ("control characters are not allowed").
///
/// Those names are reachable, not theoretical: `"a\u{2028}b":` in a source
/// document parses to a key holding the literal character, and it survives
/// `parse_schema`'s whole-document round trip because libyaml re-escapes it using
/// YAML's own shorthand (`\L`, `\P`, `\Nb`, `\x7F`), none of which is valid JSON.
/// Re-escaping as `\uXXXX` — which both formats accept and both decode to the
/// same code point — keeps the output a single-line JSON literal *and* a valid
/// YAML scalar. Checked over every code point a Rust `str` can hold (1,112,064):
/// with this, no name fails to splice.
fn yaml_scalar(value: &str) -> String {
    let encoded = serde_json::to_string(value).expect("a &str always serializes");
    let mut scalar = String::with_capacity(encoded.len());
    for ch in encoded.chars() {
        match ch {
            '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{fffe}' | '\u{ffff}' => {
                scalar.push_str(&format!("\\u{:04x}", ch as u32));
            }
            literal => scalar.push(literal),
        }
    }
    scalar
}

/// Everything that must hold for a schema that parsed.
///
/// A violation panics, which libFuzzer records as a crash in
/// `fuzz/artifacts/<target>/` — that file is the bug report.
pub fn assert_graph_invariants(schema: &SecretWeaverSchema) {
    let names: Vec<String> = schema.secrets.keys().cloned().collect();
    let deps: Vec<Vec<String>> = schema
        .secrets
        .values()
        .map(|definition| definition.depends_on.clone())
        .collect();

    match DependencyGraph::build(schema) {
        Ok(graph) => {
            assert!(!has_cycle(&names, &deps), "accepted a cyclic graph: {deps:?}");

            let order = graph.topological_sort();
            assert_eq!(
                order.len(),
                names.len(),
                "topological order dropped secrets: {order:?}"
            );
            assert!(
                is_topological_order(&names, &deps, &order),
                "topological order violates an edge: {order:?} over {deps:?}"
            );
            assert_eq!(
                graph.topological_sort(),
                order,
                "sorting the same graph twice gave different orders"
            );

            // Re-declaring the secrets in topological order must not move any
            // of them: the order is a fixpoint.
            let reordered = schema_yaml(&secrets_in_order(&names, &deps, &order));
            let reparsed = parse_schema(&reordered).expect("a re-ordered schema must parse");
            let rebuilt =
                DependencyGraph::build(&reparsed).expect("re-ordering cannot create a cycle");
            assert_eq!(
                rebuilt.topological_sort(),
                order,
                "topological order is not a fixpoint: {reordered}"
            );

            // Every declared stage must produce issues for declared secrets
            // only — never a panic, never an invented name.
            let present: HashMap<String, String> = HashMap::new();
            for stage in schema.stages.keys() {
                for issue in graph.evaluate_requirements(&present, schema, stage) {
                    assert!(
                        schema.secrets.contains_key(issue.secret_name()),
                        "issue names an undeclared secret: {}",
                        issue.secret_name()
                    );
                }
            }
        }
        Err(DependencyError::CyclicDependency) => {
            assert!(
                has_cycle(&names, &deps),
                "reported a cycle the oracle cannot find: {deps:?}"
            );
        }
        Err(DependencyError::UnknownDependency { secret, dependency }) => {
            assert!(
                schema.secrets.contains_key(&secret),
                "unknown-dependency error names an undeclared secret: {secret}"
            );
            assert!(
                !schema.secrets.contains_key(&dependency),
                "dependency {dependency} of {secret} is declared after all"
            );
        }
    }
}

/// `(name, depends_on)` pairs re-ordered to follow `order`.
fn secrets_in_order(
    names: &[String],
    deps: &[Vec<String>],
    order: &[String],
) -> Vec<(String, Vec<String>)> {
    order
        .iter()
        .map(|name| {
            let index = names
                .iter()
                .position(|candidate| candidate == name)
                .unwrap_or_else(|| panic!("order names an undeclared secret: {name}"));
            (name.clone(), deps[index].clone())
        })
        .collect()
}

/// True iff the dependency graph contains a cycle (self-loops count), decided
/// by an iterative three-colour DFS. Dependencies on undeclared names are
/// ignored: `build` reports those before it looks for cycles.
pub fn has_cycle(names: &[String], deps: &[Vec<String>]) -> bool {
    let index_of: HashMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index))
        .collect();

    let adjacency: Vec<Vec<usize>> = names
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let mut targets: Vec<usize> = deps
                .get(index)
                .map(|depends_on| {
                    depends_on
                        .iter()
                        .filter_map(|dep| index_of.get(dep.as_str()).copied())
                        .collect()
                })
                .unwrap_or_default();
            targets.sort_unstable();
            targets.dedup();
            targets
        })
        .collect();

    // 0 = unseen, 1 = on the current DFS stack, 2 = finished.
    let mut colour = vec![0u8; adjacency.len()];
    // An index loop, not `colour.iter().enumerate()`: the body writes through
    // `colour[start]`, which an iterator over `colour` would borrow.
    for start in 0..adjacency.len() {
        if colour[start] != 0 {
            continue;
        }
        colour[start] = 1;
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        // `while let` rather than `loop` + `match ... None => break`: clippy's
        // `while_loop` lint rejects the latter, and CI runs `-D warnings`.
        while let Some(&(node, next)) = stack.last() {
            if next < adjacency[node].len() {
                let child = adjacency[node][next];
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
                match colour[child] {
                    0 => {
                        colour[child] = 1;
                        stack.push((child, 0));
                    }
                    // Back edge to a node still on the stack.
                    1 => return true,
                    _ => {}
                }
            } else {
                colour[node] = 2;
                stack.pop();
            }
        }
    }
    false
}

/// True iff `order` lists every declared secret exactly once and every
/// dependency appears before its dependent.
pub fn is_topological_order(names: &[String], deps: &[Vec<String>], order: &[String]) -> bool {
    let mut seen: HashSet<&str> = HashSet::new();
    for name in order {
        if !seen.insert(name.as_str()) {
            return false;
        }
    }
    if seen.len() != names.len() || !names.iter().all(|name| seen.contains(name.as_str())) {
        return false;
    }

    let position: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index))
        .collect();

    names.iter().enumerate().all(|(index, name)| {
        deps.get(index)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .all(|dep| match (position.get(name.as_str()), position.get(dep.as_str())) {
                (Some(&dependent), Some(&dependency)) => dependency < dependent,
                // An undeclared dependency cannot be positioned; `build`
                // rejects it before an order is ever produced.
                _ => true,
            })
    })
}
