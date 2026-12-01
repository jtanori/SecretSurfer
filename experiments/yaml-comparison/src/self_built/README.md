# Self-built limited migration editor: grammar spike

**Research only.** This is an in-memory, synthetic-only experiment; it is not
connected to the CLI, filesystem, provider APIs, or production dependency graph.
It is not approved for user schemas. `grammar.rs` uses only Rust's standard
library; `mod.rs` uses SecretWeaver's existing migration plan and verifier. The
comparison crate that hosts these tests also depends on the other editor
candidates, but this prototype does not call those editor libraries.

## Experiment contract (intentionally restrictive)

The recognizer consumes the **whole** input, with no ignored lines. It accepts
at most 64 KiB of ASCII, only LF line endings and a required final LF. Fixed
order and exactly the following indentation and field spelling are required:

```yaml
version: "1"
project:
  name: test
stages:
  local:
    providers:
      - type: env_file
        path: .env.local
secrets:
  API_KEY:
    required: [local]
```

There can be 1–16 uniquely named stages, each with at least one provider,
up to 64 providers total, and 1–64 uniquely named secrets. Each provider must
be the two-line `env_file` form shown; paths begin `.env` and contain at most
128 ASCII letters, digits, `.`, `_`, `/` or `-`. Each secret has only a
nonempty `required` flow list, with existing distinct stage names separated by
`, `. Stage and project names start with a lowercase ASCII letter and contain
only lowercase ASCII letters, digits, `_`, `-`; secret names start with an
uppercase ASCII letter and contain only uppercase ASCII letters, digits, `_`.
Names are at most 64 bytes and YAML null/boolean-like words are rejected in
either case. There is no inheritance. Those limits are initial experiment
values, not production resource/security guarantees.

No comments, blank lines, CRLF, missing final newline, UTF-8 outside ASCII,
additional fields or documents, quoting except the fixed version, arbitrary
flow collections, block scalars, tags, anchors, aliases, merge keys, directives
or alternate YAML syntax are accepted. This intentionally rejects the
repository's example schema: comments, blank lines, quoted project names,
descriptions and other fields are common. Thus this grammar is **not yet a
viable general user experience**, and has not been measured against any real
user corpus. An otherwise valid schema being refused is expected, not an error
in that schema.

## Proposal and checks

The caller provides a pre-existing reviewed `MigrationPlan`; the prototype
checks it is bound to exactly the input bytes, enumerates recognized provider
sites in order and matches the plan's provider owners and IDs. It inserts an
ID after each path line, then appends a routing block with the plan's selected
routes. It bounds the resulting text to 1 MiB, supplies original-byte offsets
and insertion strings to the existing witness verifier, and requires that
verifier's semantic/routed-schema checks pass. Any failure returns a static,
non-echoing message. No file or provider operation is performed.

The plan and verification use the project's `serde_yaml` parser; their
agreement is **not independent parser agreement**. Nor do static acceptance,
unchanged bytes, unit tests, or witness checks establish general YAML grammar
soundness or safety. An independent reviewer must challenge accepted syntax,
span calculations, comment rules, resources and parser discrepancies before
any proposed promotion. A separate safe writer and explicit user consent,
source/identity revalidation, fallback, native-platform tests and old-client
compatibility remain required. Never widen this subset merely to pass a test.

## Experiments and next decision

The recognizer's own tests can run without dependencies:

```sh
rustc --edition=2021 --test experiments/yaml-comparison/src/self_built/grammar.rs -o /tmp/grammar-test
/tmp/grammar-test
```

The complete in-memory plan/witness tests run with the comparison crate:

```sh
cargo test --locked --manifest-path experiments/yaml-comparison/Cargo.toml
```

Tests cover exact output, multiple providers, narrowed/empty routes, stale
source, fixed unsupported forms, limits and deterministic single-byte
mutations. They are not exhaustive fuzzing, independent review, or platform
writer tests. Next: specify comment attachment and a safe fallback, obtain a
consented sanitized corpus and report recognized/refused counts by reason;
only then decide whether narrowly extending the grammar is justified. If
coverage is poor or grammar soundness cannot be defended, stop and reconsider
an existing editor or guided alternative. Do not collect user secret values.
