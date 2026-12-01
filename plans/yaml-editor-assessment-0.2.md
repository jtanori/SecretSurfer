# Lossless YAML editor assessment — routing migration

Status: **research only; no production dependency or schema writes approved.**
The comparative evaluation below selects a preferred candidate for the next
research phase, not for production. This author-led assessment is not an
independent security audit or release evidence. It supports the constraints in
`finish-local-first-0.2.md` and must be revisited against the final graph.

## Review decision

**Direction: select `yaml-edit` 0.3.6 as the primary in-memory editing
foundation, subject to adoption gates; do not add it to production or enable
writes yet.** The expanded [parser and editor decision](yaml-parser-options-0.2.md)
compares `rust-yaml`, `yaml-rust2` and the [self-built spike](self-built-yaml-editor-0.2.md).
The latter remains a research and fallback option, not the primary path.
`yaml-edit`'s published source matches the reviewed tag, its probe has broader
migration coverage, and it has no identified hard incompatibility with our
required line endings. This is not a production-adoption decision: comment
attachment, parser agreement, adversarial limits, writer safety and an
independent review remain blockers. Licensing still needs ordinary distribution
and transitive-dependency compliance review, but the missing bundled license
file alone is not treated as a veto. If the substantive gates cannot be met,
revisit `saneyaml` and the [self-built alternative](self-built-yaml-editor-0.2.md).

This is an author-led review of published artifacts, tagged source, upstream
issues and synthetic tests, **not an independent security audit**. It approves
neither the dependency nor the experimental mutation algorithm for production.

