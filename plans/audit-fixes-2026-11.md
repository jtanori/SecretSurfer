# Audit fix plan — 2026-11 security audit (SW-01 … SW-11)

- **Status:** planned (2026-11-18). Inputs: `docs/engineering/security-audit-2026-11-v0.2.0.md`
  (NO-GO, target `9f0edbe`), issues #102–#110, comments on #73 (SW-08) and #7 (SW-09).
- **Purpose:** decision-complete fix specifications. Every choice the audit left
  open is decided here, every new user-facing string is frozen verbatim, and
  every behavior gets a named test. Reviewers should be able to land each fix
  PR in **one round** by checking the code against this plan — wording and
  design debate happens here, not on the PRs.
- **How to review a fix PR against this plan:** (1) each commit names its
  SW-id and issue; (2) each named test exists, was red on the unfixed tree,
  and pins the frozen string; (3) the PR body carries the AC checklist ticked
  with evidence. Anything not matching this plan is a defect in the PR, not a
  new design question.

## 0. Where things stand

- Audit pinned `9f0edbe` (merge of PR #100). Since then only PR #111 (the
  audit document) landed. **PR #101 (release prep) is still open and was not
  merged** — `Cargo.toml` on `main` is still `0.1.0`, so SW-08 stands fully.
- The fixes are the gate: audit §1 lists the GO conditions 1–5; §8 maps them
  to gate items 9–19. This plan closes 9–16 in code; 17–19 are verification
  runs added to the release sequence (§7).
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
| 14 Signed tag, artifacts, checksums | PR-D (workflow) + §3 sequence |
| 15 Required status checks enforced | maintainer (SW-09 acceptance record in PR-D closes the "or") |
| 16 Actions pinned to SHAs + lint | PR-D |
| 17 Fuzzing evidence for the RC | §3 step (fuzz corpus replay) |
| 18 Live provider conformance for the RC | §3 step (`live-push.sh`, `vercel-live-5a-5d.sh`) |
| 19 Platform matrix build | PR-D release workflow (`cargo dist plan` + tag dry run) |

GO conditions 3–4 also accept dated maintainer acceptances for SW-03…SW-06
and SW-09; this plan **fixes** all of them instead, so no acceptance is
needed except the branch-protection one already recorded in ADR-0011 (made
formal and dated in PR-D).

## 2. Batch strategy — four PRs, eleven findings

| PR | Scope | Issues | Why together |
|---|---|---|---|
| **PR-A** `fix(output): values never reach output` | SW-01, SW-02, SW-03 + `check --format github-actions` (SW-11 part) | #102, #103, #104, (part of #110) | One code area: `ValidationIssue` display + `format_issue` + `list` + output formats. One review of one layer. |
| **PR-B** `fix(providers): boundary validation and safe writes` | SW-04, SW-05 (+ undeclared-key refusal), SW-06 | #105, #106, #107 | All three are provider-boundary hardening; three independent commits in one review. |
| **PR-C** `fix(providers): error text and env_file fidelity` | SW-07, SW-10 | #108, #109 | env_file rewrite semantics + error sanitization; both P2, no release gate. |
| **PR-D** `chore(security): supply chain, release workflow, docs` | SW-08 (workflow part), SW-09, SW-11 (docs part) | #73, #7, #110 | Config/docs/supply-chain; no runtime code. |

Then: refresh **PR #101** (release notes fold in the audit fixes and the gate
outcome), merge it, and run the §3 release sequence with the additions in §7.
PR-A is the release blocker and should land first; B/C/D may proceed in
parallel with review. Each finding is exactly one commit inside its PR.

## 3. PR-A — output layer (SW-01, SW-02, SW-03)

### SW-01 — `validate` echoes rejected values (#102)

**Decision (frozen):** drop the raw value entirely; the issue reports a
**length descriptor only** — `len=N`. A short hash (`sha256:…`) was rejected
deliberately: a hash of a low-entropy secret is a guess-verification oracle
for anyone holding the log.

**Spec.** `ValidationIssue::InvalidFormat { .. }` and `InvalidEnum { .. }`
(`src/schema/dependency.rs:49-71`) replace `got: String` with `got_len: usize`
(set to `value.len()` at construction — `src/engine/checker.rs:130-158` and
`check_format`). `format_issue` (`src/main.rs:522-547`) renders, verbatim:

