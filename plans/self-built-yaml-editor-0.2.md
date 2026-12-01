# Self-built schema editor — scoped alternative and sizing

Status: **research spike underway; no production editor or schema writes
approved.** Companion to [yaml-editor-assessment-0.2.md](yaml-editor-assessment-0.2.md)
and the binding [execution plan](finish-local-first-0.2.md). No estimate below
is a commitment.

The [in-memory grammar spike](../experiments/yaml-comparison/src/self_built/README.md)
implements a deliberately restricted full-input recognizer and candidate generator,
without using an editor library. It accepts the repository example and uniform
LF/CRLF under conservative comment rules; most YAML syntax is still refused.
This is not ready for users. Real-world coverage, independent review, comment
handling, general parser agreement and fallback remain unproven. The expanded
[decision](yaml-parser-options-0.2.md) now selects `yaml-edit` conditionally as
the primary research/integration direction; keep this spike as a fallback and
source of conservative checks. Neither option is production approved.

At code commit `ad47126`, [research run 46653951713](https://github.com/jtanori/SecretSurfer/actions/runs/46653951713)
passed all 16 combined comparison tests (10 self-built, 6 editor comparison)
on hosted Linux at Rust 1.89 and 1.97, and hosted Windows and macOS at 1.97.
The 19 separate yaml-edit probe tests and research graph audit also passed on
Linux. Standard [CI 46653951914](https://github.com/jtanori/SecretSurfer/actions/runs/46653951914)
passed; its release job was skipped. Windows emitted the existing unused `pid`
and linker `LNK4098` warnings, which remain to be investigated. These hosted
in-memory tests are not a native filesystem-writer matrix, independent review,
fuzz campaign, or product-release evidence.

The widened code at `625a0d4` passed all 20 combined tests on hosted Linux
at Rust 1.89 and 1.97 and on Windows at 1.97 in [research run 46663147187](https://github.com/jtanori/SecretSurfer/actions/runs/46663147187);
its macOS job was queued when recorded. The earlier `ee4b670` version passed
20 tests on macOS, but its Windows tests failed because checkout converted the
text fixtures to CRLF before the tests constructed CRLF cases. Test-only
fixture normalization was then added and the Windows tests passed; production
input is never normalized. The later [run 46664849121](https://github.com/jtanori/SecretSurfer/actions/runs/46664849121)
passed all 20 comparison tests on hosted Linux, Windows and macOS, the Linux
Rust 1.89 job, the 19 separate probe tests and the research audit. These
results do not establish final platform coverage. The fixed synthetic corpus
records six accepted and eight refused cases, not a population acceptance rate.

## Decision boundary

The self-built spike is an in-memory fallback, not an adoption approval. The
selected direction and reasons are in [the comparison](yaml-parser-options-0.2.md).
Revisit this alternative if the chosen library cannot clear its gates. A custom
editor does not remove the need for a filesystem writer, an independent review,
platform evidence, or a guided fallback. Existing `serde_yaml` can check
semantics but its deserialize/serialize path is not a lossless editor. Regex,
line matching, indentation guesses or unchanged-byte checks alone are not
sufficient to identify safe YAML edit sites.

## Minimum viable scope

Build a **restricted, insertion-only schema migration editor**, not a general
YAML parser or formatter. Support a precisely documented subset of ordinary
legacy schemas and insert only provider instance IDs and a routing block from
a confirmed, source-bound migration plan. Preserve all existing bytes and
explicitly reject documents outside the supported grammar, including ambiguous
comment attachment, anchors/aliases, tags, directives, merge keys, duplicate
keys, multiple documents, ambiguous encodings/line endings or layout. Reject
rather than silently normalize. The exact acceptable grammar and comment rules
must be specified and independently reviewed before implementation. A narrow
subset risks rejecting many real projects; measure this with a **consented,
sanitized, non-secret** sample corpus before adoption. Do not silently widen it.

A single insert can still change a comment, scalar, indentation, or meaning;
byte preservation and a semantic parse alone do not prove safe placement. Do
not pretend scanning a few YAML tokens is a complete parser. Design needs a
sound way to recognize the entire accepted subset and safe offsets, independent
legacy and resulting-schema parse/semantic comparisons, and a witness tying
every edit to the exact reviewed snapshot and provider configuration. Fail
closed on disagreement, error recovery, unknown constructs and resource limits.
The existing in-memory `MigrationPlan` and insertion witness are reusable
checks, not a proof that the edit location is safe.

A guided refusal/fallback must protect the original, show the proposed changes
and explain a safe, explicit path without requiring the user to learn YAML.
The actual fallback UX and how it preserves data remain design work; emitting a
new normalized file and calling it lossless is not sufficient. Legacy schemas
retain their semantics; older clients must reject routed schemas rather than
silently fan out.

## Refusal and fallback design (not implemented)

The prototype returns only a static refusal and is not connected to the CLI.
The eventual guided workflow should keep the original project and legacy
behavior unchanged, explain that no automatic migration or provider operation
occurred, and offer an explicit return to the legacy workflow. It may show
categories such as unsupported layout or ambiguous comment, without echoing
schema values, paths, names or commands by default. Diagnostics and previews
must be opt-in, redacted and never transmitted; any export requires a separately
reviewed, secret-safe design.

Do not offer a normalized replacement as if it were lossless. A future guided
conversion would need to account for every retained schema field and comment,
show exact proposed changes, obtain explicit consent, and pass source/identity,
semantic, compatibility and separately reviewed writer checks. Until that
alternative is designed and implemented, unsupported users can remain on the
legacy workflow or seek assistance; a genuinely guided no-YAML conversion is
an **open requirement**, not a completed fallback. In particular, no routed
write, new file, overwrite, provider call or auto-retry follows from refusal.

## Work breakdown and rough effort

Illustrative **engineer-days of active work**, not elapsed time; broad ranges
reflect uncertainty and may overlap. Assumes one experienced Rust engineer,
existing `MigrationPlan`/test fixtures, no new provider behavior, and access to
native test machines. Reviewers and maintainers add calendar delay. This is not
a substitute for estimating after a grammar spike.

| Work package | Rough effort | Deliverable / uncertainty |
| --- | ---: | --- |
| Grammar, threat model, fallback and real-world compatibility spike | 3–6 days | Explicit acceptance/refusal grammar, representative sanitized corpus; a no-go if safe recognition cannot be justified. |
| Restricted recognizer, offset mapping and bounded insertion engine | 6–12 days | UTF-8/CRLF handling, insertion witnesses, comment/scalar/flow boundaries and parser agreement. Complex layouts may force a narrower subset. |
| Semantic verification and migration integration | 3–6 days | Exact snapshot and stable provider bindings, legacy/routed compatibility, previews and refusal UX; not provider writes. |
| Safe cross-platform filesystem writer | 8–15 days | Shared for either editor: identity/link/race/stale checks, secure staging, permissions, replacement, failure recovery and durability; OS guarantees must be specified, not assumed. |
| Tests, corpus, property/fuzz and failure injection | 7–14 days | Positive and rejection cases, adversarial layouts, independent oracles, filesystem and platform cases. |
| Documentation, independent review and remediation | 5–10 days | User fallback, threat/supply-chain review, platform evidence; review availability may dominate. |
| **Total** | **32–63 engineer-days** | Order-of-magnitude range, before major discoveries; not a schedule or release date. |

The writer and much of the testing/review are also needed with `yaml-edit`;
they are included here for a complete migration capability, not as incremental
cost of replacing that library. Removing the 8–15 shared writer days gives
**24–48 engineer-days** for the other packages, many of which also overlap with
any library option. A production-quality general YAML parser/editor would be a
much larger, open-ended project and is **not** proposed. Single-secret editing
and guided existing-project import need additional operations and are not
covered by the insertion-only migration estimate; plan and test those separately.

## Milestones and go/no-go criteria

1. **Specification spike:** define the accepted grammar, unsupported cases,
   safe comment attachment and conservative fallback. Compare coverage of a
   sanitized corpus; document refusal rate and user impact. If recognizer
   soundness cannot be explained or coverage is impractical, stop.
2. **In-memory prototype:** no file writes or provider calls; produce bounded
   candidate and insertion witness. Cross-check the legacy and candidate
   semantics; mutate all offsets/comments/encoding and test deterministic refusal.
3. **Adversarial review:** independent reviewer challenges grammar, byte spans,
   parser discrepancies, collisions, denial of service and confidentiality.
   Differential/property/fuzz tests cover both accepted and rejected inputs.
4. **Writer and integration:** separately reviewed OS-specific implementation,
   cancellation and failure injection; exact target and source revalidation;
   documented concurrency and durability limits. Refuse when guarantees cannot
   be established. No live provider operations are authorized.
5. **Final evidence:** native Windows, Linux and both macOS architectures,
   compatibility and old-client tests, reproducible locked build, audit,
   documentation and final-commit review. Follow release gates separately.

Stop and reconsider a library or guided alternative if unsupported documents
are common, comment/parse safety cannot be justified, the independent review
finds fundamental gaps, or estimates expand substantially. Neither this plan
nor research prototypes authorize in-place edits.
