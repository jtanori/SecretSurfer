//! Property-based tests (issue #27) — see `docs/engineering/testing.md`.
//!
//! Three areas, each checked against an independent oracle in [`model`]:
//!
//! - [`graph`] — the dependency graph: cycle detection agrees with a naive
//!   DFS oracle, a topological order respects every edge, and sorting is a
//!   fixpoint (re-declaring the secrets in topological order changes nothing).
//! - [`evaluator`] — requirement evaluation (`Missing` vs. dependency `skipped`
//!   warnings, FR-VAL-6) and the `required_when` condition evaluator.
//! - [`env_roundtrip`] — the `.env` provider: `read(write(x)) == x` for
//!   generated keys and values (FR-PRV-2), plus the engine report counts.
//!
//! Run only these: `cargo test --test property`.
//! More cases: `PROPTEST_CASES=4096 cargo test --test property`.
//!
//! Seeds and shrinking: proptest draws a fresh random seed on every run and
//! shrinks a failing case to a minimal counterexample automatically. Each
//! shrunk failure is written to `tests/property/proptest-regressions/*.txt`;
//! commit those files — they are replayed first on the next run, so a bug that
//! was fixed once stays fixed.

mod env_roundtrip;
mod evaluator;
mod graph;
mod model;