- `InvalidFormat` → `invalid format: expected {expected} (value redacted: len={got_len})`
- `InvalidEnum` → `invalid enum: value not in [{allowed}] (value redacted: len={got_len})`

No other issue variant interpolates a value today (`PatternMismatch` prints
the schema's pattern; `TooShort`/`TooLong` print lengths) — verified, no
change. All three output formats flow through `format_issue`, so human, JSON
`issues[].detail` and `github-actions` are fixed by this one change.

**Tests (red-first).**
- `validate_never_echoes_a_rejected_value_in_human_output`
- `validate_never_echoes_a_rejected_value_in_json_output`
- `validate_never_echoes_a_rejected_value_in_github_actions_output`
- `validate_reports_the_value_length_for_a_rejected_value`
- `enum_rejection_names_allowed_values_but_not_the_value`
  (CLI tests with sentinel `SENTINEL_…` values marked `sensitive: true`; each
  asserts the sentinel is absent from stdout **and** stderr, and the secret
  name + issue class are still present.)

### SW-02 — `list` prints sensitive `default:` unmasked (#103)

**Decision (frozen):** the default branch mirrors the value branch exactly
(`src/main.rs:945-946`): a `sensitive: true` default displays `****` without
`--show-values`, and `({default})` with it. Non-sensitive defaults keep
showing `({default})` as today (non-sensitive values are already displayed by
design). The audit's stricter alternative (`(default set)` for everything) was
rejected: it would hide non-sensitive defaults that `list` deliberately shows.

**Spec.** In `cmd_list`, the `effective_default` branch:
- `def.sensitive && !show_values` → display `****`
- otherwise → display `({default})` (unchanged).

Docs (PR-D carries the wording): schema reference states that `default:` is
masked like a value for `sensitive: true`, and `default:`/`example:` are
placeholders — never real secrets. Rejecting format-failing defaults was
considered and is a non-goal (illustrative defaults are legitimate).

**Tests (red-first).**
- `list_masks_a_sensitive_default_without_show_values`
- `list_shows_a_sensitive_default_with_show_values`
- `list_still_shows_a_nonsensitive_default`
  (the first fails on `9f0edbe`.)

### SW-03 — unescaped output reaches workflow commands and the terminal (#104)

**Decision (frozen):** two small helpers in `src/main.rs` (private fns next to
`format_issue`):

- `escape_workflow_command(s: &str) -> String` — GitHub's documented encoding,
  `%` first: `%` → `%25`, `\r` → `%0D`, `\n` → `%0A`. Applied to **both** the
  `title=` property and the message of every `::error`/`::warning` line.
- `sanitize_display(s: &str) -> String` — every C0 control (U+0000–U+001F,
  which includes ESC), DEL (U+007F) and C1 (U+0080–U+009F) is replaced by
  `?`. Visible `\u{…}` escapes were rejected (they leak structure and add
  code for no security gain).

**Spec.** Apply `escape_workflow_command` to the secret name and
`format_issue` text in the `OutputFormat::GithubActions` arm
(`src/main.rs:451-460`); the line shape stays exactly
`::{level} title=SecretWeaver::{name}: {detail}` (tests pin it). Apply
`sanitize_display` in the human arm to every rendered name and issue string,
and in `cmd_list` to the name column and the displayed value/default. JSON is
machine output (serde escapes controls) — no filter, but values are redacted
there by SW-01/02 anyway.

**Tests (red-first).**
- `escape_workflow_command_encodes_percent_cr_lf` (unit)
- `sanitize_display_strips_c0_c1_and_esc` (unit)
- `gha_output_emits_exactly_one_annotation_for_a_multiline_value`
- `human_output_contains_no_escape_bytes_for_a_hostile_key`
  (the CLI tests feed a value with embedded `\n::warning::FORGED` and a key
  value carrying `\x1b]2;pwned\x07`.)

### `check --format github-actions` (SW-11 bullet, implemented here)

**Decision (frozen):** implement, reusing the same emitter: each check error
emits `::error title=SecretWeaver::check: {sanitized detail}`, warnings
`::warning …`; exit code semantics unchanged. (Rejecting the combination was
the alternative; implementing is more useful and is five lines once SW-03
exists.)

**Tests.** `check_github_actions_format_emits_annotations` (+ human output
unchanged is covered by existing tests).

## 4. PR-B — provider boundaries (SW-04, SW-05, SW-06)

### SW-04 — `shell` provider argv exposure (#105)

**Decision (frozen):** the secret reaches the child on **stdin**, never in
argv and never in the environment (the audit AC demands argv *and* environ
clean; that rules out the env-var option, which same-user `/proc/*/environ`
readers can still see). `{{value}}` renders as the complete quoted shell word
`"$__sw_value"` — the template contract is unchanged (still one shell word,
still injection-proof), and multiple `{{value}}` uses keep working.

**Spec.** `src/providers/shell.rs`:
- `render_inner` maps `{{value}}` → `"$__sw_value"` (single pass rules
  unchanged; `__sw_value` is documented as reserved).
- `exec` (the only caller that receives `secret: Some(…)`) prepends exactly
  `__sw_value=$(cat; printf x); __sw_value=${__sw_value%x}; ` to the rendered
  command and writes the raw value bytes to the child's stdin. The
  `printf x`/`${…%x}` pair preserves values with trailing newlines exactly —
  the frozen write rule ("the written value is never altered") extends to the
  shell transport. Stderr redaction (existing) stays.
- A `push_command`/`check_command` that never reads stdin simply leaves the
  pipe unread — harmless (EPIPE is ignored by the writer side).
- Docs (providers.md, PR-D): `{{value}}` is provided on stdin via a reserved
  shell variable; `cat > file`-style commands work naturally.

**Tests (red-first).**
- `rendered_command_never_contains_the_value` (unit: rendered string has
  `"$__sw_value"`, not the sentinel)
- `value_survives_the_stdin_transport_byte_for_byte` (values with spaces,
  quotes, trailing newline — the existing push tests adapt)
- `probe_argv_and_environ_contain_no_sentinel` (unix: `push_command` dumps
  `$0` and `env` to files; assert the sentinel is in neither, while the push
  round-trip still succeeds)
- the existing injection test (`marker not created`) **stays green unchanged**.

### SW-05 — `github_actions` runtime key names (#106)

**Decision (frozen):** the existing `validate_secret_name`
(`src/providers/github_actions.rs:639-666` — empty, >255, first char,
`[A-Za-z0-9_]`, `GITHUB_` prefix) becomes a **request-boundary guard**: every
`set`, `get`, `delete` and `exists` validates the key and percent-encodes the
path segment before building any URL, erroring before any HTTP request. The
error names the offending key, verbatim:

`secret key '{key}' is not a valid GitHub Actions secret name: {reason}`

(`ProviderError::Validation`.) The audit's second half — **undeclared keys** —
is the long-agreed refuse-by-default, folded in as its own commit (it is the
same hole: attacker-influenced source keys). `cmd_push` (all providers, not
just GHA) refuses source keys absent from the schema unless
`--allow-undeclared` is passed, with the frozen error:

`secret(s) not declared in the schema: {keys}; declare them in secretweaver.yaml or pass --allow-undeclared`

**Tests (red-first).**
- `gha_rejects_path_traversal_key_before_any_request`
- `gha_rejects_query_and_fragment_keys_before_any_request`
- `gha_rejects_percent_encoded_and_space_and_github_prefix_and_empty_names`
  (mock server mounted with a catch-all that **fails the test if hit**)
- `gha_valid_names_still_round_trip` (existing tests stay green)
- `push_refuses_undeclared_source_keys_by_default`
- `push_allow_undeclared_opts_in`

### SW-06 — `env_file` write safety (#107)

**Decision (frozen):** one writer, `write_atomic(path, content)` (new private
helper in `src/providers/env_file.rs`), used by `write_entries`, `cmd_pull`'s
output write and `cmd_init`:

1. `symlink_metadata(path)`: if it is a symlink → refuse, no opt-in flag
   (the audit allows refuse-always; a flag is extra surface):
   `refusing to write {path}: it is a symbolic link -> {target}; pass the real path`
2. temp file in the same directory, name `.{filename}.swtmp-{pid}-{random}`,
   `create_new`, mode `0600` (Unix).
3. write + `sync_all`.
4. replace: if the target existed, restore its permission bits on the temp
   first; `rename` over the target (atomic); best-effort directory `fsync`.
5. any error → temp removed, target untouched.

New files end `0600` on Unix; non-Unix keeps default ACL behavior (documented).

**Tests (red-first, `#[cfg(unix)]` where noted).**
- `new_env_files_are_0600` (unix)
- `overwrite_preserves_the_existing_mode` (unix, 0640 pinned)
- `pull_refuses_a_symlink_output_and_the_target_is_unchanged` (unix)
- `failed_write_leaves_the_previous_file_intact` (read-only directory)
- `no_temp_files_are_left_behind`

## 5. PR-C — fidelity and error text (SW-07, SW-10)

### SW-07 — comments, order, duplicates (#108)

**Decision (frozen):**
- **Duplicates are rejected at parse time** (the "normalise" alternative hides
  corruption; "update all matches" leaves the ambiguity in place). The read
  path (`parse_entries`) errors with, verbatim:
  `duplicate key '{key}' in {path} (lines {a} and {b}); remove the stale line`
- **Rewrites become in-place merges.** `write_entries` reads the existing file
  when present and: keeps every user comment, blank line and their order;
  rewrites an existing key's own line via `format_line` (preserving `export`);
  removes lines of deleted keys; appends new keys at end of file; keeps the
  `# Managed by SecretWeaver` header as the first line exactly once (inserted
  if absent). Files that never existed get today's header-plus-entries form.

**Tests (red-first).**
- `env_file_round_trip_preserves_comments_blanks_and_order` (golden file)
- `env_file_rewrite_updates_keys_in_place_and_appends_new_ones` (golden file)
- `env_file_duplicate_keys_are_rejected_naming_both_lines`
- `set_still_updates_the_single_occurrence` (existing tests stay green)

### SW-10 — provider error bodies (#109)

**Decision (frozen):** raw upstream bodies are **never** echoed. The error
carries status, request id and the provider's structured `message`/`error`
field only, truncated to 120 chars and passed through `sanitize_display`:

`{provider} {op} failed: HTTP {status} (request id {id}): {message}`

(with `request id` and `: {message}` omitted when absent). A `--verbose` flag
was rejected — flag sprawl for a debugging niche; the request id is the
support handle. Applies to `github_actions.rs:383-405` and the `vercel.rs`
error path alike.

**Tests (red-first).**
- `provider_error_never_echoes_the_response_body` (mock 4xx whose body holds
  a sentinel; sentinel absent from the error string, message field preserved)
- `provider_error_sanitizes_control_characters_in_the_message_field`

## 6. PR-D — supply chain and docs (SW-08, SW-09, SW-11)

### SW-08 — release workflow (the part not covered by PR #101)

**Spec.** `dist-workspace.toml` (cargo-dist 0.22.0, `ci = "github"`, five
targets) is complete but has **no generated workflow**. PR-D adds the
cargo-dist-generated `.github/workflows/release.yml` (tag-triggered build of
the target matrix, checksums, upload to the GitHub Release) and the
`dist plan` PR check the generated CI defines — turning the
"not exercised by CI" note into exercised-by-CI. Generation command
`cargo dist init` (maintainer machine if the sandbox lacks cargo-dist —
maintainer ask M5); the PR body pastes the `cargo dist plan` output. The
version bump, `RELEASE_NOTES.md` and the dated changelog cut remain with PR
#101 and the release commit. **Signed tag** = §3 step (maintainer key —
ask M2); checksum publication is what the workflow now does.

