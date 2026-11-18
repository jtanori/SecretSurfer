# Audit fix plan — 2026-11 security audit (SW-01 … SW-11)

- **Status:** planned; **revision 2 (2026-11-18)** — review round 1 amendments
  applied (PR #112 comment 6989604867 / `reviews/pr-112-plan-review-round1.md`;
  the review file is not present in the workspace, so each amendment is
  implemented from the comment's concrete "Planned fix" spec).
- **Inputs:** `docs/engineering/security-audit-2026-11-v0.2.0.md` (NO-GO,
  target `9f0edbe`), issues #102–#110, comments on #73 (SW-08) and #7 (SW-09).
- **Purpose:** decision-complete fix specifications. Every choice the audit
  left open is decided here, every new user-facing string is frozen verbatim,
  and every behavior gets a named test. Reviewers land each fix PR in **one
  round** by checking the code against this plan.
- **How to review a fix PR against this plan:** (1) each commit names its SW-id
  and issue; (2) each named test exists, was red on the unfixed tree, and pins
  the frozen string; (3) the PR body carries the AC checklist ticked with
  evidence. Any deviation is labeled "deviation from plans/audit-fixes-2026-11.md
  §X" in the PR body — the only acceptable reason for a second round.

## 0. Where things stand

- Audit pinned `9f0edbe` (merge of PR #100). PR #111 added the audit document.
  **PR #101 (release prep) is still open** — `main` is still `0.1.0`, so SW-08
  stands fully.
- **The audit's NO-GO is preserved until every GO condition (audit §1, items
  1–5) has evidence recorded against it.** This plan produces that evidence;
  it does not preempt it. Gate mapping below is closed only when its evidence
  exists on the release candidate.
- The stray `.env` with a live-looking `VERCEL_TOKEN` in the auditor's working
  tree (§2.5) is an operator action: **rotate that token** (maintainer ask M4).

## 1. Release-gate mapping

| Gate item (audit §8) | Closed by |
|---|---|
| 9 SW-01 + regression tests | PR-A |
| 10 SW-02 + regression tests | PR-A |
| 11 SW-03 and SW-05 fixed or accepted | PR-A (SW-03), PR-B (SW-05) |
| 12 SW-04 and SW-06 fixed or disclosed | PR-B |
| 13 Version 0.2.0 + dated changelog | PR #101 (version) + release commit (cut) |
| 14 Signed tag, artifacts, checksums | PR-D (workflow) + §3: **signed annotated tag is a hard prerequisite** (M2), independent clean rebuild with hash comparison, published `SHA256SUMS`, clean-machine verification — checksums alone are not an integrity signature |
| 15 Required status checks enforced | maintainer (SW-09 dated acceptance in PR-D closes the "or") |
| 16 Actions pinned to SHAs + lint | PR-D |
| 17 Fuzzing evidence for the RC | §3 step (fuzz corpus replay) |
| 18 Live provider conformance for the RC | §3 step (`live-push.sh`, `vercel-live-5a-5d.sh`) |
| 19 Platform matrix build | PR-D release workflow (`cargo dist plan` + tag dry run) |

GO conditions 3–4 accept dated maintainer acceptances for SW-03…SW-06 and
SW-09; this plan **fixes** all of them instead, so the only acceptance needed
is the branch-protection one (formal and dated in PR-D).

## 2. Batch strategy — four PRs, eleven findings

| PR | Scope | Issues | Why together |
|---|---|---|---|
| **PR-A** `fix(output): values never reach output` | SW-01, SW-02, SW-03 + `check --format github-actions` (SW-11 part) | #102, #103, #104, (part of #110) | One code area: `ValidationIssue` display + `format_issue` + `list` + all output sinks. One review of one layer. |
| **PR-B** `fix(providers): boundary validation and safe writes` | SW-04, SW-05 (+ undeclared-key refusal), SW-06 | #105, #106, #107 | Provider-boundary hardening; three independent commits in one review. |
| **PR-C** `fix(providers): error text and env_file fidelity` | SW-07, SW-10 | #108, #109 | env_file rewrite semantics + error policy; both P2, no release gate. |
| **PR-D** `chore(security): supply chain, release workflow, docs` | SW-08 (workflow part), SW-09, SW-11 (docs part) | #73, #7, #110 | Config/docs/supply-chain; no runtime code. |

Then: refresh **PR #101** (release notes fold in the audit fixes and the gate
outcome), merge it, and run the §7 release sequence. PR-A lands first
(release blocker); B/C/D may proceed in parallel. Each finding is exactly one
commit inside its PR.

