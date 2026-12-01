# Experimental YAML mutation probe

This standalone research crate exercises `yaml-edit` with **synthetic inputs
only**. It is not part of SecretWeaver's production dependency graph or normal
CI. It does not write files or contact providers. Do not use its `candidate`
function as a migration editor: it does not refuse all unsupported YAML, prove
comment attachment or unrelated-byte preservation, or enforce stale-file,
symlink, backup, atomicity and durability rules.

The tests cover sampled flow/block mutations, comments, CRLF, a missing final
newline, a block scalar, Unicode, inheritance, duplicate keys, multi-document
input and an anchor. They check candidate semantics against the migration plan;
that check alone cannot establish losslessness. See
[`plans/yaml-editor-assessment-0.2.md`](../../plans/yaml-editor-assessment-0.2.md)
for observed behavior, unresolved blockers and the actual test environment.

For exploration in a normal development environment with registry access:

```sh
cargo test --manifest-path experiments/yaml-edit-probe/Cargo.toml
```

This research manifest pins the top-level `yaml-edit` version but does **not**
lock its transitive dependencies. The command therefore does not reproduce the
specific local source-path experiment or establish production supply-chain,
MSRV, license, advisory, native-platform or release evidence. A production
decision requires a reviewed locked dependency graph and the tests in the plan.
