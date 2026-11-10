# Schema fuzzing (issue #53)

A separate cargo workspace: nightly only, its own lockfile, never touched by
`cargo build` / `cargo test` at the repository root.

The full write-up — what each target asserts, how the corpus is seeded, what CI
does, and what to do with a crash — lives in
[`docs/engineering/testing.md`](../docs/engineering/testing.md#fuzzing).

```bash
# once
rustup toolchain install nightly
cargo install cargo-fuzz

# from the repository root
scripts/fuzz_seed.sh              # refresh the committed corpus (idempotent)
scripts/fuzz.sh                   # every target, 60 s each
scripts/fuzz.sh parse_schema 300  # one target, 5 minutes
```

## Layout

| Path | What |
|---|---|
| `fuzz_targets/parse_schema.rs` | arbitrary bytes → UTF-8 → `parse_schema` → serialize/parse fixpoint + graph invariants |
| `fuzz_targets/graph_model.rs` | `arbitrary`-derived graph model → schema document that parses → graph invariants |
| `common/mod.rs` | schema renderer and the independent cycle/order oracles both targets share |
| `corpus/` | **committed** seed corpus (fixture-derived — `scripts/fuzz_seed.sh` regenerates it) |
| `artifacts/` | crashes (gitignored). Each file is a bug report; open an issue with it |
| `target/` | build output (gitignored) |

Two deliberate deviations from `cargo fuzz init`:

1. `corpus/` is **not** gitignored — issue #53 requires the seed corpus to be
   committed, and it is reviewed like code. `scripts/fuzz.sh` runs against a
   scratch copy so local runs do not dirty it.
2. `Cargo.lock` **is** gitignored — the package is never published and its
   targets only build on nightly, so the lock would churn without buying
   reproducibility.