## 3. PR-A — output layer (SW-01, SW-02, SW-03)

### SW-01 — `validate` echoes rejected values (#102)

**Decision (frozen):** drop the raw value entirely; the issue reports a
**length descriptor only** — `len=N`. A short hash (`sha256:…`) is rejected
deliberately: a hash of a low-entropy secret is a guess-verification oracle
for anyone holding the log.

**Spec.** `ValidationIssue::InvalidFormat { .. }` and `InvalidEnum { .. }`
(`src/schema/dependency.rs:49-71`) replace `got: String` with `got_len: usize`
(set at construction — `src/engine/checker.rs:130-158` and `check_format`).
`format_issue` (`src/main.rs:522-547`) renders, verbatim:

- `InvalidFormat` → `invalid format: expected {expected} (value redacted: len={got_len})`
- `InvalidEnum` → `invalid enum: value not in [{allowed}] (value redacted: len={got_len})`

No other variant interpolates a value (verified). All three output formats
flow through `format_issue` — human, JSON `issues[].detail` and
`github-actions` are fixed by this one change.

**Tests (red-first).**
- `validate_never_echoes_a_rejected_value_in_human_output`
- `validate_never_echoes_a_rejected_value_in_json_output`
- `validate_never_echoes_a_rejected_value_in_github_actions_output`
- `validate_reports_the_value_length_for_a_rejected_value`
- `enum_rejection_names_allowed_values_but_not_the_value`
  (sentinel values marked `sensitive: true`; each asserts the sentinel is
  absent from stdout **and** stderr, and the name + issue class remain.)

### SW-02 — `list` prints sensitive `default:` unmasked (#103)

**Decision (frozen):** the default branch mirrors the value branch exactly
(`src/main.rs:945-946`): a `sensitive: true` default displays `****` without
`--show-values`, and `({default})` with it. Non-sensitive defaults keep
showing `({default})` (non-sensitive values are displayed by design). The
stricter alternative (`(default set)` for everything) is rejected: it would
hide non-sensitive defaults `list` deliberately shows.

**Spec.** In `cmd_list`, the `effective_default` branch: `def.sensitive &&
!show_values` → `****`; otherwise `({default})` (unchanged). Docs (PR-D):
`default:` is masked like a value for `sensitive: true`; `default:`/`example:`
are placeholders, never real secrets. Rejecting format-failing defaults is a
non-goal.

**Tests (red-first).**
- `list_masks_a_sensitive_default_without_show_values`
- `list_shows_a_sensitive_default_with_show_values`
- `list_still_shows_a_nonsensitive_default`

### SW-03 — unescaped output reaches workflow commands and the terminal (#104)

**Decision (frozen):** two helpers in `src/main.rs` (private, next to
`format_issue`):

- `escape_workflow_command(s) -> String` — GitHub's encoding, `%` first:
  `%` → `%25`, `\r` → `%0D`, `\n` → `%0A`. Applied to **both** the `title=`
  property and the message of every `::error`/`::warning` line.
- `sanitize_display(s) -> String` — every C0 control (U+0000–U+001F, incl.
  ESC), DEL and C1 (U+0080–U+009F) replaced by `?`.

