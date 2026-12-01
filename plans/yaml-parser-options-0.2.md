# Decision: YAML editing and parser options

Status: **architecture direction selected; production dependency and schema
writes remain blocked.** This is an author-led review of version-pinned
source and small synthetic tests, not an independent security audit, license
opinion, final platform matrix, or release approval.

## Decision

**Choose `yaml-edit` 0.3.6 as the primary in-memory editing foundation,
conditional on closing its licensing, security and integration gates.** Do
not replace the production parser or enable any writer yet. Use a narrow,
reviewed supported-subset/refusal gate, the existing source-bound migration
plan, insertion witness, semantic verification and a separately reviewed
filesystem writer around it. Later lifecycle operations need their own edit
contracts and verification; an insertion-only migration witness is not a
proof for deletes or replacements.

Why: `yaml-edit` is the only named candidate with a purpose-built lossless
syntax tree and practical in-memory mutation API. Its earlier published-crate
probe and the existing self-built spike show that even a lossless tree needs
strict comment-placement and parser-agreement gates. The alternative parser
APIs below are not drop-in lossless editors, and our bespoke grammar has no
established real-world coverage, supports only `env_file` in a restricted
layout, rejects all non-header comments and does not cover lifecycle edits.
Building a generally usable source editor would shift a large, ongoing grammar
and maintenance obligation to the project. Continue to use that prototype for
research, conservative refusal ideas and differential tests, not as a competing
production writer or the primary long-term direction. If `yaml-edit` cannot
clear the gates, stop and explicitly reconsider the custom option and user
coverage rather than silently shipping it.

This is a selection of **direction**, not an assertion that the library is
secure or production-ready. The manifest declares Apache-2.0, and the crate
page links to its standard terms. The lack of a bundled license file is a
packaging discrepancy, **not an automatic license veto**; normal compliance,
redistribution and transitive-graph checks remain. The actual dependency graph,
package provenance, parser agreement, resource limits, comment attachment,
independent code review, safe writer, compatibility, fallback UX and native
final-commit platform matrix are separate gates. No release, provider mutation,
or local schema write is authorized.
See [the detailed editor assessment](yaml-editor-assessment-0.2.md) and
[self-built sizing](self-built-yaml-editor-0.2.md).

## Requirements and outcome

