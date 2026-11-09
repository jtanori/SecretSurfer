# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Phase 1 (MVP) implementation: schema parser and self-validation, dependency graph,
  `.env` provider with conformance suite, validation engine, and the full CLI
  (`init`, `check`, `validate`, `push`, `pull`, `list`, `generate`, `diff`, `info`).
- Machine-readable output formats: `--format json` and `--format github-actions`.
- Phase 2 stage-inheritance resolver and Phase 3 heuristic security scanner as
  library modules (not yet wired into the CLI).
- Fixture-backed integration tests and an end-to-end lifecycle test.
- Engineering documentation (`docs/engineering/`) and user documentation (`docs/user/`).
- Repository governance: `SECURITY.md`, `CONTRIBUTING.md`, issue/PR templates,
  Dependabot, code owners.
- Backlog bootstrap: `scripts/create-backlog.py` creates the 52-issue M1–M5
  backlog; milestones and `area:*`/`kind:*` labels created on GitHub.
- Soft guardrails for `main` while server-side branch protection is
  plan-gated: committed `.githooks/pre-push` hook (blocks direct pushes) and
  `.github/workflows/main-guard.yml` (fails when a `main` commit has no merged
  PR). See `docs/engineering/decisions.md` (ADR-0011).

## [0.1.0] - TBD

Initial release (Phase 1). Consulted via `cargo install --path .` and built
from source. Pre-1.0: the schema format (`version: "1"`) is stable, but CLI
behavior may evolve before 1.0.0.
