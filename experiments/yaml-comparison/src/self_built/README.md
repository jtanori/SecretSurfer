# Self-built limited migration editor: grammar spike

**Research only.** This is an in-memory, synthetic-only experiment; it is not
connected to the CLI, filesystem, provider APIs, or production dependency graph.
It is not approved for user schemas. `grammar.rs` uses only Rust's standard
library; `mod.rs` uses SecretWeaver's existing migration plan and verifier. The
comparison crate that hosts these tests also depends on the other editor
candidates, but the prototype does not call those editor APIs. A bounded test
uses `saneyaml` as a second parser, not as a production dependency or security
attestation.

## Experimental accepted grammar

The recognizer consumes the **whole input**, with no ignored nonblank lines.
It accepts at most 64 KiB, a final line ending, and consistently either LF or
CRLF. It retains original-byte offsets including complete line endings. Empty
lines are allowed; whitespace-only lines and tabs are not. A contiguous block
of comments and empty lines is allowed only before `version`; comments
(including inline and trailing comments) anywhere else are refused. Header
comments may contain Unicode; all non-header lines must be ASCII.

The fixed root order is `version`, `project`, `stages`, `secrets`, optionally
`groups`. Version must be exactly `"1"`; indentation and field spelling are
exactly as in the repository example. Unknown keys and duplicates fail closed.
Recognized fields are:

- Project: required `name`, optional `description`.
- Stages: 1–16 unique lowercase identifiers, with optional `description` and
  required `providers`; 1–64 total providers. Providers are exactly the two
  lines `- type: env_file` and `path: ...`; a path starts `.env` and otherwise
  uses only ASCII letters, digits, `.`, `_`, `/`, `-`, up to 128 bytes. Paths
  and project names can be unquoted or double-quoted. Inheritance and all
  other providers and provider fields are refused.
- Secrets: 1–64 unique uppercase identifiers. Recognized scalar fields are
  `description`, `format`, `pattern`, `example`, `sensitive`, `min_length`,
  `max_length`. The nonempty `required` stage list is mandatory; optional
  nonempty lists are `optional`, `tags`, `enum_values`, `depends_on`. Stage
  lists must use distinct existing stage names. A `default` mapping may use
  existing stage names; `generate` may have `type`, `length`, `charset`.
- Groups: optional, at most 64 unique lowercase identifiers, optional
  `description` and required nonempty `secrets` list.

Identifiers start with the appropriate ASCII letter, are at most 64 bytes,
then contain letters in the same case, digits and `_` (lowercase identifiers may
also contain `-`). YAML null/boolean-like words are rejected as identifiers.
Scalars are at most 1024 bytes: plain values consist only of ASCII letters,
digits, `.`, `_`, `/`, `-`; double-quoted values contain only printable ASCII
without `"` or backslash inside. Lists use exactly `[item, item]`, with simple
unquoted identifiers. This is deliberately **not** general YAML quoting,
escaping, flow syntax or a general-purpose parser. The downstream legacy parser
also needs to accept the exact source before a candidate can be constructed.

No comments outside the header, anchors, aliases, tags, directives, merge keys,
block scalars, escaped quotes, alternate indentation, mixed line endings, other
encodings or multiple documents are accepted. In particular, comments adjoining
a provider path or following the original document are refused, even if they
might be safe. This is a conservative attachment rule, not a proof of intent.
The repository example is now accepted, but user coverage is unknown.

## Proposal and checks

The caller provides a pre-existing `MigrationPlan`; the prototype checks it is
bound to exactly the input bytes, enumerates recognized provider sites in order
and matches plan provider owners and IDs. It inserts IDs immediately after
recognized provider paths and appends a routing block using the selected
routes and original line endings. It bounds the result to 1 MiB, supplies
original-byte offsets and insertion strings to the existing witness verifier,
and requires its semantic and routed-schema checks. Any failure returns a
static, non-echoing message. It neither obtains consent nor performs I/O.

The caller supplies a plan; the prototype does **not** enforce that the
recognizer runs before the legacy parser used to create that plan. Some tests
intentionally construct the plan first. A future integration must establish
and review the pre-parse resource/construct gate and parser limits before
processing untrusted input; these tests do not demonstrate that protection.

A complete golden expected output is checked for the repository example. A
separate synthetic test checks the source-to-candidate semantic transformation
with `saneyaml`, alongside the existing project's `serde_yaml` checks; these
are limited samples, not proof that parsers agree for every accepted input.
Unchanged bytes and successful parsing do not prove comment attachment or
filesystem safety. An independent reviewer must still challenge grammar,
spans, resource limits and parser discrepancies. A reviewed safe writer,
explicit user consent, source/identity revalidation, fallback, native writer
platform tests and old-client compatibility are separate gates.

## Coverage and next decision

The fixed synthetic corpus has 14 curated cases: six accepted (simple,
multiple providers, example, CRLF example, blanks and a header) and eight
refused (comment/construct/layout variants). This is a test inventory, **not a
real-world acceptance rate**. The mutation and boundary tests are not a fuzz
campaign or independent review. No real user schemas have been collected.

Run complete experiments in a registry-enabled environment:

```sh
cargo test --locked --manifest-path experiments/yaml-comparison/Cargo.toml
```

The recognizer's own tests also run without dependencies:

```sh
rustc --edition=2021 --test experiments/yaml-comparison/src/self_built/grammar.rs -o /tmp/grammar-test
/tmp/grammar-test
```

Next obtain a consented sanitized corpus and report refusal reasons without
recording secrets. Specify and review any additional comment/layout rules
before expanding them, challenge with differential/property/fuzz tests, and
design a guided refusal fallback. Stop and reconsider an existing editor if
real coverage or grammar soundness is inadequate. Nothing here authorizes a
schema write.