| Requirement | yaml-edit 0.3.6 | rust-yaml 1.1.0 | yaml-rust2 0.13.0 | Restricted self-built spike |
| --- | --- | --- | --- | --- |
| Migration preserving existing comments, whitespace and spelling | Lossless CST and edits, but insertion and attachment safety need our gate/review. | Comment-aware parse/emit is not byte-lossless in our sample, changes types and comments; in-place editing API is [open](https://github.com/elioetibr/rust-yaml/issues/40). | Scanner skips comments and emitter regenerates YAML; not lossless. | Preserves original bytes for recognized insertion-only subset; deliberately refuses most comments and YAML constructs. |
| Secret lifecycle editing | Possible in principle with CST APIs, but not yet specified/tested for our operations. | No established lossless in-place API. | Not an editing API. | Not designed or sized for replacements/deletions. |
| Parser agreement/security | Recovering parser requires independent errors/construct gates and `serde_yaml` agreement. | `secure()` has documented limits but the tested high-level API accepts duplicate keys despite its configuration; not a trusted verifier without fixes. | Independent implementation may help differential tests, but raw NUL truncation in tested version and alias/resource behavior need gates and review. | Both candidate and verifier rely on existing `serde_yaml`; grammar soundness, pre-parse gate and independent review remain open. |
| Evidence/licensing | Archive checksum and tag `src/` parity verified; declared Apache-2.0, with a missing bundled license file recorded as a packaging discrepancy. Normal redistribution and transitive compliance review still applies. | Published archive/tag `src/` parity and MIT/Apache license files observed; no production graph review. | Published archive/tag `src/` parity and MIT/Apache license files observed; basic-maintenance policy. | No additional editor crate, but more owned parser/grammar and review burden. |
| Filesystem safety | Separate safe writer required. | Separate safe writer required. | Separate safe writer required. | Separate safe writer required. |

## Published-parser experiments

The isolated [`yaml-parser-review`](../experiments/yaml-parser-review) research
crate pins `rust-yaml = 1.1.0` and `yaml-rust2 = 0.13.0` with default features
**disabled**, and never writes schemas or calls providers. Hosted [run
46703368223](https://github.com/jtanori/SecretSurfer/actions/runs/46703368223)
used published registry packages on Linux with Rust 1.97 and passed five small
synthetic tests. That job requested 1.89 but the repository's toolchain override
selected 1.97. After explicitly setting `RUSTUP_TOOLCHAIN`, [run 46705289412](https://github.com/jtanori/SecretSurfer/actions/runs/46705289412)
passed the five tests with verified Rust 1.89 on hosted Linux and Windows. A
later [run 46705401453](https://github.com/jtanori/SecretSurfer/actions/runs/46705401453)
passed the strengthened assertions on Linux and Windows and its Linux audit
job, but its macOS job was cancelled while queued without executing steps; the
overall run failed and provides no macOS result. The separate research lock is
not the production lock. Each
archive's SHA-256 matched the index, and every `src/` file matched its tagged
GitHub archive: `rust-yaml` 41 files, checksum
`3597280f43f5f5c9b7e7f281eab078651cf3a551a439e86d9506fe3a85d74f1d`;
`yaml-rust2` 7 files, checksum
`57e5b818a27a4cd30884ea380857a5e56f7ec3ba24a3990a3cc0b95af3238e18`.
Both crate archives contained MIT and Apache license files. Matching `src/`
is not a comparison of every packaged file, signed provenance, independent
review, license clearance or a security audit. A later locked-graph
[cargo-audit job](https://github.com/jtanori/SecretSurfer/actions/runs/46703855396)
passed for the 22-package research graph; advisory scanning cannot identify
unknown defects or substitute for source review.

### rust-yaml 1.1.0

- [Tagged source](https://github.com/elioetibr/rust-yaml/tree/v1.1.0) declares
  MIT OR Apache-2.0 and Rust 1.85; our small published graph compiled and ran on
  Rust 1.89 on hosted Linux and Windows. This does not establish MSRV/platform
  support of a future production graph.
- In a synthetic `YamlConfig::secure()` / `load_str` test,
  `allow_duplicate_keys` was false and strict/safe flags true, yet `key: first`
  followed by `key: second` returned success with the second value. This is
  observed for this API, version and input; do not generalize to all APIs.
  `Yaml::parse_yaml_string` in the tag passes `limits` into the constructor,
  but we did not find `allow_duplicate_keys` propagated there. The same API
  accepted one raw NUL in a plain scalar rather than rejecting that invalid
  YAML character. We did not independently audit the entire parser. No
  production trust should be placed in that configuration until the behavior
  is fixed or guarded and reviewed.
- With the comment-preserving RoundTrip API, a short CRLF fixture containing
  header, inline and trailing comments emitted LF, duplicated header/inline
  comments, lost the trailing comment and changed quoted string `version: '1'`
  to unquoted `version: 1`. Reparsing that output changes the version value
  from string to integer in our sample. This is not a claim that every input
  fails; it suffices to reject this API for our preservation contract.
- A configured 32-byte maximum rejected one oversized input; this does not
  establish that every size, depth, alias or time limit is effective. Its
  [tagged `streaming_async.rs`](https://github.com/elioetibr/rust-yaml/blob/v1.1.0/src/streaming_async.rs)
  contains an `unsafe` memory-map call behind the async module, with an upstream
  warning about a mutable/truncated file and SIGBUS. Therefore the blanket
  claim **"zero unsafe code" is inaccurate across feature combinations**;
  this optional path was not enabled in our tests. Safe Rust, when used, does
  not by itself bound resource consumption or guarantee logic correctness.
- Upstream issues [#29](https://github.com/elioetibr/rust-yaml/issues/29)
  and [#40](https://github.com/elioetibr/rust-yaml/issues/40) acknowledge
  unfinished quote-style and in-place comment-preserving edit capabilities.
  Upstream conformance and security descriptions are claims, not our audit.

### yaml-rust2 0.13.0

- [Tagged source](https://github.com/Ethiraric/yaml-rust2/tree/v0.13.0) declares
  MIT OR Apache-2.0 and Rust 1.85. Source is pure Rust; a text search of the
  candidate `src/` found no `unsafe` keyword. That is not a full transitive
  unsafe-code audit, proof of compliance, or denial-of-service protection.
  The project states it receives [basic maintenance only](https://github.com/Ethiraric/yaml-rust2/issues/26).
- Its low-level event parser exposes markers, but the scanner skips comments;
  semantic `YamlLoader`/`YamlEmitter` is not a source-preserving editor. Our
  no-op sample lost comments, changed flow formatting and inserted a document
  marker. Upstream [#81](https://github.com/Ethiraric/yaml-rust2/issues/81)
  also reports emitter scalar-type changes (not independently reproduced in
  this review).
- We reproduced [#83](https://github.com/Ethiraric/yaml-rust2/issues/83) on
  published 0.13.0: a raw NUL within a plain scalar made `YamlLoader` succeed
  on the prefix and silently omit the following key. A strict pre-parse NUL
  rejection is necessary if considering this version even as a secondary
  parser; it does not settle all other resource or parser-agreement concerns.
  It rejected a small duplicate-key sample, unlike the tested rust-yaml API.
- Upstream describes the crate as YAML 1.2 compliant and tests against the YAML
  test suite. We did not independently verify universal compliance; the open
  issue and observed truncation mean that claim is not an adequate security
  guarantee for this use case.

## Incremental editor milestone

The research-only `yaml-edit` probe now applies a coarse byte preflight before
its lexer and migration planner: it refuses most C0 controls and DEL, limits
input and line size, leading indentation, and the total number of raw flow
opening characters. This is intentionally over-restrictive (including inside
comments and quoted text); it is **not** a YAML depth check, a demonstrated
resource bound, or a production input gate. The existing construct refusal,
per-operation insertion journal and semantic verification remain separate.

On code commit `6729e1f`, [research run 46721213445](https://github.com/jtanori/SecretSurfer/actions/runs/46721213445)
passed all 21 editor-probe tests on hosted Linux (Rust 1.97 and configured MSRV
1.89) and Windows (Rust 1.97). These include generating an in-memory candidate
from the repository example in both LF and CRLF, verifying it against its
plan and refusing a changed source snapshot. The research graph audit and
comparison jobs passed on Linux; the macOS job was queued when recorded, so
there is no macOS result for this run. [Standard CI 46721213440](https://github.com/jtanori/SecretSurfer/actions/runs/46721213440)
passed on that code commit. These are synthetic tests, not independent review,
parser agreement, untrusted-input safety, a production integration or native
final-writer evidence. No file or provider writes were added. The next editor
work is to establish a differential accepted/refused corpus, a full operation
and comment-attachment contract, and independently review the pre-parse gate.

## Remaining decision gates

1. Complete ordinary Apache-2.0 distribution and attribution checks and
   review all transitive licenses, locked artifact provenance, maintenance and
   current advisories. Do not treat an absent bundled LICENSE file by itself as
   an unknown or invalid license; seek additional clarification only if an
   actual unresolved rights or compliance question remains.
2. Independently review the candidate version, accepted grammar, parser error
   handling, resource and secret-redaction threat model. Differentially test
   accepted *and refused* cases against the actual production parser and a
   separately chosen comparator, including duplicates, NUL, aliases, comments,
   CRLF, quoted values and malformed input. Guard before invoking parsers.
3. Specify and test comment attachment and edit witnesses for each operation;
   use a consented sanitized compatibility corpus, property/fuzz tests and
   explicit failure/fallback behavior. Do not rely on unmodified original bytes
   alone as proof of meaning or comments.
4. Build and independently review the safe filesystem writer and explicit
   confirmation path; then test native Linux, Windows and macOS targets,
   cancellation, staleness, link/path attacks and failure recovery. The
   current work performs no disk edits.
5. Decide adoption on the exact final graph and artifacts, with separate
   release authorization. If a blocking gate fails, revisit alternatives; do
   not silently convert this conditional direction into permission to write.