### SW-09 — action pinning and merge controls (#7)

**Spec.** Every `uses:` in `.github/workflows/*.yml` is pinned to a full
commit SHA with the version kept as a trailing comment
(`uses: actions/checkout@<40-hex> # v7.1.0`). New script
`scripts/check-action-pins.sh` (fail on any `uses:` matching
`@v?[0-9]` or lacking `@[0-9a-f]{40}`), wired as a CI step and runnable
locally. The platform-side required checks stay deferred to the 1.0
production declaration (ADR-0011, Reading A); PR-D converts that into the
**formal dated risk acceptance** the GO condition 4 requires, as an ADR-0011
addendum with this exact content:

> **Risk acceptance (2026-11-18).** Server-side branch protection and
> required status checks are not enforced on `main`. Accepted by @jtanori
> for the v0.2.x line; the branch-protection payload
> (`scripts/branch-protection.json`) will be applied before the first
> production (1.0) release per ADR-0011. Review date: 2026-06-01 or the 1.0
> release decision, whichever comes first. Compensating controls: local
> pre-push hook, `main-guard` CI tripwire, SHA-pinned actions, required
> review on all PRs by policy.

(Maintainer ask M1 confirms or amends this text before merge.)

### SW-11 — docs and contract drift (#110), the remaining bullets

