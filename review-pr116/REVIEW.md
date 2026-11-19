# PR #116 review — `chore(security)`: release workflow supply chain, action pinning, docs (SW-08, SW-09, SW-11)

**Verdict: request changes.** Two findings block the release path outright (F1 makes
`ci.yml` unparseable; F2 makes every `cargo dist` command in this repository fail at
workspace load), and one (F7) silently disables the MSRV floor for every future PR.

Reviewed against `plans/audit-fixes-2026-11.md` §6 as frozen in revision 7.
Head `arena/bcd63916-secretsurfer`, merge-base `c8d8c54`, 21 files, +1160/−99.
Authored and reviewed by the same agent account, so this is a `COMMENT` review whose
body carries the blocking verdict (`REQUEST_CHANGES` is rejected on one's own PR).

**CI is not evidence here.** Every GitHub check on this repository dies in ~3 s on an
account-billing condition. Nothing below relies on a CI run; every claim is either
read out of the tree or reproduced locally.

---

## Verification I could reproduce (positive)

| Claim | Result |
|---|---|
| `cargo test --locked` = 364 green (225 lib · 3 bin · 109 cli · 1 e2e · 10 fixtures · 15 property · 1 supply-chain) | **Confirmed** — 225+3+109+1+10+15+1 = 364 |
| `cargo clippy --locked --all-targets -- -D warnings` | **Confirmed clean** |
| `cargo fmt --all --check` clean tree-wide | **Confirmed clean** — and the 8 pre-existing `tests/cli` diffs I flagged on #115 are gone (fixed by `c8d8c54`) |
| doctest limitation | Confirmed (`rustdoc` absent from the offline toolchain repack) — the disclosed standing limitation, unchanged |
| `scripts/tests/check-action-pins-test.sh` | 7/7 pass |
| `scripts/tests/live-script-safety-test.sh` | 10/10 pass |
| `scripts/tests/release-workflow-gate-test.sh` | 7/7 static assertions pass |
| All 47 `uses:` pins resolve to real commits | **Confirmed** — resolved every one against the GitHub API (`actions/checkout@3d3c42e…` = v7 tag, `11d5960a…` = v4 tag, `dtolnay` stable/nightly, `Swatinem/rust-cache` 2.9.3, `actions/cache@55cc834…`, upload/download-artifact v4) |

The run-safety work is genuinely good, and I tried to break it. Reverting
`vercel-live-5a-5d.sh` and `live-push.sh` to their pre-PR bodies makes the new shim
test fail on exactly the right assertions (5 red on the Vercel half, 1 on the GitHub
half). That is a real red-first, not a paper one.

---

## Blocking findings

### F1 — `.github/workflows/ci.yml` is not valid YAML (six indentation breaks in the pin migration)

**Severity: blocker.** `yaml.safe_load` fails at line 141. Masking errors one at a time
yields six distinct breaks, all introduced by `bb23334` when the `dtolnay/rust-toolchain`
steps gained a `with:` block:

| Line | Job | Break |
|---|---|---|
| 141 | `fmt` | `toolchain: stable` at the wrong indent → "mapping values are not allowed here" |
| 168 | `clippy` | same |
| 280 | `doc` | `with:` dedented to the step's own level → "expected `<block end>`, but found `?`" |
| 304 | `lockfile` | same |
| 340 | `fmt-fix` | same as 141 |
| 365 | `release` | same as 280 |

Because GitHub only surfaces a workflow file's *first* parse error, the observable
symptom is one red workflow; the actual damage is **all 10 jobs** in `ci.yml` — the
blocking gates (`build-and-test`, `fmt`, `clippy`, `msrv`, `doc`, `audit`, `lockfile`,
`release`) plus this PR's own `supply-chain` job. The `supply-chain` job that is
supposed to enforce the gate test and the pin lint never runs.

**Why the repo's own checks missed it:** `scripts/check-action-pins.sh` greps text and
never parses YAML, and `action_pin_lint_passes_on_this_repository` calls that script. A
green pin lint therefore says nothing about whether the workflow is loadable. See F10.

**Fix (in `F1-F7-F10-ci-yml.diff`):** six indentation lines, nothing else. Verified:
`yaml.safe_load` → 10 jobs, and each `rust-toolchain` step's `with:` is
`{toolchain: stable}` / `{toolchain: stable, components: rustfmt|clippy}` as intended.

**Follow-up I recommend (not in the diff):** add a YAML-parse assertion over
`.github/workflows/*.yml` to `scripts/check-action-pins.sh` (or a sibling script) plus a
fixture, so no future edit can land an unparseable workflow behind a green pin lint.

### F2 — `dist-workspace.toml` is not a valid cargo-dist 0.22.0 workspace manifest

**Severity: blocker.** I pulled the real `cargo-dist` v0.22.0 tree and read the format
instead of trusting the shape of the existing file:

```
axoproject/src/generic.rs
  struct WorkspaceManifest { workspace: Workspace }        // no #[serde(default)]
  struct Workspace { members: Vec<WorkspaceMember> }       // no #[serde(default)]
```

`workspace` is **not** an `Option`, so a `dist-workspace.toml` without a `[workspace]`
table fails TOML deserialization with *missing field `workspace`* — before `[dist]` is
ever read. The shipped fixtures confirm the required shape:

```toml
[workspace]
members = ["dist:generic1", "dist:generic2"]
```

`WorkspaceGraph::find_from_git` tries `generic::get_workspace` **first**, and a
`dist-workspace.toml` that exists but fails to parse is a hard `ProjectBroken` — it does
not fall through to the cargo workspace. This file has existed since before the PR, but
PR #116 is the change that **makes cargo-dist a CI gate** (`supply-chain` job:
`cargo dist plan`, and the gate test with `REQUIRE_DIST=1`). So this PR converts a latent
config bug into a red build, and makes `cargo dist generate-ci` — the documented
regeneration procedure in the patch header and README — unrunnable on this repo.

