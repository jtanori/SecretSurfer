# Lossless YAML editor assessment — routing migration

Status: **research only; no dependency or editor selected, no schema writes
approved.** This assessment is not release evidence or a security audit.
It supports the constraints in `finish-local-first-0.2.md` and must be revisited
against the final dependency graph and candidate version.

## Review decision

**Decision: do not adopt for production now; retain `yaml-edit` 0.3.6 as the
first candidate for further evaluation.** There is no established fatal
incompatibility, but preservation and supply-chain evidence is insufficient
for an editor of security-sensitive configuration. This is an author-led
review of the tagged source, index, upstream CI and our probe, **not an
independent security audit**. It neither approves the dependency nor the
experimental mutation algorithm. If the blocking checks below cannot be
satisfied, compare other lossless editors and the scoped
[self-built alternative](self-built-yaml-editor-0.2.md) before selecting one.

| Criterion | Review finding | Decision / next evidence |
| --- | --- | --- |
| Function and preservation | Rowan-based lossless tree and edit APIs are promising; our 19 source-path probe tests passed, but a tested trailing comment changed apparent attachment before the conservative gate was added. Original-byte preservation alone does not preserve meaning or association. | **Block:** independent comment-placement rules and adversarial positive/refusal corpus; require source and resulting semantics and witness validation. |
| Parsing agreement | Upstream parser recovers; a separate validator reports some invalid cases. Its compatibility document records interpretations differing from other parsers. Our legacy parser is `serde_yaml`; agreement with it is not established. | **Block:** reject parser/validator errors, unsupported YAML and any ambiguity; test differential behavior against the actual legacy and routed parsers, including duplicates and complex constructs. |
| Package provenance | crates.io Git index lists 0.3.6, checksum `5df55a38673279c691015377f55503186026bc41d448892b01886cb7475cd121`, not yanked, Rust 1.70. The Git tag points to commit `780a686e5b882941b710c0ef19fd8d061d03bcc8` and the annotated tag is unsigned. Upstream publish workflow reports success, but it does not prove byte identity of the source-path probe and published crate. | **Block:** acquire the actual `.crate`, verify its index checksum, inspect contents and compare with the tag; resolve and lock its real transitive graph. This sandbox's attempt to connect to `static.crates.io` failed. |
| License | Tag manifest and README declare Apache-2.0, but no LICENSE file was found in the tagged repository tree; the repository API identifies no license. | **Block:** inspect published artifact and obtain adequate license evidence, review compliance and all transitive licenses. Manifest declaration alone is not the entire review. |
| Security and maintenance | Upstream repository is not archived. Our earlier narrow RustSec-name search found no direct `yaml-edit`/`rowan` advisory; it was not a graph audit. Upstream source contains parser recovery, mutable syntax operations and panicking assumptions that warrant threat-driven review, not an assertion of a vulnerability. | **Block:** inspect trust boundaries/resource use and full locked graph; run current cargo-audit and license/provenance checks; obtain an independent reviewer. |
| MSRV and platforms | The candidate declares Rust 1.70; repository MSRV is 1.89. Upstream [Rust CI](https://github.com/jelmer/yaml-edit/actions/runs/41247765720) on the tagged commit reports successful Windows, macOS and Ubuntu jobs. | Helpful upstream signal only. **Block:** test the actual resolved graph at 1.89 and on our own final platform matrix. |
| Filesystem safety | The library is an in-memory editor, not our path/identity/atomic replacement layer. | **Block:** separately design, test and review the writer and fallback before any in-place migration. |

### Evidence needed to close the review

1. In a registry-enabled, isolated environment, build a scratch project from
   the exact published 0.3.6 artifact with default features disabled and a
   committed/reviewed lockfile. Verify checksum and artifact license; record
   Cargo tree, licenses, advisory scan and MSRV. Do not treat a path-patched
   build or an unpinned transitive graph as equivalent. Resolve any license
   ambiguity with the maintainer or another reliable source, not assumption.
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
  status of the ultimately resolved transitive graph. The repository tree at
  this tag has no LICENSE file despite manifest/README licensing declarations;
  check the actual published crate and resolve licensing evidence before adding.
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
