//! SecretWeaver — schema-driven development secrets management.
//!
//! This library crate exposes the building blocks behind the `secretweaver`
//! CLI so they can be reused (and unit-tested) independently:
//!
//! - [`schema`] — parsing and self-validation of `secretweaver.yaml`,
//!   plus the secret dependency graph (topological ordering, cycle
//!   detection, requirement evaluation).
//! - [`providers`] — the provider abstraction ([`providers::traits::SecretProvider`]),
//!   the MVP `.env` file provider and a shared conformance suite for
//!   provider implementations.
//! - [`engine`] — the validation engine that checks a stage's secrets
//!   (from a provider) against the schema.
//! - [`stage`] — stage inheritance resolution (`inherits_from`).
//! - [`security`] — best-effort security heuristics (Phase 3).
//!
//! See `docs/01-Project.md` for the full architecture and phase roadmap.

pub mod engine;
pub mod providers;
pub mod schema;
pub mod security;
pub mod stage;
