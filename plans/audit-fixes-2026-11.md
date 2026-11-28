# Audit fix plan — 2026-11 security audit (SW-01 … SW-11)

- **Status:** planned; **revision 7** — round-6 review amendments applied
  (1 P1 tag-bypass + 1 P2 named test/config + the date-ownership detail).
  Revision 6 applied the round-5 corrections, revision 5 the round-4
  corrections, revision 4 the five round-3 corrections,
  revision 3 the seven round-2 corrections, revision 2 the nine round-1
  amendments (comment 6989604867 /
  `reviews/pr-112-plan-review-round1.md`; review files are absent from the
  workspace, so each amendment is implemented from the verdict's concrete
  "Correction" spec).
- **Clock note (round-4/5 metadata question — recorded, not adjudicated):**
  two observations, both preserved. (a) The agent build environment's
  `date -u` read **2026-11-18 20:31 UTC** when revisions 4–5 were written;
  the audit report's own header also carries 2026-11-18. (b) The active
  review declares today as **2026-11-16**, and comment 6956353706 is a
  PR #99 review recording November 16 — it does not establish `date -u` as
  the controlling clock. This note describes both observations without
  claiming the discrepancy is settled; no commit history is rewritten. The
  release changelog date (GO-2) will be set from the **maintainer's clock**
  at the release cut (M7), which resolves the question at the only point
  where it is load-bearing.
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
  it does not preempt it.
- The stray `.env` with a live-looking `VERCEL_TOKEN` in the auditor's working
  tree (§2.5) is **closed (maintainer, 2026-11-18): the token was never
  exposed** — the audit's rotation action is conditional on the file having
  left the machine, which it did not. No rotation required; ask M4 is
  retracted.

## 1. Release-gate mapping

| Gate item (audit §8) | Closed by |
|---|---|
| 9 SW-01 + regression tests | PR-A |
| 10 SW-02 + regression tests | PR-A |
| 11 SW-03 and SW-05 fixed or accepted | PR-A (SW-03), PR-B (SW-05) |
| 12 SW-04 and SW-06 fixed or disclosed | PR-B |
| 13 Version 0.2.0 + dated changelog | PR #101 (version) + release commit (cut) |
| 14 Signed tag, artifacts, checksums | PR-D (workflow) + §7: signed annotated tag (hard prerequisite, M2), **signed** `SHA256SUMS` manifest (detached signature, same identity), independent clean rebuild with artifact-by-artifact hash comparison against the published assets, clean-machine verification of sums + signature + tag — checksums alone are not an integrity signature |
| 15 Required status checks enforced | maintainer (SW-09 dated acceptance in PR-D closes the "or") |
| 16 Actions pinned to SHAs + lint | PR-D |
| 17 Fuzzing evidence for the RC | §7 step (fuzz corpus replay) |
| 18 Live provider conformance for the RC | §7 steps — **each is a paused step requiring explicit user approval before any live write** |
| 19 Platform matrix build | PR-D release workflow (`cargo dist plan` + tag dry run) |

## 2. Batch strategy — four PRs, eleven findings

| PR | Scope | Issues | Why together |
|---|---|---|---|
| **PR-A** `fix(output): values never reach output` | SW-01, SW-02, SW-03 + `check --format github-actions` (SW-11 part) | #102, #103, #104, (part of #110) | One code area: `ValidationIssue` display + `format_issue` + `list` + all output sinks. |
| **PR-B** `fix(providers): boundary validation and safe writes` | SW-04, SW-05 (+ undeclared-key refusal), SW-06 | #105, #106, #107 | Provider-boundary hardening; three independent commits. |
| **PR-C** `fix(providers): error text and env_file fidelity` | SW-07, SW-10 | #108, #109 | env_file rewrite semantics + error policy. |
| **PR-D** `chore(security): supply chain, release workflow, docs` | SW-08 (workflow + live-script run-safety), SW-09, SW-11 (docs part) | #73, #7, #110 | Config/docs/supply-chain plus release-gate tooling; no runtime crate code. |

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

All three output formats flow through `format_issue` — human, JSON
`issues[].detail` and `github-actions` are fixed by this one change.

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
showing `({default})` (non-sensitive values are displayed by design).

**Spec.** In `cmd_list`, the `effective_default` branch: `def.sensitive &&
!show_values` → `****`; otherwise `({default})`. Docs (PR-D): `default:` is
masked like a value for `sensitive: true`; `default:`/`example:` are
placeholders, never real secrets. Rejecting format-failing defaults is a
non-goal.

**Tests (red-first).**
- `list_masks_a_sensitive_default_without_show_values`
- `list_shows_a_sensitive_default_with_show_values`
- `list_still_shows_a_nonsensitive_default`

### SW-03 — unescaped output reaches workflow commands and the terminal (#104)

