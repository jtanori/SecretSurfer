//! Generators and oracles shared by the property tests.
//!
//! Generators build *models* (secret names + dependency edges) and render them
//! to a schema document, rather than emitting YAML strings directly: a model
//! is small enough to shrink well and it gives every property an independent
//! ground truth to compare against.
//!
//! Oracles answer the same questions the implementation does, with
//! deliberately naive algorithms (three-colour DFS for cycles, brute-force
//! position checks for ordering) so that a bug in one is unlikely to be
//! mirrored by a bug in the other.

// Shared by several test modules; not every helper is used by every one.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use proptest::collection::{hash_map, hash_set, vec as prop_vec};
use proptest::prelude::*;
use proptest::sample::select;

use secretweaver::schema::parser::parse_schema;
use secretweaver::schema::types::SecretWeaverSchema;

/// Characters a generated secret name may use.
const NAME_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_";

/// Characters a generated condition value may use. No whitespace: conditions
/// are tokenized by `split_whitespace`.
const VALUE_ALPHABET: &str = "abcXYZ019_-.on";

/// Characters a generated `.env` key may use.
const KEY_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_";

/// Everything before `secrets:` in a generated schema document.
const SCHEMA_PREAMBLE: &str = r#"version: "1"
project:
  name: "proptest"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
"#;

fn characters(alphabet: &'static str) -> Vec<char> {
    alphabet.chars().collect()
}

// ─── generators: names and values ────────────────────────────────

/// A secret name: `S` followed by 0..=4 characters of `[A-Z0-9_]`.
///
/// The leading `S` matters. Without it a generated name such as `0`, `no` or
/// `null` would be read by YAML as a number/bool/null instead of a string and
/// rejected as a mapping key — the generator would then be testing YAML's
/// type coercion rather than SecretWeaver.
pub fn secret_name() -> impl Strategy<Value = String> {
    prop_vec(select(characters(NAME_ALPHABET)), 0..=4)
        .prop_map(|tail| format!("S{}", tail.into_iter().collect::<String>()))
}