**Fix (in `F2-dist-workspace-missing-members.diff`):**

```toml
[workspace]
members = ["cargo:."]
```

Verified: parses, `[dist]` still yields `cargo-dist-version = "0.22.0"`,
`create-release = false`, `pr-run-mode = "plan"`, the five targets and the six
`github-custom-runners` entries. `cargo:.` is the member form `init.rs` itself writes.

**Caveat, stated plainly:** I could not execute `cargo dist` here (no crates.io for the
cargo-dist toolchain, and the release-asset CDN is unreachable — I confirmed the 302 to
`release-assets.githubusercontent.com` fails with `SSL_ERROR_SYSCALL`). This finding is
read out of the v0.22.0 source and its fixtures, not out of a local `cargo dist` run. It
is still a blocker because the failure mode is unconditional, but the confirmation run
belongs to M5, and M5 must be run **after** this fix or it will simply report F2.

### F7 — `rust-toolchain.toml` silently overrides the MSRV matrix (SW-08 regression)

**Severity: blocker (silent loss of a gate).** rustup's documented precedence is

```
1. `cargo +toolchain`   2. RUSTUP_TOOLCHAIN   3. directory override
4. rust-toolchain.toml  5. rustup default
```

The new root `rust-toolchain.toml` (`channel = "1.97.0"`) therefore wins over the `msrv`
job's `rustup default 1.89.0`. Both matrix legs would run 1.97.0, the 1.89.0 leg would
pass while testing nothing, and the MSRV floor (`Cargo.toml: rust-version = "1.89"`)
would go untested from this PR onward. The job's own `rustup default` lines read as
though they select the leg, which is what makes this dangerous — it looks correct.

**Fix (in `F1-F7-F10-ci-yml.diff`):** set `RUSTUP_TOOLCHAIN: ${{ matrix.toolchain }}` on
the install step, install with `rustup toolchain install`, then **assert** the active
toolchain:

```yaml
active="$(rustup show active-toolchain)"
case "$active" in
  "${{ matrix.toolchain }}"*|*"${{ matrix.toolchain }}"*) ;;
  *) echo "::error::msrv leg ... is not the active toolchain ($active)"; exit 1 ;;
esac
```

`rustup show active-toolchain` respects `RUSTUP_TOOLCHAIN` and does not consult
`rust-toolchain.toml`, so the assertion is meaningful. I exercised the case statement
against both synthetic values: `1.89.0-x86_64-… (overridden by environment variable
RUSTUP_TOOLCHAIN)` passes, and today's actual situation
(`1.97.0-x86_64-… (overridden by /repo/rust-toolchain.toml)`) fails. The same comment is
added to `rust-toolchain.toml` so the next person does not re-introduce it.

---

## Non-blocking findings

### F3 — the gate test passes with the post-upload guard commented out, and misses REST undrafts

Two mutations that a reviewer would call "the gate is gone" both left
`release-workflow-gate-test.sh` **green**:

1. **Commented-out guard.** `guards=$(grep -c 'json isDraft' …)` counts comment text.
   Turning the post-upload guard into `# test "$(gh release view …)"` keeps the count at
   2, keeps the "brackets the upload" line ordering, and passes. The gate is then
   decorative.
2. **Undraft via the REST API.** The three forbidden patterns are the *literal* `gh
   release create|edit|publish` spellings and `--draft=false`. Inserting
   `gh api -X PATCH repos/…/releases/tags/… -F draft=false` right after the upload —
   which does publish the release — trips none of them.

**Fix (in `F3-F4-gate-test-hardening.diff`):** count only executable lines (strip
full-line comments first, then `grep -n`), and add a REST assertion
(`gh api … releases … (draft=false|-F draft|-f draft)`). Re-running both mutations
against the patched test: guard-commented → `FAIL need both isDraft guards as
executable lines (found 1 live of 2)`; REST undraft → `FAIL REST release edit … present`.

### F4 — the regeneration/byte-identity half of the gate test cannot run as written

`git archive HEAD | tar -x -C "$SCRATCH"` produces a tree **with no `.git`**, and
cargo-dist resolves the GitHub repo through `WorkspaceGraph::find_from_git` /
`LocalRepo::new("git", …)`. In CI the scratch tree is therefore not a git repository and
`generate-ci` cannot do the repo-dependent work; the test either fails for the wrong
reason or the meaningful half never exercises. Separately, the `|| patch -p1 --silent`
fallback would paper over a context mismatch on a file whose exact bytes are the point.

**Fix (in the same diff):** `git init` + an initial commit inside the scratch tree, and
drop the `patch` fallback so `git apply` is the only path. Verified with a stub
`cargo-dist` that exits 1: the test now reports `FAIL cargo dist generate-ci failed`
instead of a silent pass. (`REQUIRE_DIST=1` still fails closed when no tool is present.)

### F5 — README keeps the sentence SW-11 was meant to delete

```diff
 > A `Cargo.lock` is committed; releases build `--locked`.
-> Commit it afterwards for reproducible builds.
```

The replacement line was added and the line it makes contradictory was left in place. In
the same block.

**Fix:** `F5-readme-stale-lockfile-line.diff` (one deletion).

### F6 — three internal contradictions inside the SW-11 rewrite

- `README.md`: `--ci` is **A**ccepted for compatibility — capitalised mid-sentence,
  against the frozen text (`Accepted` is sentence-initial in the plan, lowercase in
  `cli-reference.md` and `ci-cd.md`).
- `ci-cd.md`: still says `--ci` "is also enabled automatically when the `CI` environment
  variable is set", describing runtime behaviour the same edit just declared
  non-existent ("currently no effect").
- `SECURITY.md`: "the two informational advisories … are acknowledged, not silenced — **it
  stays** visible" — pronoun left over from the singular.

**Fix:** `F6-sw11-internal-contradictions.diff`.

### F8 — the new `default:`/`example:` masking claim overstates what the code does

`why-schema-is-safe.md` and `frd.md` now say both fields "are masked for
`sensitive: true` like any value at output time". Checked against the tree:

- `default:` — masked, but only in **`list`**, and only when `sensitive && !show_values`
  (`src/main.rs:1111-1119`, pinned by `list_masks_a_sensitive_default_without_show_values`).
- `example:` — **never rendered by any command at all** (`SecretDefinition::example` is
  parsed and then unused). Nothing masks it because nothing prints it.

For a security-relevant document, "masked" invites the reader to believe the schema file
can hold a real secret safely. It cannot — the file is committed in plain text.

**Fix:** `F8-masking-claim-scope.diff` — states exactly where masking happens, notes
`example:` is never rendered, and keeps the load-bearing instruction (*placeholders
only*) in the foreground.

### F9 — the plan's fourth input class (flags/env) is recorded nowhere

§6 requires the comparison-table header to carry four input classes: tag SHA,
toolchain, image per target, and **flags/environment** — `--locked`, release profile,
`RUSTFLAGS` unset (recorded as empty), `SOURCE_DATE_EPOCH` = tag commit time.
`BUILD-INPUTS-*.txt` records the first three. `SOURCE_DATE_EPOCH` appears nowhere in
`release.yml`, and cargo-dist 0.22.0 has no native support for it (grepped the source), so
it has to come from the workflow. As shipped, an independent rebuild cannot reproduce the
recorded environment from the attached evidence.

