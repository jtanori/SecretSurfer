# Testing Strategy

Philosophy, layers, and where things live. The short version: **test the
contract, not the framework** — and never test SecretWeaver by validating
SecretWeaver's own YAML twice.

## Core Principles

1. **The exit code is the API.** Every integration test asserts on it.
2. **Providers are tested through the shared conformance suite** — no
   provider gets a bespoke test harness.
3. **Fixtures, not fixtures-in-code.** Sample schemas/envs live in
   `tests/fixtures/` and are exercised by `tests/fixtures.rs`.
4. **What we do NOT test**: YAML/serde internals, colored output styling,
   tokio behavior, rand quality, and failure modes that cannot occur
   (e.g. filesystem disappears mid-test).
5. **No network in tests.** Providers are faked or local (`.env` in tempdirs).

## Test Pyramid

```
        ▲  e2e (tests/e2e)          ~1 test: full lifecycle
       ▲▲▲ integration (tests/cli)  CLI binary, assert_cmd, tempdirs
      ▲▲▲▲▲▲ unit (src/**/#[cfg(test)])  parser, graph, checker, env_file, scanner, resolver
```

## Layout

```
tests/
├── common/mod.rs        # fixture_path, read_fixture, TestProject, minimal_schema
├── cli/
│   ├── main.rs          # discovery shim (`mod …`)
│   ├── check_tests.rs validate_tests.rs init_tests.rs
│   ├── push_pull_tests.rs generate_tests.rs completions_tests.rs
├── e2e/
│   ├── main.rs          # shim
│   └── full_cycle.rs    # init → check → validate → push → pull → diff → info
├── fixtures.rs          # library-level tests over tests/fixtures
└── fixtures/            # schemas/{minimal,full_featured,with_dependencies,
                         #          with_cycle,with_conditionals,invalid_unknown_stage}.yaml
                         # env_files/{valid_local,missing_required,invalid_format}.env
```

## Unit Tests (in-module)

- `schema/parser.rs` — accept/reject cases: versions, unknown stages, enum
  without values, bad regexes, min>max, groups, inheritance cycles, Phase 2
  provider parsing.
- `schema/dependency.rs` — topological order (chain/diamond), cycle
  detection (direct/self), unknown dep, dependency-aware skips, condition
  evaluator, requirement evaluation.
- `engine/checker.rs` — format checkers (url/bool/integer/json/base64/hex/enum).
- `providers/env_file.rs` — reads, quotes, round-trips (spaces/hash/equals/
  double-quote), comments skipped, parent-dir creation, conformance.
- `providers/conformance.rs` — health check, set/get/update, exists,
  list_keys, delete — reusable by every future provider.
- `stage/resolver.rs` — base-first chain, unknown stage, Required wins,
  inheritance merge.
- `security/scanner.rs` — weak patterns, short secrets, test keys in prod,
  localhost in prod, example values, clean score 100.

## Integration Tests (`tests/cli`)

One binary built per run (`cargo_bin("secretweaver")`); each test creates a
tempdir with its own schema/`.env`. Covered: `check` (valid/invalid/missing
file/json/unknown stage), `validate` (pass/fail/format/enum/too-short/
unknown stage/json keys/github-actions annotations/strict-mode warnings),
`init` (create + refuse overwrite), `push` (create/dry-run/update), `pull`
(explicit output + default next-to-schema), `generate` (random/uuid/hex/length/unknown key),
`completions` (per-shell markers, subshell/flag coverage, invalid shell → exit 2).

## End-to-End (`tests/e2e`)

`full_cycle.rs`: `init` → overwrite schema → `check` → `validate` (fails
empty) → fill envs → passes → `push` to staging → `validate` staging →
`pull` → `diff` (in sync) → `info`.

## Conformance Suite

Every provider implements the same contract; `src/providers/conformance.rs::run_suite`
exercises it. New providers (Phase 2) call it in their test module. The
suite deliberately tests behavior (Created→Updated→Unchanged, delete
idempotency), not internals.

## Property-Based Testing

Deferred (proptest was dropped from Phase 1). The dependency-graph and
evaluator are the best candidates when we add it (M2 hardening) — e.g.
"no input produces a cycle reported as acyclic", "topological order is a
fixpoint".

## CI

`cargo build` + `cargo test` on every push/PR, plus a CLI smoke test that also
generates completions for bash/zsh/fish and syntax-checks them (`bash -n`,
`zsh -n` when available), and blocking `fmt`, `clippy -D warnings`,
`cargo audit`, MSRV 1.89 check, `cargo doc` gates (see
`.github/workflows/ci.yml`).