**Spec — one safe-display boundary (round-1 amendment).** `sanitize_display`
is applied at **every** sink that renders user-controlled strings, not only
`validate`/`list`: `cmd_validate` human arm and issue text, `cmd_list` name
and value columns, `cmd_push` per-key result lines, `info`/`diff` name
columns, `check` diagnostics, the top-level error handler
(`main`'s `Err` display path), and — via `escape_workflow_command` — the
`github-actions` emitter. Raw values remain internal where the code needs
them; what is rendered is sanitized. The line shape
`::{level} title=SecretWeaver::{name}: {detail}` is unchanged (tests pin it).
JSON is machine output (serde escapes controls) — values there are redacted
by SW-01/02 anyway.

**Tests (red-first).** Integration cases use **hostile keys**, not hostile
values: after SW-01 a hostile value can no longer reach output, so a
value-based test would prove nothing (round-1 amendment — the key strings are
attacker-influenceable and the schema parser does not validate them).
- `escape_workflow_command_encodes_percent_cr_lf` (unit)
- `sanitize_display_strips_c0_c1_and_esc` (unit)
- `gha_annotation_from_a_hostile_key_is_exactly_one_line` (key with embedded
  `\n::warning::FORGED` in the schema; exactly one annotation, no forged `::`)
- `human_output_contains_no_escape_bytes_for_a_hostile_key`
- `push_sanitizes_a_control_character_key_in_output` (control-char key through
  `push`; rendered result lines carry no ESC bytes)
- `top_level_error_display_sanitizes_hostile_text`

### `check --format github-actions` (SW-11 bullet, implemented here)

**Decision (frozen):** implement, reusing the emitter: check errors emit
`::error title=SecretWeaver::check: {sanitized detail}`, warnings `::warning…`;
exit-code semantics unchanged.

**Tests.** `check_github_actions_format_emits_annotations`.

## 4. PR-B — provider boundaries (SW-04, SW-05, SW-06)

### SW-04 — `shell` provider argv exposure (#105)

**Decision (frozen, revised by round-1 amendment):** inline `{{value}}`
substitution is **removed**. No expansion of the secret into the command
string can keep it out of a forked external command's argv — a template like
`external-store put {{key}} {{value}}` puts the value in `external-store`'s
argv no matter how the placeholder is rendered. The release-fix path is a
genuinely stdin-based consumer contract:

- `src/providers/shell.rs` `render_inner`: `{{value}}` in any template is a
  **configuration error**, verbatim:
  `{{value}} is no longer substituted inline: the secret is delivered on standard input — read it in the command (for example with cat, or a program that accepts stdin); see the shell provider reference`
- `exec` writes the raw value bytes to the child's stdin whenever a value is
  supplied (`push_command`, `check_command`). `{{key}}` interpolation is
  unchanged (not a secret). `pull_command`/`list_command`/`exists_command`
  unchanged.
- The provider's guarantee, stated exactly this way in the docs: **the secret
  is never placed in any process's argv or environment by SecretWeaver.** A
  user template that explicitly reads stdin and passes it onward as an
  argument (`"$(cat)"`) re-exposes it in that command's argv — the user's own
  deliberate choice, disclosed in the provider reference with the argv warning.
- Docs (providers.md, PR-D): stdin contract, the migration from `{{value}}`
  (read stdin; e.g. `external-store put {{key}} --value-stdin` or
  `… < /dev/stdin`), and the argv exposure of the explicit `"$(cat)"` pattern.

**Tests (red-first).**
- `template_with_inline_value_is_a_configuration_error` (the negative case:
  fails if `{{value}}` is ever interpolated again)
- `external_probe_sees_no_sentinel_in_argv_or_environ` (unix; the push_command
  is a real nested external probe that records its **full argv**
  (`ps -p $$ -o args=`, fallback `/proc/$$/cmdline`) and its **full
  environment** (`env`) to files and consumes the secret from stdin to a third
  file; assert the sentinel is in neither argv nor environ and the value file
  holds the exact bytes)
- `value_survives_the_stdin_transport_byte_for_byte` (spaces, quotes, trailing
  newline)
- the existing injection test (`marker not created`) **stays green unchanged**.

### SW-05 — `github_actions` runtime key names (#106)

**Decision (frozen):** `validate_secret_name`
(`src/providers/github_actions.rs:639-666`) becomes a request-boundary guard:
every `set`, `get`, `delete` and `exists` validates the key and
percent-encodes the path segment before building any URL, erroring before any
HTTP request. Frozen error (`ProviderError::Validation`):

`secret key '{key}' is not a valid GitHub Actions secret name: {reason}`

(rendered through `sanitize_display` — round-1 amendment's hostile-key
requirement). The second half — **undeclared keys** — is the agreed
refuse-by-default, its own commit: `cmd_push` (all providers) refuses source
keys absent from the schema unless `--allow-undeclared`. Frozen error:

`secret(s) not declared in the schema: {keys}; declare them in secretweaver.yaml or pass --allow-undeclared`

**Docs (round-1 amendment).** Clap help for the new flag, verbatim:
`--allow-undeclared` → `Push source keys that are not declared in the schema (default: refused)`.
`cli-reference.md` + `providers.md` document that undeclared source keys are
refused by default **across providers** and that the flag deliberately opts
out of schema enforcement, with the compatibility note: existing sources
carrying extra keys now fail until the keys are declared or the flag is used.

**Tests (red-first).**
- `gha_rejects_path_traversal_key_before_any_request`
- `gha_rejects_query_and_fragment_keys_before_any_request`
- `gha_rejects_percent_encoded_and_space_and_github_prefix_and_empty_names`
  (mock server with a catch-all that fails the test if hit)
- `gha_valid_names_still_round_trip` (existing tests stay green)
- `push_refuses_undeclared_source_keys_by_default`
- `push_allow_undeclared_opts_in`
- `push_help_lists_allow_undeclared` (discoverability, round-1 amendment)

### SW-06 — `env_file` write safety (#107)

**Decision (frozen, revised by round-1 amendment):** the no-follow policy
covers **every path component**, not just the leaf. One writer,
`write_atomic(path, content)` (new, `src/providers/env_file.rs`), used by
`write_entries`, `cmd_pull`'s output write and `cmd_init`:

1. **Component walk:** `symlink_metadata` on every component of the target
   path (each ancestor directory and the leaf). If **any** component is a
   symlink — including a parent directory — refuse:
   `refusing to write {path}: path component {component} is a symbolic link -> {target}; pass the real path`
2. **Handle-relative write (Unix):** add `libc` as a unix-only dependency; the
   parent directory is opened `O_DIRECTORY|O_NOFOLLOW`, the temp file created
   in it with `O_CREAT|O_EXCL|O_NOFOLLOW` mode `0600`, named
   `.{filename}.swtmp-{pid}-{random}`; write + `fsync`; restore the existing
   target's permission bits when replacing; `renameat` within the opened
   directory; `fsync` the directory. Any error removes the temp and leaves
   the target untouched.
3. **Residual model (documented):** on non-Unix the component walk is
   check-then-write with a documented TOCTOU race (a local attacker swapping
   components mid-operation); on Unix the directory-handle-relative
   operations close the leaf/parent race, with the walk as the refusal
   message's source. The trust model (local same-user attacker out of scope
   beyond these controls) is stated in the provider reference.

