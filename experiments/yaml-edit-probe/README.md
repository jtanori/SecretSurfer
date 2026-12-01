# Experimental YAML mutation probe

This standalone research crate exercises `yaml-edit` with **synthetic inputs
only**. It is not part of SecretWeaver's production dependency graph or normal
CI. It does not write files or contact providers. Do not use its `candidate`
function as a migration editor: its preliminary lexer gate has not been proven
to reject every unsupported YAML construct, and its insertion-only checks do
not prove comment attachment or semantic safety. It also does not enforce
stale-file, symlink, backup, atomicity or durability rules.

The tests cover sampled flow/block mutations, comments, CRLF and mixed line
endings, a missing final newline, a block scalar, Unicode, inheritance,
duplicate keys, multi-document input and the preliminary construct-refusal gate.
The prototype checks each edit is a single contiguous byte-range insertion,
rejects sample insertions adjacent to standalone comments, and journals edits
in original UTF-8 byte coordinates. It reconstructs the candidate and passes
an explicit insertion witness to the migration plan's byte and semantic
verifier; edits touching an earlier insertion are refused. Tests include
out-of-order edits, tampering, nested constructs and a synthetic layout corpus.
It also exercises narrowed routes bound to an exact in-memory source snapshot.
These preliminary checks cannot prove safe comment attachment, parser agreement
or file safety. It refuses inputs or outputs larger than 1 MiB and caps its
in-memory proposal at 128 providers and 1,024 routes. See
[`plans/yaml-editor-assessment-0.2.md`](../../plans/yaml-editor-assessment-0.2.md)
for observed behavior, unresolved blockers and the actual test environment.

For exploration in a normal development environment with registry access:

```sh
cargo test --locked --manifest-path experiments/yaml-edit-probe/Cargo.toml
```

The separate research lockfile pins the published dependency graph; this is
not a production dependency. Hosted published-artifact results are recorded
in the assessment, and are not equivalent to the earlier altered-manifest
source-path experiment. A production decision still requires a reviewed final
graph, licensing, security, native platforms and the remaining tests in the
plan.