**Decision (frozen, revised by round-2 amendment):** the GitHub emitter's
encoding is layered, and sanitization happens **before** encoding (an
`escape_workflow_command` that only encodes `%`/CR/LF leaves ESC and other
controls untouched):

- `sanitize_display(s) -> String` — every C0 control (U+0000–U+001F, incl.
  ESC), DEL and C1 (U+0080–U+009F) replaced by `?`. Runs first, on every
  user-controlled string.
- `escape_workflow_command(s) -> String` — **message** encoding, `%` first:
  `%` → `%25`, `\r` → `%0D`, `\n` → `%0A`.
- `escape_workflow_property(s) -> String` — **annotation-property** encoding
  (title), `%` first: `%` → `%25`, `\r` → `%0D`, `\n` → `%0A`, `:` → `%3A`,
  `,` → `%2C`. (Property values are parsed on `:` and `,`; without these a
  hostile key can forge or split properties.)

**Spec — one safe-display boundary.** Applied at **every** sink that renders
user-controlled strings: `cmd_validate` human arm and issue text, `cmd_list`
name and value columns, `cmd_push` per-key result lines, `info`/`diff` name
columns, `check` diagnostics, the top-level error handler, and the
`github-actions` emitter — where the pipeline for a title is
`escape_workflow_property(sanitize_display(s))` and for a message
`escape_workflow_command(sanitize_display(s))`. The line shape
`::{level} title=SecretWeaver::{name}: {detail}` is unchanged (tests pin it).
JSON is machine output (serde escapes controls); values there are redacted
by SW-01/02.

**Tests (red-first).** Integration cases use **hostile keys** (values are
redacted post-SW-01; a value-based test would be vacuous). Round-2 cases
cover ESC, comma, colon, percent, CR and LF — asserting no control bytes and
no forged annotation or property.
- `escape_workflow_command_encodes_percent_cr_lf` (unit)
- `escape_workflow_property_encodes_colon_and_comma` (unit)
- `sanitize_display_strips_c0_c1_and_esc` (unit)
- `gha_annotation_from_a_hostile_key_is_exactly_one_line` (key with embedded
  `\n::warning::FORGED`; exactly one annotation, no forged `::`)
- `gha_annotation_properties_survive_a_hostile_key` (key with ESC, `:`, `,`,
  `%`, CR, LF: one line, no control bytes, title parses as one property)
- `human_output_contains_no_escape_bytes_for_a_hostile_key`
- `push_sanitizes_a_control_character_key_in_output`
- `top_level_error_display_sanitizes_hostile_text`

### `check --format github-actions` (SW-11 bullet, implemented here)

**Decision (frozen):** implement, reusing the emitter: check errors emit
`::error title=SecretWeaver::check: {sanitized detail}`, warnings
`::warning…`; exit-code semantics unchanged.

**Tests.** `check_github_actions_format_emits_annotations`.

## 4. PR-B — provider boundaries (SW-04, SW-05, SW-06)

### SW-04 — `shell` provider argv exposure (#105)

**Decision (frozen):** inline `{{value}}` substitution is **removed**. No
expansion of the secret into the command string can keep it out of a forked
external command's argv. The release-fix path is a stdin-based consumer
contract:

- `src/providers/shell.rs` `render_inner`: `{{value}}` in any template is a
  **configuration error**, verbatim:
  `{{value}} is no longer substituted inline: the secret is delivered on standard input — read it in the command (for example with cat, or a program that accepts stdin); see the shell provider reference`
- **Stdin lifecycle (round-2 amendment):** `exec` writes the raw value bytes
  to the child's stdin and then **closes stdin** so the consumer sees EOF;
  stdout and stderr are drained **concurrently** while the child runs (no
  pipe-buffer deadlock under the 30 s timeout); on timeout the process group
  is killed as today and the pipes dropped. `{{key}}` interpolation is
  unchanged; `pull_command`/`list_command`/`exists_command` unchanged.
- Guarantee, stated exactly this way in the docs: **the secret is never
  placed in any process's argv or environment by SecretWeaver.** A user
  template that explicitly reads stdin and passes it onward as an argument
  (`"$(cat)"`) re-exposes it in that command's argv — the user's deliberate
  choice, disclosed in the provider reference with the argv warning.

**Tests (red-first).**
- `template_with_inline_value_is_a_configuration_error` (negative case)
- `probe_executable_sees_no_sentinel_in_argv_or_environ` (round-2 amendment:
  the push_command runs a **small external probe executable** — a ~20-line C
  program compiled by the test with `cc` (the repo's build already requires a
  C toolchain), `#[cfg(unix)]`, skipped when `cc` is absent — whose `main`
  records its **own argv** (from `argc`/`argv`) and **its own environment**
  (`environ`) to files and reads stdin to EOF into a third file. Assert the
  sentinel is in neither argv nor env and the stdin file holds the exact
  value bytes. A `ps -p $$`-style shell probe is explicitly not used: it can
  inspect the template shell instead of the consumer process.)