- `--ci` **stays** (removing it breaks scripts silently) with clap help
  `Accepted for compatibility; the CLI is always non-interactive (currently
  no effect)` and the same sentence in `README.md`, `cli-reference.md` and
  `ci-cd.md`.
- `SECURITY.md`: "two informational advisories (RUSTSEC-2021-0137,
  RUSTSEC-2024-0449)"; the audit-exception record for RUSTSEC-2024-0449 gets
  its missing `tracking` link (issue opened by this PR's author at write
  time, or the tracking field points at the advisory).
- `README.md:47`: replace "A `Cargo.lock` is not checked in yet" with
  "A `Cargo.lock` is committed; releases build `--locked`."
- `frd.md` FR-SEC-1 and `why-schema-is-safe.md`: state that `default:` and
  `example:` are masked for `sensitive: true` like any value (true after
  SW-02) and must hold placeholders, never real secrets.

**Tests.** `check_github_actions_format_emits_annotations` (PR-A);
`action_pin_lint_passes_on_this_repository` (runs the script in a unit/CLI
test); doc edits have no tests (link check is the reviewer's read).

## 7. PR #101 refresh and the release sequence

PR #101 stays open; after PR-A…PR-D merge, push one disclosed update:
`RELEASE_NOTES.md` gains a "Security hardening (2026-11 audit)" section
(headline fix already present; add the SW-01/02 disclosure fix as the top
item), the verification section folds in the audit-gate result, and the
matrices reflect SW-11's docs. Then merge #101 and run `plans/release-73.md`
§3 with these additions:

1. Before the release commit: `bash scripts/check-action-pins.sh` green.
2. Replay the fuzz corpus (`fuzz.yml` blocking replay) at the RC (gate 17).
3. Re-run `scripts/live-push.sh` and `scripts/vercel-live-5a-5d.sh` at the RC
   (gate 18) — the 5a–5d suite must read `5a–5d all green`.
4. Release commit + **signed annotated tag** (`git tag -s v0.2.0`; `git tag
   -v` verified) — maintainer key (M2).
5. `gh release create v0.2.0 --notes-file RELEASE_NOTES.md` — the release
   workflow attaches the platform matrix and `SHA256SUMS` (gate 14/19).
6. Checksum verification from a clean machine (gate 14) + fresh-clone smoke
   (procedure step 6); record all results on #73.

## 8. Maintainer asks (one list, nothing else will be asked)

- **M1.** Confirm or amend the dated risk-acceptance text (§6) before PR-D
  merges.
- **M2.** Is a GPG or SSH signing key set up for annotated tags? If not, we
  record a dated acceptance and ship `v0.2.0` unsigned with `SHA256SUMS`
  only, and signing starts at v0.2.1.
- **M3.** Merge order sign-off: PR-A first (blocker), then B/C/D in any
  order, then the #101 refresh, then the §3 sequence.
- **M4.** Rotate the `VERCEL_TOKEN` that lived in the auditor's untracked
  `.env` (audit §2.5).
- **M5.** If the sandbox cannot run `cargo dist init`, run it once locally
  and commit the generated workflow (one command); PR-D's author will verify
  it against the 0.22.0 template.

## 9. Evidence each PR body will carry

- The named-test list with red-on-unfixed proof (command + failing output
  captured at the pre-fix commit) and the green re-run.
- `cargo test --locked` / `clippy -D warnings` / `fmt --check` results.
- The issue AC checklist ticked against §3–§6 of this plan.
- For PR-D: `cargo dist plan` output and the pin-lint output.

No fix PR re-opens a design question decided here; if code forces a
deviation, the PR body says "deviation from plans/audit-fixes-2026-11.md §X"
and explains — that is the only acceptable reason for a second round.