New files end `0600` on Unix; non-Unix keeps platform defaults (documented).

**Tests (red-first, `#[cfg(unix)]` where noted).**
- `new_env_files_are_0600` (unix)
- `overwrite_preserves_the_existing_mode` (unix, 0640 pinned)
- `pull_refuses_a_symlink_output_and_the_target_is_unchanged` (unix, leaf)
- `pull_refuses_a_symlinked_parent_directory` (unix; parent dir -> victim
  temp dir; victim unchanged **and no temp file created inside it**) —
  the round-1 regression for the arbitrary-file-overwrite vector
- `failed_write_leaves_the_previous_file_intact` (read-only directory)
- `no_temp_files_are_left_behind`

## 5. PR-C — fidelity and error text (SW-07, SW-10)

### SW-07 — comments, order, duplicates (#108)

**Decision (frozen):**
- **Duplicates rejected at parse time** ("normalise"/"update all" leave the
  ambiguity in place). `parse_entries` errors, verbatim:
  `duplicate key '{key}' in {path} (lines {a} and {b}); remove the stale line`
- **Rewrites become in-place merges.** `write_entries` reads the existing file
  when present and: keeps every user comment, blank line and their order;
  rewrites an existing key's own line via `format_line` (preserving `export`);
  removes lines of deleted keys; appends new keys at end of file; keeps
  `# Managed by SecretWeaver` first exactly once (inserted if absent). New
  files keep today's header-plus-entries form.

**Tests (red-first).**
- `env_file_round_trip_preserves_comments_blanks_and_order` (golden file)
- `env_file_rewrite_updates_keys_in_place_and_appends_new_ones` (golden file)
- `env_file_duplicate_keys_are_rejected_naming_both_lines`
- `set_still_updates_the_single_occurrence` (existing tests stay green)

### SW-10 — provider error bodies (#109)

**Decision (frozen, revised by round-1 amendment):** default errors display
**no remote free text at all** — not even the structured `message` field. The
provider trust boundary is "trusted for availability, not secrecy", and a
`message` field can reflect the submitted secret; truncation and control
sanitization do not redact it. Frozen shape (with the existing local
401/403/404 guidance as the hint):

`{provider} {op} failed: HTTP {status} (request id {id}){hint_suffix}`

