# YAML editor comparison (research only)

These synthetic, in-memory tests compare published `yaml-edit`, `saneyaml` and
`astral-yaml-serde` packages. The code is not a production editor, does not
write files or contact providers, and intentionally tests only a small fixed
schema. Semantic checks and preserved bytes do not prove comment attachment or
file safety. See `plans/yaml-editor-assessment-0.2.md` for the decision and
limitations. Do not use any tested operation to modify user schemas.

In a registry-enabled environment, run the independent research graph with
`cargo test --locked --manifest-path experiments/yaml-comparison/Cargo.toml`.
It is a combined graph for comparison, not a proposal for production
`Cargo.lock`; the hosted research workflow also audits it without suppressing
advisories.

The [self-built grammar spike](src/self_built/README.md) adds a separate,
restricted in-memory recognizer and migration proposal; it does not use these
editor APIs. It accepts the repository example under an intentionally narrow
grammar but refuses ambiguous comments and many other valid YAML layouts.