- `value_survives_the_stdin_transport_byte_for_byte` (spaces, quotes, and a
  trailing newline — EOF arrives from the closed pipe)
- the existing injection test (`marker not created`) **stays green unchanged**.

### SW-05 — `github_actions` runtime key names (#106)

**Decision (frozen):** `validate_secret_name`
(`src/providers/github_actions.rs:639-666`) becomes a request-boundary guard:
every `set`, `get`, `delete` and `exists` validates the key and
percent-encodes the path segment before building any URL, erroring before any
HTTP request. Frozen error (`ProviderError::Validation`):

`secret key '{key}' is not a valid GitHub Actions secret name: {reason}`

(rendered through `sanitize_display`). The second half — **undeclared
keys** — is the agreed refuse-by-default, its own commit: `cmd_push` (all
providers) refuses source keys absent from the schema unless
`--allow-undeclared`. Frozen error:

`secret(s) not declared in the schema: {keys}; declare them in secretweaver.yaml or pass --allow-undeclared`

**Docs.** Clap help for the new flag, verbatim: `--allow-undeclared` →
`Push source keys that are not declared in the schema (default: refused)`.
`cli-reference.md` + `providers.md` document that undeclared source keys are
refused by default **across providers**, that the flag deliberately opts out
of schema enforcement, and the compatibility note: sources carrying extra
keys now fail until the keys are declared or the flag is used.

**Tests (red-first).**
- `gha_rejects_path_traversal_key_before_any_request`
- `gha_rejects_query_and_fragment_keys_before_any_request`
- `gha_rejects_percent_encoded_and_space_and_github_prefix_and_empty_names`
  (mock server with a catch-all that fails the test if hit)
- `gha_valid_names_still_round_trip` (existing tests stay green)
- `push_refuses_undeclared_source_keys_by_default`
- `push_allow_undeclared_opts_in`
- `push_help_lists_allow_undeclared`

### SW-06 — `env_file` write safety (#107)

**Decision (frozen, revised by round-2 amendment):** the no-follow policy is
a **directory-fd walk from a trusted root** — not a check-then-write
component walk. A check walk detects symlinks only when it happens to look;
`O_NOFOLLOW` on one open protects only that open's final component. The
spec:

1. **Fd walk (`open_dir_chain(path) -> (parent_fd, leaf_name)`, Unix, via
   `libc` as a unix-only dependency):** iterate `std::path::Component`s.
   Absolute paths start from a fd on `/`; relative paths from a fd on `.`
   (pinning the cwd). `CurDir` is skipped; each `Normal(name)` opens
   **relative to the preceding fd** with `openat(fd, name,
   O_RDONLY|O_DIRECTORY|O_NOFOLLOW)` — an ancestor that is a symlink fails
   here, and a component swapped after its open cannot redirect later steps
   (the fd pins the directory); `ParentDir` opens `".."` via `openat`
   (kernel-resolved, never symlink-following). The final `Normal` component
   is the leaf name — a path ending in `RootDir`/`ParentDir`/`.` is refused
   (`refusing to write {path}: no file name`).
2. **Leaf operations relative to the verified parent fd:** `fstatat` leaf
   with `AT_SYMLINK_NOFOLLOW` (a symlink leaf is refused, as below); temp
   `.{filename}.swtmp-{pid}-{random}` created with `openat(O_CREAT|O_EXCL|
   O_NOFOLLOW|O_WRONLY, 0600)`; write + `fsync`; restore the replaced
   target's permission bits; `renameat` within the pinned directory (rename
   replaces a swapped-in symlink rather than following it); `fsync` the
   parent fd. **The successful `renameat` is the commit point (round-3
   amendment):** any failure *before* it removes the temp and leaves the
   target untouched; a failure *after* it — the parent-directory `fsync` —
   is reported as a durability error, verbatim
   `write of {path} committed but durability is unconfirmed (fsync failed: {os_error})`,
   and never claims the target was unchanged.
3. **Symlink leaf refusal (all platforms):**
   `refusing to write {path}: path component {component} is a symbolic link -> {target}; pass the real path`
4. **Guarantee, stated exactly:** on Unix, writes are **component-swap
   resistant**: a symlink planted anywhere in the path, before or during the
   write, cannot redirect the write outside the directories pinned by the fd
   walk. On non-Unix the walk degrades to check-then-write with a documented
   TOCTOU residual (local same-user attacker out of scope beyond these
   controls) — the guarantee is narrowed there and documented in the
   provider reference.

**Tests (red-first, `#[cfg(unix)]` where noted).**
- `new_env_files_are_0600` (unix)
- `overwrite_preserves_the_existing_mode` (unix, 0640 pinned)
- `pull_refuses_a_symlink_output_and_the_target_is_unchanged` (unix, leaf)
- `pull_refuses_a_symlinked_parent_directory` (unix; parent dir -> victim
  dir; victim unchanged **and no temp file created inside it**)
