# YAML migration preservation contract — research draft

Status: **not a production authorization**. This contract covers only the
proposed legacy-to-routing migration, not general secret add, update, rename,
or delete. `yaml-edit` remains research-only; independent review, resource
safety, parser agreement and a safe writer are still required.

## Purpose and safety boundary

Given a reviewed `MigrationPlan` bound to exact UTF-8 source bytes, construct a
candidate **in memory** or refuse without a partial result. Never log source,
candidate, editor tokens or parser errors: schema metadata can be sensitive.
A failure must not mutate a file or invoke a provider. Before any eventual
write, separately verify filesystem identity, staleness, consent, atomicity,
durability and failure recovery. A source-string equality check is not any of
those filesystem guarantees.

## Required behavior

- Add only the selected provider IDs and the routing block described by the
  plan; retain semantics of all other data and bind each ID to the reviewed
  provider instance. The source and final candidate must parse under the
  production schema path and agree with independently specified semantics.
- Preserve every original byte, its order, and its meaning, including existing
  YAML values, scalar types, quoting, whitespace, line endings and comment
  text. Insertions must not turn data into comments, comments into data, or
  change what a comment appears to describe. A byte-subsequence witness is
  necessary but **not sufficient** for this requirement.
- A header comment remains a header. An inline comment remains attached to the
  same original line and node; an insertion must not extend or split its text.
  Standalone comments before or after a node remain with that node as understood
  in the original layout. End-of-file comments must not become attached to a
  newly added routing block. Preserve blank-line separation where it carries
  that distinction. If attachment cannot be determined, **refuse**, rather
  than make a best guess.
- Source and candidate must satisfy explicit resource and supported-construct
  checks before any parser; reject duplicate keys, NUL, malformed YAML,
  unsupported aliases/anchors/merge keys/tags/directives and multiple documents.
  A conservative refusal of otherwise valid YAML is acceptable with a clear,
  redacted explanation and a manual migration path. Never silently reformat.
- Validate the exact reviewed plan and final semantics independently, record
  original-byte insertion coordinates and reconstruct the exact candidate.
  A mismatch or ambiguous boundary fails closed; a successful journal is not
  proof that comments retain their attachment.

## Current research behavior (not yet a complete implementation)

| Layout | Research evidence / intended disposition |
| --- | --- |
| Header plus inline provider comments | Synthetic block and flow fixtures assert exact output and unchanged comment bytes. The header remains before all content; inline examples retain their lines. |
| Trailing standalone comment | Refuse the tested insertion: it could become attached to routing. |
| Standalone comment adjacent to provider insertion | Refuse the tested insertion, including a whitespace-only gap. |
| `#` within quoted text or block content | Must remain data rather than a comment; needs additional corpus coverage and independent review. |
| Multiple adjacent comments, comments across nested flow/block boundaries, or exotic whitespace | Association is not established; do not regard a passing byte witness as approval. Expand tests and refuse uncertain cases. |
| Rename, replacement, removal, or moving a node | **Out of scope.** These need their own attachment, deletion and witness contracts before lifecycle editing. |

The current lexer-based proximity check is an experiment, not a complete
implementation of the required attachment policy. In particular, preserving a
standalone comment's bytes while inserting a node elsewhere in its conceptual
scope could change its apparent association without being adjacent by the
current rule. The coarse preflight limits total opening markers rather than
actual depth, and cannot demonstrate parser CPU, stack or memory bounds. The
independent comparator uses a shared JSON value model for a small, string-keyed
subset; it cannot establish arbitrary YAML equivalence. Review these limitations
before any production integration.

## Required evidence before promotion

1. A table-driven positive and refusal corpus with independent full-text golden
   outputs for each supported layout, plus Unicode, LF/CRLF, no final newline,
   nested flow/block structures and comments at every proposed insertion site.
   Include separately consented, sanitized real-world examples; do not use
   private user files without consent.
2. Differential testing of source and candidates using the actual production
   parser and a separately selected comparator, with explicit expected types
   and values. Include known disagreements and refusals; parser acceptance is
   not editor safety. Fuzz and property-test boundaries and witnesses.
3. Independent review of comment semantics, accepted grammar, parser failures,
   resource bounds, diagnostics, current versions, license obligations and
   the final locked dependency graph. This document and author-run tests are
   not an independent review.
4. Separately review and test the filesystem writer and explicit confirmation
   path across supported native platforms. No schema writes are enabled here.