where `hint_suffix` is one of the existing local hints (e.g. `: check the
token's scopes (401/403)`) or empty. `--verbose` remains rejected (flag
sprawl; the request id is the support handle). Applies to
`github_actions.rs:383-405` and the `vercel.rs` error path alike.

**Tests (red-first).**
- `provider_error_never_displays_remote_message_text` (mock 4xx whose
  `message` field contains a sentinel; sentinel absent from stdout **and**
  stderr; status, request id and hint remain)
- `provider_error_reports_status_request_id_and_hint`

## 6. PR-D — supply chain and docs (SW-08, SW-09, SW-11)

### SW-08 — release workflow (the part not covered by PR #101)

**Spec.** `dist-workspace.toml` (cargo-dist 0.22.0, `ci = "github"`, five
targets) has **no generated workflow**. PR-D adds the cargo-dist-generated
`.github/workflows/release.yml` (tag-triggered matrix build, checksums,
upload to the GitHub Release) and the `dist plan` PR check — the
"not exercised by CI" note becomes exercised-by-CI. Generation:
`cargo dist init` (maintainer machine if the sandbox lacks cargo-dist —
M5); the PR body pastes the `cargo dist plan` output.

**Artifact integrity (round-1 amendment).** The release sequence (§7) now
requires: a **signed annotated tag as a hard prerequisite** (no unsigned
fallback — M2), an **independent clean rebuild** of the exact tagged source
whose artifact hashes are **compared with the published assets**, published
`SHA256SUMS`, and verification of the sums **and the tag signature** from a
clean machine — results recorded against the exact tag on #73. Checksums
alone are explicitly **not** characterized as an integrity signature.

### SW-09 — action pinning and merge controls (#7)

**Spec.** Every external `uses:` in `.github/workflows/*.yml` is pinned to a
full 40-hex commit SHA with the version kept as a trailing comment
(`uses: actions/checkout@<40-hex> # v7.1.0`). Local `uses: ./…` references
are allowed (they cannot be SHA-pinned) under an explicit rule in the lint.
New `scripts/check-action-pins.sh` parses each `uses:` reference and
validates the ref **after the final `@`**: exactly `[0-9a-f]{40}` for
external actions/reusable workflows; version tags, branches, short hashes and
unpinned refs fail. (The round-1 rule `@v?[0-9]` is withdrawn — it falsely
rejected valid SHAs starting with a digit.) Lint fixtures: a valid SHA
beginning with a digit and one beginning with a letter **pass**; `@v4`,
`@main`, a short hash and an unpinned external ref **fail**; `./…` passes.
Wired as a CI step and runnable locally.

The platform-side required checks stay deferred to the 1.0 production
declaration (ADR-0011, Reading A); PR-D converts that into the formal dated
risk acceptance GO condition 4 requires. **Dates (round-1 amendment):** the
acceptance is dated the day the maintainer confirms it (recorded at PR-D
merge, not earlier than 2026-11-18); the review date must postdate the
acceptance date — frozen as `2027-06-01` or the 1.0 release decision,
whichever comes first. Exact text:

> **Risk acceptance (dated at merge; review 2027-06-01).** Server-side
> branch protection and required status checks are not enforced on `main`.
> Accepted by @jtanori for the v0.2.x line; the branch-protection payload
> (`scripts/branch-protection.json`) will be applied before the first
> production (1.0) release per ADR-0011. Review date: 2027-06-01 or the 1.0
> release decision, whichever comes first. Compensating controls: local
> pre-push hook, `main-guard` CI tripwire, SHA-pinned actions, required
> review on all PRs by policy.

(Maintainer ask M1 confirms or amends before merge; a check that the review
date postdates the acceptance date is part of the PR-D checklist.)

### SW-11 — docs and contract drift (#110), the remaining bullets

- `--ci` **stays** (removing it breaks scripts silently) with clap help
  `Accepted for compatibility; the CLI is always non-interactive (currently
  no effect)` and the same sentence in `README.md`, `cli-reference.md` and
  `ci-cd.md`.
- `SECURITY.md`: "two informational advisories (RUSTSEC-2021-0137,
  RUSTSEC-2024-0449)".
- **Advisory tracking (round-1 amendment):** the exception registry's
  `tracking` field must reference a **remediation issue/PR for the
  `serde_yaml` replacement** — the advisory URL is withdrawn as a fallback
  (it documents the warning; it does not track removal work). PR-D's author
  supplies the `gh issue create` command (issue creation is a maintainer-
  machine action) and the registry records the issue URL; if removal work is
  not yet approved, the field stays **absent** and the registry says
  `removal work not yet scheduled` explicitly.