/// A short token usable as a condition value or compared secret value.
pub fn value_token() -> impl Strategy<Value = String> {
    prop_vec(select(characters(VALUE_ALPHABET)), 1..=6)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

/// An `.env` key: `[A-Za-z0-9_]{1,16}`.
///
/// Deliberately narrower than "any string". Keys are written verbatim to the
/// left of `=`, so a key containing `=`, starting with `#`, or carrying
/// leading/trailing whitespace cannot round-trip by design — see the known
/// limitations in `src/providers/env_file.rs`.
pub fn env_key() -> impl Strategy<Value = String> {
    prop_vec(select(characters(KEY_ALPHABET)), 1..=16)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

/// An `.env` value: **any** string, including line breaks, quotes,
/// backslashes, `#`, `=` and control characters.
///
/// Nothing is filtered out. The provider hardening in issue #17 made
/// multi-line values work (they are written as `\n` escapes inside a
/// double-quoted value and read back), so the round-trip property now covers
/// the whole `char` range — which is what makes it worth having. Before that,
/// `\n`/`\r` had to be excluded here to keep the property true.
pub fn env_value() -> impl Strategy<Value = String> {
    prop_vec(any::<char>(), 0..=24).prop_map(|chars| chars.into_iter().collect::<String>())
}

/// 1..=6 `(key, value)` pairs with unique keys, in insertion order.
pub fn env_entries() -> impl Strategy<Value = Vec<(String, String)>> {
    hash_set(env_key(), 1..=6).prop_flat_map(|keys| {
        let count = keys.len();
        (Just(keys), prop_vec(env_value(), count..=count))
            .prop_map(|(keys, values)| keys.into_iter().zip(values).collect::<Vec<_>>())
    })
}

/// A provider state: 0..=3 secret names mapped to values.
pub fn present_map() -> impl Strategy<Value = HashMap<String, String>> {
    hash_map(secret_name(), value_token(), 0..=3)
}

// ─── generators: dependency graphs ───────────────────────────────

/// A generated dependency graph.
#[derive(Clone, Debug)]
pub struct GraphModel {
    /// Unique secret names, in schema declaration order.
    pub names: Vec<String>,
    /// `(dependent, dependency)` index pairs into `names`. Duplicates and
    /// self-loops (`a == b`) are reachable inputs on purpose.
    pub edges: Vec<(usize, usize)>,
}

impl GraphModel {
    /// `(name, depends_on)` pairs in declaration order. Duplicate edges are
    /// preserved because `evaluate_requirements` blames the *first* absent
    /// dependency in declaration order.
    pub fn secrets(&self) -> Vec<(String, Vec<String>)> {
        let mut depends_on: Vec<Vec<String>> = vec![Vec::new(); self.names.len()];
        for &(dependent, dependency) in &self.edges {
            depends_on[dependent].push(self.names[dependency].clone());
        }
        self.names.iter().cloned().zip(depends_on).collect()
    }

    /// `depends_on` lists per declaration index — the oracle's edge list.
    pub fn deps(&self) -> Vec<Vec<String>> {
        self.secrets()
            .into_iter()
            .map(|(_, depends_on)| depends_on)
            .collect()
    }

    /// The schema document for this model.
    pub fn yaml(&self) -> String {
        schema_yaml(&self.secrets())
    }

    /// `(name, depends_on)` pairs re-ordered to follow `order`.
    pub fn secrets_in_order(&self, order: &[String]) -> Vec<(String, Vec<String>)> {
        let secrets = self.secrets();
        order
            .iter()
            .map(|name| {
                secrets
                    .iter()
                    .find(|(candidate, _)| candidate == name)
                    .cloned()
                    .unwrap_or_else(|| panic!("order names an undeclared secret: {name}"))
            })
            .collect()
    }
}

/// 1..=8 unique secret names.
fn secret_names() -> impl Strategy<Value = Vec<String>> {
    (1usize..=8).prop_flat_map(|count| {
        hash_set(secret_name(), count..=count)
            .prop_map(|names| names.into_iter().collect::<Vec<String>>())
    })
}

/// 0..=2·count edges between `count` nodes; cycles and self-loops allowed.
fn edges_between(count: usize) -> impl Strategy<Value = Vec<(usize, usize)>> {
    prop_vec((0..count, 0..count), 0..=2 * count)
}

/// The same edge set, made acyclic: every edge is re-oriented from the higher
/// declaration index to the lower one, and self-loops are dropped.
fn acyclic_edges(count: usize) -> impl Strategy<Value = Vec<(usize, usize)>> {
    edges_between(count).prop_map(|edges| {
        edges
            .into_iter()
            .filter(|(a, b)| a != b)
            .map(|(a, b)| if a > b { (a, b) } else { (b, a) })
            .collect()
    })
}

prop_compose! {
    /// An arbitrary dependency graph: cyclic, acyclic, self-looping and
    /// duplicate-edge shapes are all reachable.
    pub fn graph_model()(names in secret_names())
                        (edges in edges_between(names.len()), names in Just(names))
                        -> GraphModel {
        GraphModel { names, edges }
    }
}

prop_compose! {
    /// A graph that is acyclic by construction — the positive control for the
    /// cycle-detection property.
    pub fn dag_model()(names in secret_names())
                      (edges in acyclic_edges(names.len()), names in Just(names))
                      -> GraphModel {
        GraphModel { names, edges }
    }
}

/// A model plus one secret that depends on an undeclared name, and the index
/// of that secret.
pub fn model_with_ghost() -> impl Strategy<Value = (GraphModel, usize, String)> {
    graph_model().prop_flat_map(|model| {
        let count = model.names.len();
        let declared = model.names.clone();
        (
            Just(model),
            0..count,
            secret_name().prop_filter("must not be declared", move |name| !declared.contains(name)),
        )
    })
}

/// A DAG model plus the subset of its secrets that a provider holds.
pub fn model_with_present() -> impl Strategy<Value = (GraphModel, HashSet<String>)> {
    dag_model().prop_flat_map(|model| {
        let count = model.names.len();
        let names = model.names.clone();
        (Just(model), hash_set(0..count, 0..=count)).prop_map(move |(model, indices)| {
            let present: HashSet<String> = indices
                .into_iter()
                .map(|index| names[index].clone())
                .collect();
            (model, present)
        })
    })
}

// ─── generators: conditions ──────────────────────────────────────

/// One `required_when` condition, the provider state it is evaluated against,
/// and the answer a direct reading of the spec gives.
#[derive(Clone, Debug)]
pub struct ConditionCase {
    pub condition: String,
    pub secrets: HashMap<String, String>,
    pub holds: bool,
}

/// An optional condition value that actually reaches the interesting case.
///
/// `any::<Option<String>>()` produces any given string — `"on"` included —
/// essentially never, so a property that compares against a specific token
/// silently never takes that branch. One third of draws are pinned to
/// `Some("on")` so it does, one third to `None`, and the last third stays
/// arbitrary so the "must not hold" side keeps its coverage.
///
/// Deliberately a `prop_map` over a selector rather than `prop_oneof!`: three
/// branches each valued `Option<String>` do not unify (`TupleUnion` resolves its
/// `Value` to `Option<Option<String>>` and fails), while mapping a single
/// `(usize, String)` draw has one obvious result type. The two-branch union in
/// `condition_case` below is fine because both of its branches are plain
/// `String`.
pub fn optional_condition_value() -> impl Strategy<Value = Option<String>> {
    (0..3usize, any::<String>()).prop_map(|(selector, value)| match selector {
        0 => None,
        1 => Some("on".to_string()),
        _ => Some(value),
    })
}

/// Covers all four supported forms (`==`, `!=`, `exists`, `not_exists`) with
/// the referenced secret both present and absent, *and* with its value both
/// matching and not matching the compared token — that last part has to be
/// arranged, see the comment inside.
pub fn condition_case() -> impl Strategy<Value = ConditionCase> {
    (secret_name(), value_token(), any::<bool>(), 0..4usize).prop_flat_map(
        |(name, compared, is_present, form)| {
            // The stored value is drawn *from* the compared one half the time
            // rather than independently. Two independent draws from a
            // 14-character alphabet at 1-6 characters collide roughly once in
            // 7.5 million, so `==` never held and `!=` never failed: two of the
            // four forms had their interesting branch silently untested, while
            // the property still reported thousands of passing cases.
            prop_oneof![Just(compared.clone()), value_token()].prop_map(move |stored| {
                let mut secrets = HashMap::new();
                if is_present {
                    secrets.insert(name.clone(), stored.clone());
                }
                let (condition, holds) = match form {
                    0 => (
                        format!("{name} == {compared}"),
                        is_present && stored == compared,
                    ),
                    1 => (
                        format!("{name} != {compared}"),
                        !is_present || stored != compared,
                    ),
                    2 => (format!("{name} exists"), is_present),
                    _ => (format!("{name} not_exists"), !is_present),
                };
                ConditionCase {
                    condition,
                    secrets,
                    holds,
                }
            })
        },
    )
}

/// Conditions that are *not* one of the four supported forms. Only 2- and
/// 3-token shapes are parsed, so: wrong token counts, and right token counts
/// with an unsupported operator/keyword.
pub fn unsupported_condition() -> impl Strategy<Value = String> {
    prop_oneof![
        // 0 or 1 tokens.
        (0..2usize).prop_flat_map(tokens),
        // 4 or 5 tokens.
        (4..6usize).prop_flat_map(tokens),
        // 3 tokens, unsupported operator.
        (secret_name(), bogus_operator(), value_token())
            .prop_map(|(name, operator, value)| format!("{name} {operator} {value}")),
        // 2 tokens, unsupported keyword.
        (secret_name(), bogus_keyword()).prop_map(|(name, keyword)| format!("{name} {keyword}")),
    ]
}

/// `count` whitespace-free tokens joined into one string.
fn tokens(count: usize) -> impl Strategy<Value = String> {
    prop_vec(value_token(), count..=count).prop_map(|tokens| tokens.join(" "))
}

/// Three-token operators that `evaluate_condition` must not accept.
fn bogus_operator() -> impl Strategy<Value = &'static str> {
    select(vec!["=", "===", "eq", "<", ">=", "exists"])
}

/// Two-token keywords that `evaluate_condition` must not accept.
fn bogus_keyword() -> impl Strategy<Value = &'static str> {
    select(vec!["exist", "exists!", "==", "notexists", "present"])
}