- `write_atomic_is_component_swap_resistant` (unix, round-2 amendment —
  race-oriented: a background thread swaps a mid-path directory with a
  symlink to a victim dir and back while the foreground writes repeatedly;
  the victim never receives content and no write lands outside the pinned
  tree)
- `failure_before_rename_leaves_the_previous_file_intact` (read-only
  directory; round-3 rename — the guarantee is scoped to pre-commit
  failures)
- `post_rename_fsync_failure_reports_durability_uncertain` (unit, via a
  test-only fsync fault hook: the error is the frozen durability message,
  and no "unchanged" claim is made)
- `no_temp_files_are_left_behind`

## 5. PR-C — fidelity and error text (SW-07, SW-10)

### SW-07 — comments, order, duplicates (#108)

**Decision (frozen):**
- **Duplicates rejected at parse time.** `parse_entries` errors, verbatim:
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

**Decision (frozen, revised by round-2 amendment):** default errors display
**no remote free text** — not the raw body, not the structured `message`
field. What remains remote-derived is the request id, and it is **bounded and
filtered** (a request id is response-controlled data like any other):

**Frozen shape** (with the existing local 401/403/404 guidance as the hint):

`{provider} {op} failed: HTTP {status} (request id {id}){hint_suffix}`

- `{id}` rule — **order matters (round-3 amendment): redact first, then
  filter, then truncate.** On the original response bytes: (1) replace any
  occurrence of the configured token or the just-submitted value with
  `REDACTED`; (2) keep only `[A-Za-z0-9:_-]` (anything else → `?`);
  (3) cap at 64 chars. Filtering or truncating first could mangle a
  reflected credential so the full secret no longer matches (e.g. one
  crossing the 64-char boundary). If nothing valid remains, the
  ` (request id …)` clause is omitted entirely.
- `{hint_suffix}` is one of the existing local hints (e.g. `: check the
  token's scopes (401/403)`) or empty. No `--verbose` flag (the request id
  is the support handle).

**Tests (red-first).**
- `provider_error_never_displays_remote_message_text` (mock 4xx whose
  `message` field contains a sentinel; sentinel absent from stdout **and**
  stderr; status, request id and hint remain)
- `provider_error_sanitizes_and_bounds_the_request_id` (round-2 amendment:
  mock whose request-id header contains a secret sentinel, control bytes and
  300 garbage chars; output shows at most 64 `[A-Za-z0-9:_-]` chars, no
  sentinel, no control bytes; a fully-invalid id omits the clause)
- `request_id_secret_across_the_truncation_boundary_is_redacted` (round-3:
  the sentinel straddles the 64-char cap; redaction-first still removes it)
- `request_id_redaction_precedes_filtering` (round-3: sentinel carrying
  base64 `+/=` characters the charset filter would otherwise alter)
- `provider_error_reports_status_request_id_and_hint`

## 6. PR-D — supply chain and docs (SW-08, SW-09, SW-11)

### SW-08 — release workflow (the part not covered by PR #101)

**Spec.** `dist-workspace.toml` (cargo-dist 0.22.0, `ci = "github"`, five
targets) has **no generated workflow**. PR-D adds the cargo-dist-generated
`.github/workflows/release.yml` (tag-triggered matrix build, checksums,
upload to the GitHub Release) and the `dist plan` PR check. Generation:
`cargo dist init` (maintainer machine if the sandbox lacks cargo-dist —
M5); the PR body pastes the `cargo dist plan` output.

