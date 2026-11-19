# Independent deep review — PR #115 (SW-07 + SW-10)

**Scope:** `refs/pull/115/head` @ `125bf5e` (`f2e6ad2` SW-07, `125bf5e` SW-10) against
`c05ed46`, checked line by line against `plans/audit-fixes-2026-11.md` **revision 7** §5.
**Verdict: request changes** — 2 blocking test-integrity defects, 1 unfrozen-behavior deviation,
plus 3 fidelity gaps and 3 hygiene items. Nothing here re-opens a design question the plan froze;
every finding is checked against the frozen text. All fixes below were applied to this checkout
and run; the stacked result is **363 tests green** (lib 225 · bin 3 · cli 109 · e2e 1 · fixtures 10 · property 15), `cargo clippy --all-targets -- -D warnings` clean, `rustfmt --check` clean
on every touched file.

> **How this was verified.** This workspace has no system Rust, so verification used the
> repository's own offline sandbox (`python3 scripts/agent-sandbox.py setup|crates|run` — an
> unofficial 1.97.0 repack, no rustdoc; exactly what `AGENTS.md` describes). Numbers quoted are
> from that toolchain, not from GitHub Actions. **GitHub checks on PR #115 show all 8 jobs red in
> ~3 s** — failure before any step starts (the same account-billing condition recorded on
> #113/#114), so there is no CI evidence either way for this PR. The PR body's "356 green ·
> clippy clean · fmt clean" is reproducible: I got the same six suite totals on `125bf5e`
> (218 / 3 / 109 / 1 / 10 / 15, doctest failing to spawn `rustdoc` — the disclosed standing
> limitation).

---

## A. What is correct (verified, no action)

- **SW-07 merge core.** `merge_rewrite` keeps comments/blanks/order, rewrites an existing key's
  line in place via `format_line` (so `export` survives as a *boolean*), deletes deleted keys'
  lines, appends new keys, and emits `# Managed by SecretWeaver` first exactly once. Golden
  round-trip and rewrite tests pin real bytes; `set_still_updates_the_single_occurrence` is green
  on the pre-fix tree, as the plan's guard requires.
- **Red-first proof for SW-07 (reproduced).** Reverting only `write_entries`/`parse_entries` to
  the `c05ed46` shapes and running the four `sw07_tests` gave **3 failed / 1 passed** — exactly the
  PR's claim.
- **SW-07 duplicate rejection.** Frozen string, 1-based lines, both line numbers, and it fires on
  read *and* propagates through `set`/`delete`/`pull` before any write (verified: file untouched).
- **SW-10 frozen shape.** `{provider} {op} failed: HTTP {status} (request id {id}){hint}` in both
  providers; earlier parenthetical `(401)` forms are gone; the 401/403/404(/422) guidance text is
  preserved as the hint in both providers.
- **SW-10 redaction pipeline.** Redact → filter → truncate, in `traits::sanitized_request_id`,
  shared by both providers. Replacing the pipeline with filter→truncate→redact turned
  `request_id_redaction_precedes_filtering` red, so that ordering is genuinely pinned.
- **SW-10 no remote free text.** GitHub's body/`message` and Vercel's `/error/message` never reach
  the error string; the two migrated tests now assert absence, not presence.
- **No new `unwrap`/`expect`/`panic!`** in production code of any touched module; the `Debug`
  derive on `Entry` is test-only scaffolding and is fine.
- `providers.md` SW-07/SW-10 sections match the implementation as written.

---

## B. Blocking findings

### B1 — *P1* — `request_id_secret_across_the_truncation_boundary_is_redacted` cannot fail
`src/providers/github_actions.rs:1959`

The test is the **only** pin for the plan's round-3 ordering rule, and its fixture puts the
secret entirely **past** the 64-char cap:

```rust
let dirty = format!("{}CROSSBOUNDARY-SECRET{}Z", "A".repeat(62), "Y".repeat(10));
//                             ^ starts at byte 62 -> 19 bytes, ends at 81
```

62 filler + 19 secret = 81 > 64, so truncation alone removes it. I ran the test against a
filter→truncate→redact mutant and it **passed** (only the `b64` test went red). The plan's own
premise — "one crossing the 64-char boundary" — requires the secret to *start* inside the cap.

**Calculated fix** (`F2`, `review-pr115/F1-F2-F5-github-actions.diff`): 50 filler chars
(secret spans bytes 50–68), assert on the secret's first 5 chars and on `REDACTED`:

```rust
// 50 filler chars: the secret starts inside the cap and crosses it.
let dirty = format!("{}CROSSBOUNDARY-SECRET{}", "A".repeat(50), "Y".repeat(14));
...
assert!(!err.contains("CROSS"), "secret fragment leaked: {err}");
assert!(err.contains("REDACTED"), "redaction marker missing: {err}");
```

Verified: red under the filter-first mutant (`request id AAAA…AAAAACROSSBOUNDARY-`),
green on the shipped order.

### B2 — *P1* — `provider_error_sanitizes_and_bounds_the_request_id` is vacuous if the clause is omitted
`src/providers/github_actions.rs:1929-1932`

The bounds assertions are derived with `nth(1).unwrap_or_default()`:

```rust
let id = err.split("(request id ").nth(1).unwrap_or_default();
let id = id.split(')').next().unwrap_or_default();
assert!(id.len() <= 64);  // "" passes
```

An implementation that **drops every request id** (returning `None` unconditionally) satisfies
this test, `request_id_secret_across_…` (after B1's fix it would still fail—see below), and
`request_id_redaction_precedes_filtering`… except the last one needs `REDACTED`. Demonstrated:
adding `if bytes.len() > 128 { return None; }` to `sanitized_request_id` left **all five SW-10
tests green** (the 300-char garbage id was silently dropped, which is precisely the class of bug
the test exists to catch). Because `}` and the empty string both pass `len() <= 64` and trivially
satisfy the charset assertion, the test only pins *"whatever is shown is short"* — not *"the
clause is shown."*

**Calculated fix** (`F2`): require the clause before bounding it, and add the missing positive
case:

```rust
assert!(err.contains("(request id "), "request-id clause missing: {err}");

#[tokio::test]
async fn a_long_valid_request_id_is_truncated_not_dropped() {
    let server = MockServer::start().await;
    mock_4xx(&server, 404, "gone", &"a".repeat(300)).await;
    let p = provider(&server).await;
    let err = p.set("FOO", "v").await.unwrap_err().to_string();
    assert!(err.contains("request id "), "{err}");
    let id = err.split("(request id ").nth(1).unwrap_or_default();
    let id = id.split(')').next().unwrap_or_default();
    assert_eq!(id.len(), 64, "valid id must be kept up to the cap: {id:?}");
}
```

Verified: with the `>128 → None` mutant the new test is the one that fails.

---

## C. Deviation from the frozen plan

### C1 — *P2* — the 403 hint still depends on remote text (§5 SW-10: "the message only classifies rate limiting internally")
`src/providers/github_actions.rs:413-419, 438-449`

`message.to_lowercase().contains("rate limit")` is remote-controlled input selecting which of two
hints is shown. It is not *displayed*, so it is not a disclosure, but it contradicts the sentence
this PR added to `providers.md` ("remote response text … is never displayed" is true; "never
**used**" is not what the code does), and it means a hostile/garbled body can steer the guidance
to "wait for the reset" when the real cause is the `GITHUB_TOKEN` permission — the exact
misdiagnosis the 403 hint exists to prevent. It also forces the code to parse an error body that
would otherwise never be read.

**Calculated fix** (`F1`): stop reading the body at all, and merge the two hints so no branch
depends on remote data. Verified: bodies containing `rate limit exceeded`, HTML, and a sentinel
all produce the same text; a 500 with `hunter2` in the body leaks nothing.

```rust
drop(resp.bytes().await);  // the body is never parsed, classified or displayed

403 => ProviderError::Auth(format!(
    "{head}: If the limit was reached, wait for it to reset or use a token with a \
     higher quota; otherwise the automatic GITHUB_TOKEN cannot manage Actions \
     secrets — use a fine-grained PAT with *Repository permissions → Secrets \
     (read and write)*, or a classic PAT with `repo` scope, exposed via `token_env_var`."
)),
```

New test `forbidden_hint_is_independent_of_the_remote_body` is **red on `125bf5e`** (only the
rate-limit sentence appears) and green after. Update the `providers.md` SW-10 paragraph with one
sentence: *the body is not read at all; the 403 hint covers both causes.*

---

## D. Fidelity gaps in the new merge behavior

All three are places where the implementation is *narrower* than the bullet this PR added to
`providers.md`, so the doc currently overclaims. Each is a small, local change; choose fix-or-
reword, but not silence.

### D1 — *P2* — a no-op rewrite is not byte-identical for CRLF files, indented lines, and `EXPORT  key` spacing
`src/providers/env_file.rs:195-231`

`merge_rewrite` re-emits every non-key line verbatim but *reconstructs* each entry line through
`format_line`, joins with `"\n"`, and `str::lines()` strips the `\r`. Reproduced (probe tests
deleted afterwards) — `pull` of an unchanged state rewrote:

| on disk | after `pull` |
|---|---|
| `A=1\r\nB=2\r\n` | `# Managed by SecretWeaver\nA=1\nB=2\n` |
| `  A=1\nB=2\n` | `# Managed by SecretWeaver\nA=1\nB=2\n` |
| `EXPORT  A=1\n` | `# Managed by SecretWeaver\nexport A=1\n` |

A Windows checkout's whole file flips EOL on the first `pull`; indentation is dropped. The plan
freezes "rewrites an existing key's own line via `format_line`", so re-emission itself is in spec —
but the header bullet "in-place merges … their order are kept" now reads as byte preservation, and
`cli-reference.md:126` already promises `pull` is "idempotent".

**Calculated fix** (`F3`, part of `F3-F4-env_file.diff`): detect the file's dominant EOL and join
with it; skip the write entirely when the merged text equals the input (kills mtime churn and makes
idempotence literal):

```rust
let eol = if existing.contains("\r\n") { "\r\n" } else { "\n" };
...
Ok(all.join(eol) + eol)
```

```rust
if content == existing {
    return Ok(());
}
```

Verified: no-op `pull` now leaves a CRLF file byte-identical; the golden LF tests are unaffected.
(Indentation and `EXPORT` casing need either per-line reconstruction from the source line or a doc
sentence; I did not implement that — flagging the doc as the minimum.)

### D2 — *P2* — a user's inline ` # comment` on a key's line is deleted when the value is rewritten
`src/providers/env_file.rs:202-212`

Parsing drops the trailing comment (correct — it is not part of the value), but the merge then
rewrites the whole line from `format_line`, so `A=1 # prod only` becomes `A=9` with the comment
gone. The PR's doc bullet promises comments are kept; an inline comment **is** a comment, and it is
the most common way to annotate a single key. Reproduced on `125bf5e`.

**Calculated fix** (`F4`, same patch): reattach the tail for single-line unquoted entries.

```rust
/// The user's trailing ` # comment` on a single-line entry, as written.
fn trailing_comment(raw_line: &str) -> Option<&str> { /* byte scan for ` #`, skip quoted values */ }
...
let trailing = if start == end { trailing_comment(raw[*start]) } else { None };
let line = format_line(&e.key, &new_e.value, e.exported);
out.push(match trailing { Some(c) => format!("{line} {c}"), None => line });
```

New test `env_file_rewrite_preserves_an_inline_trailing_comment` pins
`"A=1 # prod only"` → `"A=9 # prod only"`. Verified green; full lib suite green (42 env_file tests).

### D3 — *P2* — `write_entries` can be handed a duplicate state and silently writes the first value
`src/providers/env_file.rs:59-79, 222-226`

The plan's duplicate guarantee is enforced in the *reader* (`parse_entries`). `write_entries` is
`pub(crate)`-reachable with any `&[Entry]`; a duplicate `key` there hits
`written.insert(...)` returning `false` and the second entry **vanishes**, writing a partial state
with no error — the same silent-divergence class SW-07 exists to remove. (Only `pull`'s internal
loop calls it today, so this is defence in depth, not a live bug.)

**Calculated fix** (`F3`): re-check at the write boundary and refuse:

```rust
let mut keys = std::collections::HashSet::new();
for e in entries {
    if !keys.insert(e.key.as_str()) {
        return Err(ProviderError::Validation(format!(
            "duplicate key '{}' in the entries to write; refusing to write a partial state", e.key
        )));
    }
}
```

Plus the shared `reject_duplicates(&spans, path)` helper so `merge_rewrite` also refuses a file
whose spans collide. New test `write_entries_refuses_a_duplicate_state` asserts the file is
unchanged on refusal. Verified green (the naive tail-guard version of this breaks seven existing
tests — insert-only-if-absent is load-bearing; the top-of-function check is the correct shape).

---

## E. Test-integrity gap (advisory, but cheap)

### E1 — *P2* — no test pins that the submitted value is threaded into the **write** error path
`src/providers/github_actions.rs:644`

The plan's `{id}` rule says "the configured token **or the just-submitted value**". Only
`public_key(&scope, Some(value))` is exercised by the new tests (the 4xx mock hits the GET
public-key call). Changing the PUT arm to `error_from_response(resp, &context, None)` leaves **all
five SW-10 tests green** — reproduced. A response that echoes the submitted value in
`x-github-request-id` on a failed PUT would then be displayed.

**Calculated fix** (`F5`, in the GHA patch): mock public-key 200 + PUT 500 with
`x-github-request-id: rid-evil-SUBMITTED_VALUE_9d2c`; assert the value is absent and `REDACTED`
present. Verified: red against the `None` mutant, green on `125bf5e`.

### E2 — *P2* — Vercel's SW-10 wiring is untested beyond two migrated assertions
`src/providers/vercel.rs:1219-1239`

The whole Vercel half of SW-10 (token redaction, value redaction, filter, 64-cap, non-display of the
structured message) has no test: the only changes are two re-pointed `contains` assertions. A
regression that pastes `x-vercel-id` raw would pass.

**Calculated fix** (`F6`, `F6-vercel-tests.diff`): assert `"Project not found"` is absent in the
existing 404 test, and add `vercel_request_id_is_redacted_filtered_and_bounded` — PATCH 500 whose
`x-vercel-id` embeds the submitted value after 40 `x`s plus 300 `y`s, and whose body carries a
sentinel. Verified green (the only mock shape that works is `PATCH /v9/projects/{id}/env/{record}`
— `set` on an existing `plain` record is an edit, not a create).

---

## F. Hygiene

- **F1 — *P3* — longest-first redaction.** `sanitized_request_id` applies needles in caller order
  `[token, submitted]`. When one is a prefix of the other (`tok=abcd`, value `abcdef`), the earlier
  pass shortens the match and the later needle leaves residue: `rid-abcdef` → `rid-REDACTEDef`.
  Real tokens/values rarely nest, but the fix is three lines (`needles.sort_by_key(Reverse(len))`)
  and removes the ordering dependency. Patch: `F8-redaction-order.diff`; verified both orders
  yield `rid-REDACTED-1234`.
- **F2 — *P3* — commit `125bf5e` contains `cargo fmt` churn in `src/main.rs`** (4 hunks, unrelated
  to SW-10: `cmd_check` stages join, `cmd_push` no-secrets line, push error line, `cmd_info`
  provider_options). Not wrong — it fixes the 4 main.rs diffs that `rustfmt 1.97` reports on
  `c05ed46` — but it belongs in a `style:` commit, which `CONTRIBUTING.md` requires. Recommend
  splitting before merge so the SW-10 diff is reviewable in one pass.
- **F3 — *P3* — the PR body's "fmt clean" needs a footnote.** On this toolchain
  `cargo fmt --all -- --check` is still **red on 8 test-file diffs** (`tests/cli/check_tests.rs`
  ×2, `github_actions_tests.rs`, `push_pull_tests.rs` ×4, `validate_tests.rs`), all pre-existing at
  `c05ed46` and untouched by this PR. Every changed file is rustfmt-clean; the tree-wide gate is
  not. Say so in the body (or land the `style:` commit that clears it) — otherwise the next agent
  reads "fmt clean" as a tree-wide claim.
- **F4 — *P3* — the flake note is right to keep, but the characterization can be sharper.** I ran
  the full lib suite 8× and the full suite 6× on this tree with no failure; `tmp_file()` is an
  isolated `TempDir` whose only shared state is the process's `PATH`-free `sh -c` execution, so
  the plausible (unproven) mechanism is machine load, not a data race. "One-off, environmental,
  not reproduced in 8 lib / 6 full runs" is a stronger and safer line than "no mechanism
  identified."

---

## G. Nothing else found

Checked and clean: `pull`/`set`/`delete` all route through the merge (no write path bypasses
`write_entries`); the frozen duplicate error cannot fire spuriously on multi-line quoted blocks
(spans are non-overlapping by construction); `truncate` after `filter` cannot split a multi-byte
char (filter output is ASCII); `REDACTED` cannot itself match a later needle in a way that leaves
a partial secret (a full-needle match is removed whole; nesting is F1); env_file's `Entry` derive
leaks nothing; `github_actions`/`vercel` `Debug` impls still redact the token; no new network
calls or auth changes.

---

## H. Patches

| file | findings | verified |
|---|---|---|
| `F1-F2-F5-github-actions.diff` | B1, B2, C1, E1 | 47 GHA unit tests green; B1/B2/E1 red-first demonstrated against mutants |
| `F3-F4-env_file.diff` | D1, D2, D3 | 42 env_file tests green; each new test red-first |
| `F6-vercel-tests.diff` | E2 | 28 vercel tests green |
| `F8-redaction-order.diff` | F1 | green; nesting case pinned |
| `ALL-FIXES.diff` | all | **363 green**, clippy `-D warnings` clean, rustfmt clean |

Apply order: `F1-F2-F5` → `F6` → `F3-F4` → `F8` (each independent except F1/F2/F5 share
`src/providers/github_actions.rs` and are already stacked). None of them re-opens a frozen
decision: C1 restores the plan's own "message only classifies rate limiting" by removing the
classification; B1/B2/E1/E2 are test-only; D1–D3 implement the bullet the PR already documents.