**Fix:** `F9-gate-patch-flags-env-class.diff` — both `Record build inputs` steps resolve
`epoch="$(git log -1 --format=%ct "${{ github.sha }}")"`, export `SOURCE_DATE_EPOCH`, and
record `rustflags` and `source-date-epoch` into the per-target file. The patch and
`release.yml` are changed together, and I verified the new patch applies to the pre-patch
file and reproduces the new `release.yml` **byte-identically** (the round trip the gate
test is supposed to enforce).

### F10 — a 40-hex string is not a commit; the pin lint cannot tell

`check-action-pins.sh` validates the *text* after the final `@` with `[0-9a-f]{40}` and
nothing else. `actions/checkout@aaaa…aaaa` passes. Given F1 — where a green pin lint
coexisted with a workflow GitHub cannot load — the lint's guarantee is narrower than its
name suggests.

**Fix (in `F10-pin-provenance-verify.diff` + CI wiring):** opt-in `VERIFY_PINS=1` mode
resolves every external ref via `gh api repos/$repo/commits/$ref`. Hermetic by default
(the pin-lint step and `action_pin_lint_passes_on_this_repository` are unchanged); the
`supply-chain` job runs the verifying mode with `GH_TOKEN`. Verified: a fabricated SHA
passes regex-only and fails with `VERIFY_PINS=1`; **all 47 pins in this repository
resolve** to real commits.

---

## Deviation from §6, for the record

§6's build-only bullet is *"`gh release upload` only"*. The template is not a pure
upload: it still runs

```yaml
cargo dist host "${{ needs.plan.outputs.tag-flag }}" --steps=upload --steps=release …
```

For GitHub, `release_hosting` is a no-op (the `HostingStyle::Github` arm is a comment:
*"implemented in CI backend"*), so nothing publishes — but the gate test cannot see that,
and a future cargo-dist version that implements the arm would publish behind a green
gate. §6's wording (*"creates, publishes or undrafts nothing under any path"*) is
stronger than the artifact guarantees. Either narrow the plan text or add a gate
assertion that `--steps=release` never runs. I did not change this; it needs a decision,
not a patch.

Also observed, not filed as findings: `rust-toolchain-version` is a deprecated cargo-dist
key and correctly unused; `dist-workspace.toml`'s header comment still says "not exercised
by CI", which is now false (`supply-chain` job) — worth deleting while F2 is edited.

---

## Maintainer items (unchanged, but M5 now depends on F2)

- **M1** — GO-4 risk-acceptance dates. Still outstanding; nothing in this review changes it.
- **M5** — the cargo-dist 0.22.0 confirmation run. **Must be run after F2 lands**, or it
  will fail on the missing `[workspace]` table rather than on anything the PR intended to
  check.
- **M6** — the `serde_yaml` remediation issue URL; the registry correctly keeps `tracking`
  absent meanwhile and now says *removal work not yet scheduled*.

---

## Patch set

| File | Finding | Lines |
|---|---|---|
| `F1-F7-F10-ci-yml.diff` | F1 (six indents), F7 (MSRV override + precedence note), F10 (CI wiring) | 124 |
| `F2-dist-workspace-missing-members.diff` | F2 | 18 |
| `F3-F4-gate-test-hardening.diff` | F3, F4 | 55 |
| `F5-readme-stale-lockfile-line.diff` | F5 | 12 |
| `F6-sw11-internal-contradictions.diff` | F6 | 42 |
| `F8-masking-claim-scope.diff` | F8 | 40 |
| `F9-gate-patch-flags-env-class.diff` | F9 | 139 |
| `F10-pin-provenance-verify.diff` | F10 (lint) | 37 |
| `ALL-FIXES.diff` | everything, 12 files, +140/−41 | 463 |

Verified mechanically: applying the eight patches in that order to a clean `4b2ebca`
checkout reproduces the validated tree byte-for-byte (`diff -r` clean). With the full set
applied: `cargo test --locked` = **364 green**; `cargo clippy -D warnings` clean;
`rustfmt --check` clean tree-wide; all three shell suites pass; `ci.yml` and `release.yml`
both `yaml.safe_load` (10 and 5 jobs); `release-workflow-gate.patch` round-trips
byte-identically in both directions; the two gate-test mutations above now fail the gate
test; and `VERIFY_PINS=1` resolves all 47 pins.

## Why request changes

F1 and F2 each stop the workflow dead, and F7 quietly retires a gate that has nothing to
do with this PR's subject. The rest are real but small. I would merge this on the commit
that fixes those three.