**Build-and-upload-only publish flow (round-5 amendment).** The v0.22.0
templates make config alone insufficient: `create-release = true` creates
*and publishes* the release; `create-release = false` uploads to the
existing draft and **undrafts it when all artifacts are uploaded** (config
reference `create-release`; template comment: the draft "will be undrafted
for you"). PR-D therefore ships **both** the generated `release.yml` and a
recorded patch:
- `dist-workspace.toml`: **PR-D adds `create-release = false` to `[dist]`**
  (round-6: the current file has `cargo-dist-version`/`ci`/`targets` but
  **no `create-release` key** — the default `true` would have the workflow
  create the release; this is a config change to make, not an existing
  setting) — the workflow never creates the release.
- **`release-workflow-gate.patch`** (new PR-D deliverable), applied on top
  of a fresh `cargo dist generate-ci` output and committed with it.
  Regeneration = `cargo dist generate-ci && git apply
  release-workflow-gate.patch`. The patch removes the generated
  release/undraft command from the publish step so the step performs
  `gh release upload` **only**, and adds a fail-closed guard: assert
  `gh release view {tag} --json isDraft` is `true` before and after the
  upload; if the draft is absent or becomes published, the job fails and
  the assets remain downloadable from the workflow run for a manual
  `gh release upload`. The workflow creates, publishes or undrafts
  **nothing under any path**.
- The exact generated line the patch strikes is fixed at PR-D time from
  the real `generate-ci` output (the template renders it from
  `release_command`); the patch file is the reviewable artifact, and
  `cargo dist plan` stays green (it validates config/plan, not workflow
  text). PR-D's diff must show release.yml = generate-ci output + this
  patch exactly (regenerated and re-applied in the PR as evidence).
- **Named automated acceptance test (round-6):**
  `scripts/tests/release-workflow-gate-test.sh`, run as a PR-D CI step
  (with `cargo dist plan`) and named in the §9 checklist. It (1) runs
  `cargo dist generate-ci` into a scratch directory, (2) applies
  `release-workflow-gate.patch` (failure to apply = test failure), (3)
  asserts the result is **upload-only**: no `gh release create`, no
  `gh release edit`, no `--draft=false`, no undraft command; `gh release
  upload` present; **both** `isDraft` guards present (before and after
  upload); and (4) asserts the committed `.github/workflows/release.yml`
  is byte-identical to the patched scratch output. Red-first proof: on
  the pre-patch tree the test fails (patch absent / guards missing /
  undraft command present).
- **Draft timing:** the maintainer pushes the signed annotated tag
  (§7 step 4) and **immediately** creates the draft:
  `gh release create v0.2.0 --draft --verify-tag --notes-file …` (round-6
  correction: **`--verify-tag`, no `--target`** — `--target` is a
  branch/commit selector, not an existence check, and `gh release create`
  will silently create a replacement tag from the default branch when the
  named tag is missing; `--verify-tag` makes the command fail instead, so
  no unsigned tag can ever substitute for the signed one). The tag run
  needs minutes to reach the upload step and the fail-closed guard covers
  the residual race. `gh release edit v0.2.0 --draft=false` after
  verification remains the **sole** publication act.

**Artifact integrity (round-2 amendment).**
- **Signed manifest — signed before publication (round-3 amendment):** the
  release is created as a **draft**; `SHA256SUMS` plus a detached signature
  `SHA256SUMS.sig`, made with the **same signing identity as the annotated
  tag** (M2: GPG → `gpg --detach-sign --armor`; SSH → `ssh-keygen -Y sign`),
  are attached before the release becomes public. Signing inside the
  workflow is rejected deliberately: it would place the release signing key
  in CI secrets — a new attack surface — and the identity is the
  maintainer's. The exact clean-machine verification command
  (`gpg --verify …` or `ssh-keygen -Y verify -f allowed_signers …`) is
  recorded verbatim in `RELEASE_NOTES.md` and on #73 and **executed** there.
  **Verification of the complete asset set** — every asset hashed against
  `SHA256SUMS`, the manifest signature, and the tag signature —
  **precedes publication** (`gh release edit v0.2.0 --draft=false`). A
  signed source tag alone
  does not authenticate the manifest; checksums alone are explicitly not an
  integrity signature.
- **Live-script run-safety (round-3 amendment; GitHub side hardened by
  round-4):** `vercel-live-5a-5d.sh` gains a unique per-run key prefix and
  deletes **only the record ids it created in that run** (pre-existing
  `SWLIVE_` records are reported and preserved). `live-push.sh` uses
  **unique per-run secret names** (`GHA_LIVE_{RUNID}_REPO` /
  `GHA_LIVE_{RUNID}_ENV`) — GitHub never returns a stored secret, so
  updating a pre-existing name would destroy its value irrecoverably;
  per-run names make that impossible. Cleanup deletes only the names the
  run created; pre-existing `GHA_LIVE_*` leftovers are reported and
  preserved, never written or deleted. A shim-based regression test
  (`scripts/tests/live-script-safety-test.sh` — PATH-prefixed `gh`/`curl`
  fakes seeded with one pre-existing matching record) proves the scripts
  never write or delete a record they did not create and delete exactly
  their own. These are release-gate tooling and land in PR-D.
- **Reproducible rebuild — every pin-able input pinned (round-3 amendment;
  wording reconciled by round-5):** source, toolchain and flags are strictly
  pinned; the hosted build image is **identified, not pin-able** (see the
  image bullet). "All inputs pinned" below and in §7 means all pin-able
  inputs; it never includes the mutable hosted image.
  - **Rust toolchain:** pinned **exactly** in `rust-toolchain.toml`
    (`channel = "x.y.z"` — the current stable at PR-D time; PR-D records
    the chosen version). The release workflow and any rebuild read that
    file; no `@stable` or mutable toolchain selection anywhere in the
    release path.
  - **Build image/OS (round-4 amendment):** dated runner labels per target
    (`ubuntu-24.04`, `macos-15`, `windows-2022` — never `-latest`) select
    the OS version, but the hosted images behind those labels are mutable
    and expose no immutable identifier. The reproducibility claim is
    therefore **narrowed explicitly**: source, toolchain and flags are
    strictly pinned; the hosted image is **identified, not pinned**. Each
    release job records the runner's `ImageOS`/`ImageVersion` and runner
    version into a **per-target** file `BUILD-INPUTS-{target}.txt` (unique
    names per matrix job — round-5: a shared filename would collide across
    the matrix) attached to the release; the same values go into the
    comparison-table header. Every `BUILD-INPUTS-*.txt` file is listed in
    `SHA256SUMS` **before** that manifest is signed and covered by the
    pre-publication verification (round-5). A successful **same-`ImageVersion`
    hash comparison is an unconditional publication prerequisite**: if the
    independent rebuild cannot run on the same `ImageVersion`, the release
    remains NO-GO until GO condition 2 is explicitly re-reviewed and
    amended — a newer-image rebuild is **advisory only** (investigate and
    document) and **must never substitute** for the required evidence
    (round-5). Controlled immutable
    images (self-hosted) are the future hardening path; until then the
    release notes state this narrowed claim exactly.
  - **Flags/environment (maintainer clarification):** `cargo dist` 0.22.0
    (pinned in `dist-workspace.toml`), `--locked`, release-derived dist
    profile, incoming `RUSTFLAGS` unset, and `SOURCE_DATE_EPOCH` set to the
    tag commit time. Cargo-dist 0.22.0 itself sets per-target `RUSTFLAGS`;
    those pinned target-specific values are permitted and the effective
    value passed to Cargo is recorded per target. Unexpected environment
    flag overrides are rejected; Brewfile-derived flags are disabled. This
    clarifies the earlier unset-flags wording, not the same-image rebuild
    or other release prerequisites.
  All four input classes (tag SHA · toolchain · image per target ·
  flags/env) are recorded in the comparison-table header on #73.
  **Every artifact listed in `SHA256SUMS`** — all five target archives and
  any installer files listed — is rebuilt and compared hash-by-hash
  (artifact · published hash · rebuilt hash · match). Any mismatch is a
  release incident.

### SW-09 — action pinning and merge controls (#7)

**Spec.** Every external `uses:` in `.github/workflows/*.yml` is pinned to a
full 40-hex commit SHA with the version kept as a trailing comment. Local
`uses: ./…` references are allowed (cannot be SHA-pinned) under an explicit
rule in the lint. `scripts/check-action-pins.sh` parses each `uses:` and
validates the ref **after the final `@`**: exactly `[0-9a-f]{40}` for
external actions/reusable workflows; tags, branches, short hashes and
unpinned refs fail. Fixtures: a valid SHA beginning with a digit and one
beginning with a letter **pass**; `@v4`, `@main`, a short hash and an
unpinned external ref **fail**; `./…` passes. Wired as a CI step and
runnable locally.

The platform-side required checks stay deferred to the 1.0 production
declaration (ADR-0011, Reading A); PR-D converts that into the formal dated
risk acceptance GO condition 4 requires. **Dates (round-2 amendment):** the
acceptance is dated the day the maintainer confirms it (recorded at PR-D
merge). The **review date is selected at merge** to a date at least three
months in the future and must postdate the acceptance date — the PR-D
checklist states both rules; if the template's example date has passed at
merge time, the merge is a **no-go** until a future date is chosen and the
postdate check re-run. Text template (placeholders filled and checked at
merge):

> **Risk acceptance (accepted {{ACCEPTANCE_DATE}}; review {{REVIEW_DATE}}).**
> Server-side branch protection and required status checks are not enforced
> on `main`. Accepted by @jtanori for the v0.2.x line; the branch-protection
> payload (`scripts/branch-protection.json`) will be applied before the first
> production (1.0) release per ADR-0011. Review date: {{REVIEW_DATE}} — at
> least three months after acceptance, or the 1.0 release decision, whichever
> comes first. Compensating controls: local pre-push hook, `main-guard` CI
> tripwire, SHA-pinned actions, required review on all PRs by policy.

(Maintainer ask M1 confirms or amends before merge.)

### SW-11 — docs and contract drift (#110), the remaining bullets

- `--ci` **stays** (removing it breaks scripts silently) with clap help
  `Accepted for compatibility; the CLI is always non-interactive (currently
  no effect)` and the same sentence in `README.md`, `cli-reference.md` and
  `ci-cd.md`.
- `SECURITY.md`: "two informational advisories (RUSTSEC-2021-0137,
  RUSTSEC-2024-0449)".