| Criterion | Review finding | Decision / next evidence |
| --- | --- | --- |
| Function and preservation | Rowan-based lossless tree and edit APIs are promising; our 19 source-path probe tests passed, but a tested trailing comment changed apparent attachment before the conservative gate was added. Original-byte preservation alone does not preserve meaning or association. | **Block:** independent comment-placement rules and adversarial positive/refusal corpus; require source and resulting semantics and witness validation. |
| Parsing agreement | Upstream parser recovers; a separate validator reports some invalid cases. Its compatibility document records interpretations differing from other parsers. Our legacy parser is `serde_yaml`; agreement with it is not established. | **Block:** reject parser/validator errors, unsupported YAML and any ambiguity; test differential behavior against the actual legacy and routed parsers, including duplicates and complex constructs. |
| Package provenance | The hosted research run downloaded the published 0.3.6 archive and verified its index checksum `5df55a38673279c691015377f55503186026bc41d448892b01886cb7475cd121`. All 61 published `src/` files matched tag `v0.3.6` byte-for-byte. The tag points to `780a686e5b882941b710c0ef19fd8d061d03bcc8` and is unsigned. | Source identity evidence improved, but it is not a signed provenance attestation. The research lockfiles are separate from the production graph; review the actual final graph before adoption. |
| License | The published 0.3.6 manifest and tagged manifest declare SPDX `Apache-2.0`; the [crate page](https://crates.io/crates/yaml-edit) links to the [Apache 2.0 terms](https://choosealicense.com/licenses/apache-2.0/). The README refers to a LICENSE file, but none was found in the tag or published archive. | The SPDX declaration is affirmative license evidence; a missing packaged copy does **not** itself make the license unknown or invalid. Treat the absent file as a packaging discrepancy, not an automatic veto. Before distribution, review obligations, existing notices and the complete transitive graph; include applicable license texts and notices as required. |
| Security and maintenance | Upstream repository is not archived. Hosted cargo-audit passed the combined comparison lockfile with the two existing visible unmaintained warnings for `sodiumoxide` and `unsafe-libyaml`; no vulnerabilities were reported. Upstream parser recovery and mutable syntax operations warrant threat-driven review, not an assertion of a vulnerability. | **Block:** independent review of trust boundaries, resource use and exact final graph; refresh audit before adoption. Audit does not cover unreported issues or prove safety. |
| MSRV and platforms | The candidate declares Rust 1.70; repository MSRV is 1.89. Our hosted published-crate comparison passed six tests at Rust 1.89 and 1.97 on Linux and 1.97 on Windows, with Windows warnings described above. Upstream [Rust CI](https://github.com/jelmer/yaml-edit/actions/runs/41247765720) on the tagged commit reports successful Windows, macOS and Ubuntu jobs. | Helpful initial evidence, not final product MSRV/platform evidence. **Block:** resolve Windows build warnings and run the native product matrix on the final graph and candidate. |
| Filesystem safety | The library is an in-memory editor, not our path/identity/atomic replacement layer. | **Block:** separately design, test and review the writer and fallback before any in-place migration. |

### Evidence needed to close the review

1. The published artifact and a separate research lock have been checked in
   hosted CI as described below. The SPDX declaration and publicly available
   Apache 2.0 text identify the declared license; maintainer confirmation is
   not required merely because the archive omits a LICENSE file. Before
   distributing, complete applicable notice/license-text obligations and
   review transitive license compliance and provenance for the **actual final
   production graph**. Ask the maintainer or a qualified reviewer if an actual
   unresolved rights or compliance question arises. Refresh audit and MSRV
   evidence. A research lock or path-patched build cannot stand in for the
   final graph.
2. Expand the synthetic probe: parser/validator error recovery, duplicate and
   explicit keys, anchors/tags/aliases/directives/merges, quoting, comments,
   multiline scalars, nested flow/block collections, UTF-8/CRLF and adversarial
   bounds. Compare against the legacy parser and intended routed model, plus
   independent expected text. Fuzz/property-test insertion boundaries and comment
   attachment, with deterministic refusal for every unproven layout.
3. Obtain an independent review of the actual package, exact supported subset,
   redaction, denial-of-service limits, error handling and writer design. Fix
   and re-review findings. Run the platform matrix and final locked CI. Only
   then make an explicit adopt/reject decision for a specified graph and scope.

If these checks fail, the candidate is rejected for the affected scope, not
silently widened or waived. If registry or reviewer access remains unavailable,
this decision remains blocked rather than guessed. The self-built plan is a
sizing alternative, not authorization to start a production custom parser.

## Comparative evaluation and published-crate evidence

[Hosted research run 46648231398](https://github.com/jtanori/SecretSurfer/actions/runs/46648231398)
used actual crates.io artifacts, not the earlier path-patched sources. The
research-only [comparison crate](../experiments/yaml-comparison) pinned a
separate 200-package graph. Cargo verified registry checksums; an independent
script also SHA-256-checked the three candidate archives against the index and
compared each archive's entire `src/` tree with its Git tag. Only `src/` was
compared: manifests, packaging, generated files and other content were not
claimed identical. Hosted Linux Rust 1.97 ran 5 comparison tests and 19
`yaml-edit` probe tests; Rust 1.89 ran the 5 comparison tests. Research graph
cargo-audit passed with the two existing unmaintained warnings. In the later
[run 46649598222](https://github.com/jtanori/SecretSurfer/actions/runs/46649598222)
at `c4722e6`, the expanded six comparison tests passed on hosted Linux at Rust
1.89 and 1.97 and on hosted Windows at 1.97; the 19 probe tests also passed on
Linux. Windows emitted an unused `pid` warning in the existing shell provider
and linker warning `LNK4098` for conflicting default C runtimes; investigate
before relying on a Windows release build. The macOS job in that run was
cancelled while queued and did not execute. A later [research run 46653951713](https://github.com/jtanori/SecretSurfer/actions/runs/46653951713)
passed 16 comparison tests on hosted macOS, Windows and Linux, and on Linux
MSRV 1.89; it is still synthetic, in-memory evidence, not the final platform
matrix. These tests used synthetic schemas and did not
write user files or contact providers. Hosted Windows is a useful initial
baseline, not our final native writer/platform matrix.

| Option | Findings | Decision for this scope |
| --- | --- | --- |
| [`yaml-edit` 0.3.6](https://github.com/jelmer/yaml-edit/tree/v0.3.6) | SHA-256 `5df55a38673279c691015377f55503186026bc41d448892b01886cb7475cd121`; all 61 `src/` files matched the unsigned source tag. Its published archive has no license file; manifest declares Apache-2.0 and the standard terms are publicly available. The 19 tests include accepted anchors that need a separate refusal gate, and a trailing-comment case the probe refuses. | **Selected conditional direction, not production approved.** Comment safety and independent review are unresolved; normal licensing, attribution and distribution checks still apply. |
| [`saneyaml` 0.3.1](https://github.com/jskoiz/saneyaml/tree/v0.3.1) | SHA-256 `6e74c3993fc6dedb2b911ff35e214dc47a725993504349af833483ce6ccfd937`; all 17 `src/` files matched the unsigned tag; published archive includes MIT `LICENSE.md`. A fixed synthetic block/flow migration passed our semantic verifier and per-operation insertion-only check; CRLF sample retained CRLF. In a trailing-comment case it inserted the routing block **before** the old tail comment, which can change apparent attachment despite unchanged comment bytes and semantically correct YAML. Upstream documents and tracks resource/semantic issues in this exact version: [#75](https://github.com/jskoiz/saneyaml/issues/75), [#76](https://github.com/jskoiz/saneyaml/issues/76), [#77](https://github.com/jskoiz/saneyaml/issues/77), [#78](https://github.com/jskoiz/saneyaml/issues/78), [#79](https://github.com/jskoiz/saneyaml/issues/79). These are unresolved upstream reports, not independently reproduced here; effects depend on entry points and inputs. | **Do not select now.** A narrower acceptance gate, rejecting anchors/merges, stricter resource bounds, and fixes/review of applicable upstream issues might make it a viable fallback. Its optional `edit_file`/`finish_to_file` is not approved as our filesystem writer. |
| [`astral-yaml-serde` 0.0.3](https://github.com/astral-sh/astral-yaml/tree/v0.0.3) | SHA-256 `09953299405a6bf2ff72e906f98d99c1ec5eaf53834e436d10e528a3cb103323`; all 40 published `src/` files matched its tag. The tested `EditableYaml::parse` converts CRLF to LF before any edit; the published archive contains no license file, although its manifest declares MIT OR Apache-2.0. | **Do not use this editable API/version for lossless in-place migration:** its normalization violates the required unchanged-byte behavior on accepted CRLF files. A lower-level or later API is not ruled out, but was not established suitable. |
| [`saphyr`](https://github.com/saphyr-rs/saphyr) / `serde_yaml` | Their documented tree/load and emit APIs are semantic parsers/serializers; we have not established a lossless comment-preserving editing path. Plain deserialize/re-serialize cannot satisfy our preservation contract. | **Not a drop-in lossless editor.** May remain useful as independent semantic comparators, subject to their own reviews. |
| Self-built restricted editor | See [sizing and design](self-built-yaml-editor-0.2.md): the in-memory spike handles a narrow grammar but lacks real-world coverage and lifecycle operations; independent semantic checks, refusal and fallback remain work. | **Research fallback, not production approved.** Much of its writer, platform and review cost is shared with the library options; an ad hoc scanner is not enough. |

The `saneyaml` tests do not prove safe comment attachment or general byte
preservation: they are a deliberately small comparison, not a production
implementation. A trailing comment's association is context-dependent; our
result shows a material **risk**, not a claim that every such edit changes the
original author's intent. In a separate synthetic check `saneyaml::edit` accepted
an anchor that our `yaml-edit` probe rejected; that is an API observation, not a
vulnerability. Either candidate needs an independently reviewed construct gate.
The high-level editor and low-level API have different
resource-option behavior; do not generalize an upstream issue beyond its named
entry point. The `astral` finding is specific to 0.0.3's `EditableYaml` API,
not every later release or lower-level parser. A separate source inspection of
[`v0.0.8` `editable.rs`](https://github.com/astral-sh/astral-yaml/blob/v0.0.8/crates/astral-yaml-serde/src/editable.rs)
found the same explicitly documented CR/CRLF-to-LF normalization and possible
BOM insertion in `Editable<T>`; we did not test or verify the published 0.0.8
artifact, nor review its other APIs. Its newer API therefore does not resolve
this specific high-level preservation mismatch on the source evidence.

No selection removes the need for an independent reviewer, a guided fallback,
separate filesystem-writer security review, or final-commit platform and release
gates. The comparative graph is intentionally a combined experiment, not the
precise production transitive graph of any one candidate.

## Candidate: yaml-edit 0.3.6

- Source: [jelmer/yaml-edit v0.3.6](https://github.com/jelmer/yaml-edit/tree/v0.3.6),
  commit `780a686e5b882941b710c0ef19fd8d061d03bcc8`, released 2026-10-31.
  The project is not archived and the tag is recent as of 2026-11-11; that is
  not a guarantee of future maintenance or security response.
- Its README and design claim a lossless Rowan syntax tree, comment/format
  preservation and byte-identical no-op round trips. These are upstream claims,
  not evidence that our proposed mutations preserve every supported layout.
  The parser intentionally recovers from errors; its separate validator must
  also be considered. Its compatibility document describes cases interpreted
  differently by other parsers. Our existing `serde_yaml` interpretation must
  agree before an edit can be used.
- The tagged manifest declares Rust 1.70, edition 2021, Apache-2.0, and `rowan
  = "0.16"`; default features also bring optional base64 0.22. Existing project
  MSRV is 1.89. Rowan's v0.16.1 manifest declares Rust 1.77 and MIT OR
  Apache-2.0, with `rustc-hash`, `hashbrown`, `text-size` and `countme`
  dependencies. This does **not** establish the MSRV, license or advisory
  status of the ultimately resolved transitive graph. The tagged repository
  tree and published archive have no LICENSE file despite the manifest's
  declaration and README's reference. This is a packaging discrepancy, not
  evidence that Apache-2.0 is invalid; account for its terms and notices in
  the normal distribution review.
- The upstream workflow defines Linux, Windows and macOS jobs, including the
  YAML test suite; the linked run above passed on the chosen tag. This does
  not prove our own platform coverage. The YAML suite is a submodule; assess
  its exact pinned revision and test coverage when evaluating the library.
- A filename/path search in the complete RustSec advisory-db tree at commit
  `fd6f39814c4d3c359fdbe223d0280dec4933f78f` (2026-11-11) found no entries
  under crate directories named `yaml-edit` or `rowan`. This narrow lookup is
  not `cargo audit`, does not cover transitive crates or unreported issues,
  and must be repeated for the actual lockfile before adoption.

## Synthetic source-path probe (2026-11-11)

The standalone `experiments/yaml-edit-probe` crate exercises a possible
in-memory mutation, without any file writes or provider operations. Nineteen tests
passed in the isolated Linux sandbox with the unofficial Rust 1.97 repack:
block and flow provider maps; CRLF, mixed-line-ending and missing-final-newline
samples; flow root and block scalar samples; inherited, multiple providers and
quoted Unicode names; duplicate-key validation and multi-document refusal;
and a preliminary unsupported-construct gate and insertion-only checks.
For sampled block/flow examples the tests compare the complete generated text;
for other cases they check only specific properties plus our semantic verifier.
The small samples are not an exhaustive fidelity or security test.

Notable findings: the upstream parser and validator both accept an anchor,
and our semantic verifier also accepts the sampled anchored candidate. An
explicit independent unsupported-construct gate is therefore mandatory. The
prototype now rejects lexer tokens for anchors, aliases, tags, merge keys,
directives and document markers before parsing and after mutation. It requires
each edit to be a single insertion and refuses insertions in or adjacent to
certain comments. A journal projects edits onto original UTF-8 byte offsets,
refuses contact with earlier inserted regions, reconstructs the candidate, and
passes the explicit witness to the migration verifier. Tests exercise ordering,
UTF-8 boundaries, witness and candidate tampering, nested constructs, and a
synthetic layout corpus (each sample is accepted deterministically or refused).
It accepts an in-memory narrowed plan only when its source bytes match the
reviewed snapshot. These checks are deliberately conservative
(even single document markers are refused), but have not been proven complete
against parser discrepancies or all comment attachment rules. Prototype
input/output is capped at 1 MiB; proposals are capped at 128 providers and
1,024 routes.

An earlier probe with a trailing `# tail` comment placed it immediately before
the new routing block, changing its apparent attachment. The new experimental
gate refuses that sample and adjacent standalone provider comments. A pure
insertion can even change text within an existing comment; the adjacency gate
rejects the tested example. These samples do not prove the gate complete: a
future editor must validate safe insertion locations and attachment behavior,
not equate an unchanged byte subsequence with preservation. No tested mutation
authorizes applying a schema.

The probe was built offline from GitHub source archives, **not published crate
artifacts**: yaml-edit `780a686e5b882941b710c0ef19fd8d061d03bcc8`, rowan
`e25dbdf9cb7f7757eb85c74a69c8a7d4a4fae67b`, hashbrown
`025d0f58b62d074f5fd660a22fe293cdc237d589`, countme
`9e037c4293fb8ef6c1c632094349734955f06d89`, text-size
`f5048daacdf8a8b7b6ff61572f75b42b8fe657ba`, and rustc-hash
`0773e83fddff56670e107134dbd9f12e6b6ecdf4`. For offline compilation their
manifests were replaced with minimal local path-dependency manifests, and
`yaml-edit` default features were disabled. Warnings from these altered
manifests were suppressed for this exploratory test. This is **not** a test
of official crate packages, their full manifests/resolved graph, MSRV,
clippy, native platforms, or release configuration. No dependency was added to
SecretWeaver's production lockfile.

## Decision and remaining evidence

Do not add this dependency yet. First check published-crate provenance and
licensing, resolve and lock its full dependency graph, audit that graph, and
run tests under the repository MSRV and platform matrix. Build an isolated
prototype with synthetic input covering flow/block collections, ordering,
comments attached to providers, quote styles, inline comments, mixed line
endings, missing final newline, Unicode, duplicate keys, anchors/aliases,
merge keys, tags, directives and multi-document input. Reject unsupported or
ambiguous constructs; do not rely on parser recovery or a round-trip claim.
Validate both source and final semantics with the existing parser, prove that
all unrelated bytes/comments are preserved by the chosen edits, and ensure
provider IDs remain bound to the reviewed instances. Confirm resource bounds,
license compatibility and supply-chain review before using the editor.

The new in-memory `MigrationPlan::verify_candidate_semantics` checks a proposed
candidate against the plan's exact source snapshot and selected routes, with
redacted errors and a size bound. It is a necessary additional semantic check,
not a lossless editor or a write authorization. It cannot establish comment,
formatting, quoting or ordering preservation, safe YAML-construct handling,
file identity, stale-file protection, atomicity or durability. No CLI uses it
to apply a migration. The source snapshot may contain sensitive metadata and is
kept only in memory with redacted `Debug`; it must not be logged or persisted.
`MigrationPlan::verify_candidate_insertions` additionally checks an explicit,
strictly ordered, bounded witness against the exact original and candidate
bytes, then runs the semantic check. This rules out removing, reordering or
replacing original bytes under that witness, but insertion within or adjacent
to a comment can still change its meaning or attachment; anchors and other
unsupported constructs can still pass. It has no filesystem effects and is now
connected to the research-only probe, but not to any CLI writer. A future writer
must separately satisfy all remaining gates and be reviewed before enabling writes.
