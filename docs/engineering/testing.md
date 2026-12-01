# Testing Strategy

Philosophy, layers, and where things live. The short version: **test the
contract, not the framework** — and never test SecretWeaver by validating
SecretWeaver's own YAML twice. For synthetic native Linux, Windows, Intel macOS
and Apple Silicon procedures and virtualization limitations, see the
[platform testing guide](platform-testing.md). The local-first workflow
[acceptance matrix](../../plans/workflow-execution-matrix-0.2.md) tracks pending
cases and blockers; it is not a passing test report.

## Core Principles

1. **The exit code is the API.** Every integration test asserts on it.
2. **Providers are tested through the shared conformance suite** — no
   provider gets a bespoke test harness.
3. **Fixtures, not fixtures-in-code.** Sample schemas/envs live in
   `tests/fixtures/` and are exercised by `tests/fixtures.rs`.
4. **What we do NOT test**: YAML/serde internals, colored output styling,
   tokio behavior, rand quality, and failure modes that cannot occur
   (e.g. filesystem disappears mid-test). The fuzz targets do drive
   `serde_yaml` hard, but only to assert *our* invariants — whatever parses
   must satisfy them — never to test serde_yaml itself.
5. **No network in tests.** Providers are faked or local (`.env` in tempdirs).

## Test Pyramid

```
        ▲  e2e (tests/e2e)          ~1 test: full lifecycle
       ▲▲▲ integration (tests/cli)  CLI binary, assert_cmd, tempdirs
      ▲▲▲▲▲▲ unit (src/**/#[cfg(test)])  parser, graph, checker, env_file, scanner, resolver

  cutting across the pyramid:
      ◆◆◆ property (tests/property)  generated graphs/states vs. independent oracles
      ◇◇◇ fuzz (fuzz/)               corpus-driven, nightly toolchain, split blocking/advisory in CI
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
├── property/
│   ├── main.rs          # shim + how to run/replay
│   ├── model.rs         # generators and the oracles they are checked against
│   ├── graph.rs         # cycle detection, topological order, fixpoint
│   ├── evaluator.rs     # requirement evaluation, condition evaluator
│   └── env_roundtrip.rs # .env read(write(x)) == x, engine report counts
├── fixtures.rs          # library-level tests over tests/fixtures
└── fixtures/            # schemas/{minimal,full_featured,with_dependencies,
                         #          with_cycle,with_conditionals,invalid_unknown_stage}.yaml
                         # env_files/{valid_local,missing_required,invalid_format}.env

fuzz/                    # separate cargo workspace, nightly only (issue #53)
├── Cargo.toml           # libfuzzer-sys + arbitrary; own workspace, own lockfile
├── fuzz_targets/
│   ├── parse_schema.rs  # bytes → YAML → parse_schema → invariants
│   └── graph_model.rs   # Arbitrary model → schema → dependency-graph invariants
├── common/mod.rs        # schema renderer + cycle/order oracles (shared)
└── corpus/              # COMMITTED seed corpus (parse_schema/, graph_model/)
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

`tests/property` (issue #27) generates inputs and checks the result against an
**independent oracle** — a deliberately naive second implementation of the same
question, so a bug is unlikely to be mirrored on both sides. proptest draws a
fresh random seed per run and shrinks a failure to a minimal counterexample.

```bash
cargo test --test property                  # ~256 cases per property (64 for the I/O-bound ones)
PROPTEST_CASES=8192 cargo test --test property   # a long run before a release
cargo test --test property -- --nocapture   # watch the cases go by
```

**Seeds and replay.** proptest's seed is random by design; what is *not* random
is the replay of past failures. Every shrunk counterexample is written to
`tests/property/proptest-regressions/<module>.txt`. **Commit those files**: they
are re-run before the random cases on every subsequent run, so a bug that was
fixed once cannot come back silently. (There are none today — that is the
point.)

| Area | Properties |
|---|---|
| `graph.rs` | generated models always parse; `build` reports a cycle **iff** a DFS oracle finds one (no cyclic graph passes as acyclic, and no acyclic graph is rejected); a topological order lists every secret once and respects every edge; sorting is a **fixpoint** (same graph twice → same order, and re-declaring secrets in topological order returns that order); acyclic-by-construction models always sort completely; an edge to an undeclared secret is reported as `UnknownDependency` naming both ends |
| `evaluator.rs` | exactly one presence issue per absent secret, and it is the predicted kind — `Missing` (error) when every dependency is present, a `skipped` warning naming the *first* absent dependency otherwise (FR-VAL-6); present secrets are never reported; the four condition forms match an oracle; `==`/`!=` and `exists`/`not_exists` are exact complements; unsupported condition shapes fail safe (false); `required_when` gates exactly what the condition selects |
| `env_roundtrip.rs` | `read(write(x)) == x` for generated keys/values through `get`, `get_all` and `list_keys` (FR-PRV-2); rewriting identical values is byte-identical and reports `Created` then `Updated`; `delete` removes exactly one key and is idempotent; `validate_stage` over a real `.env` file reports exactly the oracle's error/warning counts |

**What the generators assume** (a documented limitation of dotenv, not a bug):

- Values are drawn from the whole `char` range — line breaks, quotes,
  backslashes, `#`, `=`, control characters, unicode. Nothing is excluded: the
  provider quotes and escapes anything a naive reader would misparse, so
  `read(write(x)) == x` is expected to hold unconditionally. (Multi-line values
  became legal with the #17 hardening; before that, `\n`/`\r` had to be filtered
  out here to keep the property true.)