- **Advisory tracking:** the exception registry's `tracking` field must
  reference a **remediation issue/PR for the `serde_yaml` replacement** —
  the advisory URL is not acceptable. PR-D supplies the `gh issue create`
  command (maintainer-machine action) and the registry records the issue
  URL; if removal work is not yet approved, the field stays **absent** and
  the registry says `removal work not yet scheduled` explicitly.
- `README.md:47`: replace "A `Cargo.lock` is not checked in yet" with
  "A `Cargo.lock` is committed; releases build `--locked`."
- `frd.md` FR-SEC-1 and `why-schema-is-safe.md`: `default:`/`example:` are
  masked for `sensitive: true` like any value (true after SW-02) and must
  hold placeholders, never real secrets.

**Tests.** `check_github_actions_format_emits_annotations` (PR-A);
`action_pin_lint_passes_on_this_repository`; `push_help_lists_allow_undeclared`
(PR-B); doc edits are reviewed by read.

## 7. Release sequence (updates `plans/release-73.md` §3)

PR #101 stays open; after PR-A…PR-D merge, push one disclosed update:
`RELEASE_NOTES.md` gains a "Security hardening (2026-11 audit)" section
(SW-01/02 disclosure fix as the top item), the verification section folds in
the audit-gate result, and the matrices reflect SW-11's docs. Then merge #101
and run `plans/release-73.md` §3 with these additions:

