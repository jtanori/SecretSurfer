//! Stage inheritance resolution.
//!
//! A stage may declare `inherits_from: <other_stage>`; secrets required or
//! optional for the parent stage then apply to the child as well. Used by
//! the CLI to compute effective requirements and (in later phases) by
//! `diff` and policy checks.

pub mod resolver;