// ─── rendering ───────────────────────────────────────────────────

/// Render a schema document: one stage (`local`, `.env` provider) and one
/// secret per `(name, depends_on)` pair, each required in that stage.
pub fn schema_yaml(secrets: &[(String, Vec<String>)]) -> String {
    let mut yaml = String::from(SCHEMA_PREAMBLE);
    if secrets.is_empty() {
        yaml.push_str("  {}\n");
    }
    for (name, depends_on) in secrets {
        yaml.push_str(&format!("  {name}:\n    required: [local]\n"));
        if !depends_on.is_empty() {
            yaml.push_str(&format!("    depends_on: [{}]\n", depends_on.join(", ")));
        }
    }
    yaml
}

/// Parse a generated model. A failure here is a bug in the *generator*, so it
/// panics with the document instead of being reported as a property failure.
pub fn parse_model(model: &GraphModel) -> SecretWeaverSchema {
    let yaml = model.yaml();
    parse_schema(&yaml)
        .unwrap_or_else(|error| panic!("generated schema must parse: {error}\n{yaml}"))
}

// ─── oracles ─────────────────────────────────────────────────────

/// True iff the dependency graph contains a cycle. Self-loops count, matching
/// `DependencyGraph::build`.
///
/// Iterative three-colour DFS — a different algorithm from the Kahn/peeling
/// implementation under test. Dependencies on undeclared names are ignored:
/// `build` reports those as `UnknownDependency` before it looks for cycles.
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
            .all(
                |dep| match (position.get(name.as_str()), position.get(dep.as_str())) {
                    (Some(&dependent), Some(&dependency)) => dependency < dependent,
                    // An undeclared dependency cannot be positioned; `build`
                    // rejects it before an order is ever produced.
                    _ => true,
                },
            )
    })
}

/// What `evaluate_requirements` must report for one secret at a stage where it
/// is required (FR-VAL-6).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpectedIssue {
    /// The secret is present: nothing to report.
    Nothing,
    /// Absent, and every dependency is present (or there are none).
    Missing,
    /// Absent, and this is the first dependency that is absent too — reported
    /// as a warning, not an error.
    Skipped(String),
}

pub fn expected_issue(name: &str, deps: &[String], present: &HashSet<String>) -> ExpectedIssue {
    if present.contains(name) {
        return ExpectedIssue::Nothing;
    }
    match deps.iter().find(|dep| !present.contains(dep.as_str())) {
        Some(first_absent) => ExpectedIssue::Skipped(first_absent.clone()),
        None => ExpectedIssue::Missing,
    }
}