- `README.md:47`: replace "A `Cargo.lock` is not checked in yet" with
  "A `Cargo.lock` is committed; releases build `--locked`."
- `frd.md` FR-SEC-1 and `why-schema-is-safe.md`: `default:`/`example:` are
  masked for `sensitive: true` like any value (true after SW-02) and must
  hold placeholders, never real secrets.

**Tests.** `check_github_actions_format_emits_annotations` (PR-A);
`action_pin_lint_passes_on_this_repository` (runs the script);
`push_help_lists_allow_undeclared` (PR-B); doc edits are reviewed by read.

## 7. Release sequence (updates `plans/release-73.md` §3)

PR #101 stays open; after PR-A…PR-D merge, push one disclosed update:
`RELEASE_NOTES.md` gains a "Security hardening (2026-11 audit)" section
(SW-01/02 disclosure fix as the top item), the verification section folds in
the audit-gate result, and the matrices reflect SW-11's docs. Then merge #101
and run `plans/release-73.md` §3 with these additions:

1. `bash scripts/check-action-pins.sh` green before the release commit.
2. Replay the fuzz corpus (`fuzz.yml` blocking replay) at the RC (gate 17).
3. Re-run `scripts/live-push.sh` and `scripts/vercel-live-5a-5d.sh` at the RC
   (gate 18) — 5a–5d must read `5a–5d all green`.
4. Release commit + **signed annotated tag** (`git tag -s v0.2.0`; `git tag
   -v` verified) — **hard prerequisite** (M2). If no signing key is
   available the release is **postponed** (NO-GO stands) unless audit GO
   condition 2 is explicitly re-reviewed and amended before release.
5. `gh release create v0.2.0 --notes-file RELEASE_NOTES.md` — the release
   workflow attaches the platform matrix and `SHA256SUMS` (gate 14/19).
6. **Independent clean rebuild:** rebuild the exact tagged source in a clean,
   independent environment; compare the artifact hashes with the published
   assets; verify `SHA256SUMS` and the tag signature from a clean machine;
   record all results **against the exact tag** on #73 (gate 14).
7. Fresh-clone smoke against `examples/` (procedure step 6).

## 8. Maintainer asks (one list, nothing else will be asked)

- **M1.** Confirm or amend the dated risk-acceptance text (§6). The review
  date (2027-06-01) postdates any acceptance date from here on.
- **M2.** Tag signing is a **hard prerequisite** (round-1 amendment): a GPG
  or SSH signing key must be set up for `git tag -s v0.2.0`. There is no
  unsigned-v0.2.0 fallback; without a key the release is postponed unless
  audit GO condition 2 is explicitly re-reviewed and amended first.
- **M3.** Merge order sign-off: PR-A first (blocker), then B/C/D in any
  order, then the #101 refresh, then §7.
- **M4.** Rotate the `VERCEL_TOKEN` that lived in the auditor's untracked
  `.env` (audit §2.5).
- **M5.** If the sandbox cannot run `cargo dist init`, run it once locally
  and commit the generated workflow (one command); PR-D verifies it against
  the 0.22.0 template.
- **M6.** Run the `gh issue create` command PR-D supplies for the
  `serde_yaml`/RUSTSEC-2024-0449 remediation tracking issue (SW-11).

## 9. Evidence each PR body will carry

- The named-test list with red-on-unfixed proof (command + failing output at
  the pre-fix commit) and the green re-run.
- `cargo test --locked` / `clippy -D warnings` / `fmt --check` results.
- The issue AC checklist ticked against §3–§6 of this plan.
- For PR-D: `cargo dist plan` output, the pin-lint fixture results, and the
  risk-acceptance date check.
- For the release: the §7 evidence recorded against the exact tag.

No fix PR re-opens a design question decided here; deviations are labeled
"deviation from plans/audit-fixes-2026-11.md §X" in the PR body with the
reason. Revision 2 closes all nine review-round-1 findings: unsigned-fallback
removal + rebuild/hash gate (1), symlinked-parent policy (2), stdin-only
shell contract + real argv probe (3), hostile-key tests + full sink coverage
(4), no remote free text in errors (5), future review date (6), corrected
pin lint (7), real tracking issue (8), `--allow-undeclared` documentation (9).