1. `bash scripts/check-action-pins.sh` green before the release commit.
2. Replay the fuzz corpus (`fuzz.yml` blocking replay) at the RC (gate 17).
3. **Live provider re-runs (gate 18) — PAUSED STEPS (round-2 amendment).**
   Each requires the maintainer's **explicit go-ahead before any live
   write**; nothing is created or deleted before approval:
   - `scripts/live-push.sh` (GitHub): paused; runs only on explicit approval,
     against the throwaway repo. Per-run secret names; cleanup deletes only
     what the run created (§6).
   - `scripts/vercel-live-5a-5d.sh` (Vercel): paused; the scratch project
     and targets are identified and confirmed **first** (default: `ssv-live`
     with production/preview/development); no Vercel record is created,
     updated or deleted before the maintainer's explicit approval, including
     the cleanup deletions. **Run-scoped cleanup (round-3 amendment):** the
     script uses a unique per-run key prefix and deletes **only the record
     ids it created in that run**; pre-existing `SWLIVE_` records are
     reported at start and preserved, never deleted. `scripts/live-push.sh`
     follows the §6 rule (round-5: stale "created-vs-updated" wording
     removed — that model could still overwrite a pre-existing secret):
     unique per-run secret names, **fail closed before any write** if a
     generated name already exists, delete only the names the run created,
     and report pre-existing `GHA_LIVE_*` leftovers untouched. Both script
     changes land in PR-D (§6).
4. Release commit + **signed annotated tag** (`git tag -s v0.2.0`; `git tag
   -v` verified) — **hard prerequisite** (M2). The dated changelog entry
   (GO-2) carries the date from the **maintainer's clock** at the cut
   (M7 owns this action). If no signing key is
   available the release is **postponed** (NO-GO stands) unless audit GO
   condition 2 is explicitly re-reviewed and amended before release.
   Push the tag (`git push origin v0.2.0`) — this triggers the tag
   workflow.
5. **Immediately** create the draft:
   `gh release create v0.2.0 --draft --verify-tag --notes-file
   RELEASE_NOTES.md` (round-6: `--verify-tag`, **no `--target`** — without
   it `gh` can create a replacement tag from the default branch, bypassing
   the signed-tag prerequisite; `--verify-tag` fails instead). The tag run
   (round-5: patched per §6
   `release-workflow-gate.patch`) **builds and uploads only** — matrix
   artifacts, `BUILD-INPUTS-{target}.txt` files and `SHA256SUMS` into the
   draft, failing closed if the draft is missing — and never publishes or
   undrafts. The maintainer then signs `SHA256SUMS` with the tag identity
   and attaches `SHA256SUMS.sig`. The release stays **unpublished** until
   step 6's verification of the complete asset set passes.
6. **Independent clean rebuild + pre-publication verification** (every
   pin-able input pinned per §6; the hosted image identified per §6):
   rebuild every artifact listed in `SHA256SUMS` from the tagged source in
   a clean, independent environment on the **same `ImageVersion`** — an
   unconditional publication prerequisite (round-5); if that rebuild
   cannot be obtained, the release remains NO-GO until GO condition 2 is
   explicitly re-reviewed and amended, and a newer-image advisory run is
   never a substitute. Compare hash-by-hash with the draft assets
   (mismatch on same-image = release incident); verify `SHA256SUMS`, its
   signature, the tag signature, and every `BUILD-INPUTS-*.txt` entry
   from a clean machine (exact commands recorded in `RELEASE_NOTES.md`);
   record the comparison table (header: tag SHA · toolchain · image per
   target · flags/env) and verification outputs
   **against the exact tag** on #73 (gate 14). Only then — round-4
   correction — **`gh release edit v0.2.0 --draft=false`** (`gh` has no
   `release publish` subcommand; `edit --draft=false` is the verified
   publication command).
7. Fresh-clone smoke against `examples/` (procedure step 6).

## 8. Maintainer asks (one list, nothing else will be asked)