- Keys are `[A-Za-z0-9_]{1,16}`. A key containing `=`, starting with `#`, or
  carrying leading/trailing whitespace cannot round-trip through a dotenv file
  by construction.
- Secret names are `S`-prefixed, so YAML can never read a generated name as a
  number/bool/null instead of a string.

Property tests found one real defect on the way in: `topological_sort` walked
`HashMap`/`HashSet` iteration order, which Rust randomizes, so two runs of the
same graph could produce different (both valid) orders. It now walks
declaration indices through a min-heap — dependencies still come first, and
ties break on schema declaration order. That is what makes the fixpoint
property true and `secretweaver`'s resolution order reproducible.

## Fuzzing

`fuzz/` (issue #53) is a **separate cargo workspace** — nightly only, its own
lockfile, never touched by `cargo build`/`cargo test` at the root.

| Target | Input | Checks |
|---|---|---|
| `parse_schema` | arbitrary bytes → UTF-8 → `secretweaver.yaml` | whatever parses must serialize → parse to an identical schema (compared as sorted JSON, so `HashMap`-backed fields are stable); then all graph invariants |
| `graph_model` | `arbitrary`-derived graph model rendered to YAML | random bytes almost never parse, so this target *builds* documents that do: cyclic, acyclic, self-looping, duplicate-edge and unknown-dependency shapes, then asserts the graph invariants |

Shared invariants (`fuzz/common/mod.rs`): `build` reports a cycle **iff** an
independent DFS oracle finds one; `UnknownDependency` names a declared secret
and an undeclared dependency; a successful order covers every secret, respects
every edge, is stable when sorted twice, and is a fixpoint under re-declaration;
`evaluate_requirements` never invents a secret name.

```bash
rustup toolchain install nightly            # once
cargo install cargo-fuzz                    # once
scripts/fuzz_seed.sh                        # refresh the committed corpus (idempotent)
scripts/fuzz.sh                             # every target, 60 s each
scripts/fuzz.sh parse_schema 300            # one target, 5 minutes
cargo +nightly fuzz cmin parse_schema       # minify the corpus
cargo +nightly fuzz run parse_schema "$CRASH_ARTIFACT"   # set to a specific crash artifact first
```

**Corpus.** `fuzz/corpus/parse_schema/` is fixture-derived: every document in
`tests/fixtures/schemas`, the template `secretweaver init` writes (extracted
from `src/main.rs` so it cannot drift), plus hand-written edge cases — empty
input, document markers, anchors/aliases/merge keys, alias expansion (the
"billion laughs" shape), 60 levels of nesting, tabs and flow style, invalid
 UTF-8, deterministic binary noise. `fuzz/corpus/graph_model/` holds byte seeds
 of increasing length for the `arbitrary` driver. `scripts/fuzz_seed.sh`
 regenerates all of it, and CI fails if the committed corpus drifts from what
 the script produces. This deviates from the `cargo fuzz init` template, which
 gitignores `corpus/` — the corpus is reviewed like code here.

 "Regenerates" has to mean *byte-identically on any machine*, or that CI gate
 fails for reasons nobody changed. The script therefore generates bytes with a
 Park–Miller LCG in pure bash arithmetic, emitted through the shell's own
 `printf` octal escapes. Do not reach for `awk` here: `printf "%c", n` means
 "the byte `n`" in mawk but "the decimal digits of `n`" in gawk, and mawk's
 answer additionally depends on the locale — so an awk-based generator produced
 a corpus that differed between a mawk workstation and CI.

`scripts/fuzz.sh` runs against a scratch **copy** of the corpus, so the
committed seeds stay clean; interesting inputs it discovers are left in the
scratch directory (path printed at the end) for you to minify and promote by
hand.

**A crash is a bug report.** Reproduce it with the command above, minimize it
(`cargo +nightly fuzz tmin <target> <artifact>`), then open an issue with the
artifact attached — never commit artifacts (`fuzz/artifacts/` is gitignored).

**What it has found.** On its first run, replaying the corpus it shipped with,
`parse_schema` caught `parse_schema()` not being idempotent — and it did so on
`fixture_minimal.yaml`, the smallest document in the repository. An absent
`generate` deserialized to `None`, serde wrote that back out as an explicit
`generate: null` (an `Option<T>` field is serialized as `null` unless it carries
`skip_serializing_if`), and the unknown-key walker then rejected its own output
with `secrets.API_KEY.generate: expected a mapping`. So any schema without a
`generate` block failed to re-parse after a round trip through the types — two
of the three secrets in the `secretweaver init` template are exactly that, so
the template could not survive one either. No command serializes a schema back
to YAML today, which is why this was not a shipped regression: `init` writes a
literal template, it never round-trips the types. The bug was reachable the
moment anything did.

Two fixes, because the two halves were independently wrong:

- `Option<T>` schema fields now carry `skip_serializing_if = "Option::is_none"`,
  so a `None` is omitted instead of being emitted as `null`.
- The walker treats an explicit null as absent, through `field_present` /
  `entries_of`. This one matters for hand-written documents too: `key:`,
  `key: null` and `key: ~` all mean "not set" to serde, so a strictness check
  that demands a mapping for them was rejecting valid YAML. The walker already
  applied this rule to `provider_options.scope` and `.key_name`; it now applies
  it everywhere, instead of in two places out of nine.

Both directions are pinned by `parse_serialize_parse_is_idempotent` and
`explicit_nulls_are_treated_as_absent` in `src/schema/parser.rs`, and the
serialize → parse fixpoint remains asserted for every input the fuzzer reaches.

**CI** (`.github/workflows/fuzz.yml`): weekly short run (Mondays, 300 s per
target), `workflow_dispatch` for a longer or targeted run, and a 60 s smoke run
on pushes/PRs that touch `fuzz/**` or `src/schema/**` so the targets cannot rot.

The job is split by whether a step's outcome is *deterministic*:

- **Blocking** — the targets compile, the requested target exists, the committed
  corpus still matches the fixtures, and every committed seed replays without
  crashing a target (`scripts/fuzz.sh --replay-corpus`, which runs each seed
  exactly once with `-runs=0` and mutates nothing). A failure here is a
  regression: the checked-in state of the repository is broken.
- **Advisory** — the timed exploratory run. A crash it discovers is a *finding*,
  so it is annotated, written to the job summary and uploaded as a
  `fuzz-artifacts` artifact without blocking.

The split is what keeps an advisory step honest. `continue-on-error` alone would
let a checked-in seed that crashes a target on every single run — deterministic,
reproducible, and a real bug — be absorbed as "a finding to triage later" while
the job reported success. That happened: `fixture_minimal.yaml` crashed
`parse_schema` because `parse_schema` was not idempotent (see below), and the run
was green.

The job is not a required status check; only `build-and-test` and `audit` gate a
merge.

## CI

`cargo build` + `cargo test` on every push/PR — which includes the property
tests — plus a CLI smoke test that also generates completions for bash/zsh/fish
and syntax-checks them (`bash -n`, `zsh -n` when available). Blocking `fmt`,
`clippy -D warnings`, `cargo audit`, MSRV 1.89 check and `cargo doc` gates (see
`.github/workflows/ci.yml`). Advisory fuzzing lives in
`.github/workflows/fuzz.yml` (above), and is not a required check.