- **M1.** Confirm or amend the risk-acceptance text (§6). The review date is
  chosen at PR-D merge (≥ 3 months out, postdating the acceptance date).
- **M2.** Tag signing is a **hard prerequisite**: a GPG or SSH signing key
  must be set up; the same identity signs `SHA256SUMS.sig`. There is no
  unsigned-v0.2.0 fallback; without a key the release is postponed unless
  audit GO condition 2 is explicitly re-reviewed and amended first.
- **M3.** Merge order sign-off: PR-A first (blocker), then B/C/D in any
  order, then the #101 refresh, then §7.
- **M4.** ~~Rotate the `VERCEL_TOKEN`~~ — **closed 2026-11-18 (maintainer):
  the token was never exposed**; the audit's rotation action is conditional
  ("if the file may have left the machine") and the condition did not occur.
- **M5.** If the sandbox cannot run `cargo dist init`, run it once locally
  and commit the generated workflow (one command); PR-D verifies it against
  the 0.22.0 template.
- **M6.** Run the `gh issue create` command PR-D supplies for the
  `serde_yaml`/RUSTSEC-2024-0449 remediation tracking issue (SW-11).
- **M7 (release day).** Explicit go-ahead for each paused live run (§7
  step 3), and the Vercel scratch project/target confirmation first.
  **Date selection (round-6):** the maintainer's clock supplies the date
  for the release commit's dated changelog entry (GO-2 evidence) — the
  owner of this action is M7; the entry is dated at the cut and recorded
  on #73.

## 9. Evidence each PR body will carry

- The named-test list with red-on-unfixed proof (command + failing output at
  the pre-fix commit) and the green re-run.
- `cargo test --locked` / `clippy -D warnings` / `fmt --check` results.
- The issue AC checklist ticked against §3–§6 of this plan.
- For PR-D: `cargo dist plan` output, the pin-lint fixture results, the
  risk-acceptance date check, the live-script safety regression
  (`scripts/tests/live-script-safety-test.sh` — round-4: the checklist names
  the script-cleanup tests explicitly, including the pre-existing-record
  preservation case), and the workflow-gate acceptance
  (`scripts/tests/release-workflow-gate-test.sh` — round-6: regenerates
  release.yml, applies `release-workflow-gate.patch`, asserts upload-only
  + both `isDraft` guards + no create/publish/undraft command + committed
  file byte-identical to patched output).
- For the release: the §7 evidence recorded against the exact tag.

No fix PR re-opens a design question decided here; deviations are labeled
"deviation from plans/audit-fixes-2026-11.md §X" in the PR body with the
reason. Revision 3 closed the seven round-2 findings (fd-walk no-follow with
the component-swap guarantee and race test; signed `SHA256SUMS`;
approval-gated live runs; sanitize-before-encode with property encoding;
external probe executable and stdin lifecycle; bounded request id;
merge-time review date). Revision 4 closed the five round-3 findings (all
rebuild inputs pinned and recorded; draft-until-signed-and-verified
publication — workflow signing rejected for putting the key in CI;
`renameat` commit point; redact-then-filter-then-truncate request ids;
run-scoped live-script cleanup). Revision 5 closes the three round-4
findings and the metadata question: the publication command is
`gh release edit v0.2.0 --draft=false` (no `release publish` exists) (1);
the hosted-image claim is narrowed and identified via `BUILD-INPUTS.txt`
with same-`ImageVersion` hard-match / newer-image advisory rules (2);
GitHub live tests use unique per-run secret names with a shim-based
regression test proving pre-existing records are never written or deleted,
named in the §9 checklist (3); and the clock note recorded both
observations (4). Revision 6 closes the four round-5 findings and settles
the clock note neutrally: the tag workflow is build-and-upload-only via
`create-release = false` + `release-workflow-gate.patch` (fail-closed,
never undrafts; draft created right after the tag push; sole publication
= `gh release edit --draft=false`) (1); the same-`ImageVersion` hash
comparison is an unconditional publication prerequisite — newer-image
advisory runs never substitute, and "all inputs pinned" is reconciled to
all pin-able inputs (2); `BUILD-INPUTS-{target}.txt` files are per-target,
listed in `SHA256SUMS` before signing (3); the stale §7 created-vs-updated
wording is replaced by the §6 per-run/fail-closed rule (4); and the clock
note now records both the sandbox and review dates without adjudicating
(5). Revision 7 closes the two round-6 items and the date-ownership
detail: the draft command is `gh release create v0.2.0 --draft
--verify-tag …` with no `--target`, so no unsigned replacement tag can
ever bypass the signed-tag prerequisite (1); the workflow patch has a
named automated acceptance (`scripts/tests/release-workflow-gate-test.sh`,
upload-only + both `isDraft` guards + byte-identity) and `create-release =
false` is an explicit PR-D config add, not an existing setting (2); and
M7 owns the maintainer-clock date selection for the GO-2 dated changelog
entry (3).
