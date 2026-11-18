# Security and release-readiness audit — v0.2.0 candidate

**Status:** NO-GO for v0.2.0 (2026-11-18)
**Target:** `9f0edbe2711c2538f0d39b66961aa9cae84bbd1a` — `main`, merge of PR #100
**Commit date:** 2026-11-17T22:18:18-07:00 (`v0.1.0-169-g9f0edbe`)
**Auditor:** single independent pass (AI), static review plus synthetic
reproduction. No separate human reviewer was available; this is disclosed as a
self-performed review, not an external audit.
**Method:** read-only. No commits, tags, pushes, publishes or provider writes.
All reproductions ran outside the repository against the locally built binary
with synthetic sentinel values.

This document is the audit record. The findings are tracked as issues; the
mapping is in [Tracking](#11-tracking).

---

## 1. Decision

### NO-GO for v0.2.0.

Two P0 requirements are violated in shipped code and reproduced at the pinned
SHA:

- `FR-SEC-2` / `FR-CLI-12` — secret values must be masked in all output by
  default. Failing `validate` prints the rejected value in human, JSON and
  `github-actions` output, including for `sensitive: true` secrets (**SW-01**).
- The same requirement is bypassed by `list`, which prints schema `default:`
  values unmasked even when `sensitive: true` and without `--show-values`
  (**SW-02**).

Documentation that warns about these gaps is **not a mitigation**: the default
path still writes secrets into CI logs, pull-request annotations and terminal
scrollback, which is the disclosure channel the product exists to prevent.

The build is healthy: formatting, clippy, the full test suite in debug and
release profiles, release build, MSRV check and `cargo audit` all pass (§3).
The blocker is not test failure. It is confirmed disclosure behaviour, plus
absent release-identity and artifact-integrity controls (**SW-08**) and
unenforced merge controls (**SW-09**).

### Conditions that would change the decision to GO

1. SW-01 and SW-02 fixed, with regression tests that fail if a sentinel value
   appears in any output format (§10).
2. SW-08 closed: `version = "0.2.0"`, dated changelog section, signed annotated
   tag, reproducible artifact build, published checksums, and a release
   workflow that actually runs (`dist-workspace.toml` currently says "not
   exercised by CI").
3. SW-03 to SW-06 either fixed or explicitly accepted in writing by the
   maintainer with user-facing disclosure, and the `--ci` documentation
   corrected (SW-11).
4. Server-side required checks enabled, or the plan-gated exception recorded as
   a formal, dated risk acceptance (SW-09).
5. Fuzzing and live-provider conformance re-run against the release candidate
   (§2.4 — not assessed in this audit).

Until 1–4 are satisfied the release remains NO-GO regardless of local test
results.

---

## 2. Scope and evidence

### 2.1 In scope

| Area | Coverage |
|---|---|
| CLI (`init`, `check`, `validate`, `list`, `push`, `pull`, `diff`, `info`, `generate`) | Full source read; behaviour reproduced where safe |
| Schema parser, types, dependency graph, stage resolver | Full read plus adversarial probes |
| Validation engine and issue formatting | Full read plus reproduction |
| `env_file`, `shell`, `github_actions`, `vercel` providers; AWS/Vault stubs | Full read of implemented providers; stubs identified |
| Orchestrator merge semantics, withheld and write-only handling | Full read |
| Security scanner | Read (heuristic, advisory by design) |
| Build, dependency, audit and release configuration | Executed |
| CI workflows, hooks, branch-protection payload, Dependabot, cargo-dist | Read |
| Security, release and incident documentation | Read |
| Tests (unit, integration, property, conformance, mock HTTP) | Executed |

### 2.2 Not assessed

- **Fuzzing** — no nightly toolchain or `cargo-fuzz` in the audit environment.
- **Live provider behaviour** (GitHub, Vercel) — no credentials used, no live
  writes.
- **Windows-native behaviour.**
- **Memory zeroization and side channels** — out of scope by design.
- **Independent cryptographic review**; source review of the 223 transitive
  crates.

None of these count as a pass.

### 2.3 Build and test evidence

Environment: macOS Darwin, `x86_64-apple-darwin`, `rustc`/`cargo` 1.99.1; repo
MSRV `1.89`, edition 2021. These are local equivalents of CI, not GitHub
Actions results.

| Check | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --check` | PASS |
| Lints | `cargo clippy --locked --all-targets -- -D warnings` | PASS |
| Tests | `cargo test --locked` | PASS — 193 + 81 + 1 + 10 + 15 passed, 0 failed, 1 doctest ignored |
| Release tests | `cargo test --release --locked` | PASS — same 300 tests, 0 failed |
| Release build | `cargo build --release --locked` | PASS |
| MSRV | `cargo +1.89.0 check --locked` | PASS |
| Advisory policy | `python3 scripts/check_audit_exceptions.py` | PASS — 2 records, 0 suppressed; RUSTSEC-2024-0449 has no `tracking` link |
| Dependencies | `cargo audit` 0.22.2 | PASS with 2 acknowledged warnings — RUSTSEC-2021-0137 (`sodiumoxide`), RUSTSEC-2024-0449 (`unsafe-libyaml` via `serde_yaml`); 0 vulnerabilities |
| Dependency metadata | `cargo metadata --locked` | 223 packages, 0 `build.rs` targets; licences reviewed |

### 2.4 Adversarial probes

Duplicate YAML keys are rejected; 20 000-level nesting fails fast (0.29 s); an
827-byte alias bomb fails fast (1.37 s, no hang). Endpoint mocks were local
servers; a synthetic token `ghp_FAKE_AUDIT_TOKEN` was used only to confirm
header placement.

### 2.5 Handling of repository content and credentials

The repository was treated as untrusted; scripts were read before execution and
only `cargo`, `python3 scripts/check_audit_exceptions.py` and the built binary
were run. An untracked, gitignored `.env` in the audit working tree contains a
live-looking `VERCEL_TOKEN`. It was not read into any command, not transmitted,
and is not quoted here. **Action for the operator:** rotate that token if the
file may have left the machine.

---

## 3. Confirmed positives

1. **GitHub sealed-box crypto is correct.** `sodiumoxide::crypto::sealedbox::seal`
   is the real `crypto_box_seal` construction; the 32-byte Curve25519 key
   length is checked; the token is attached only by `send_url`; `ApiOrigin`
   enforces scheme/host/port and base path, which blocked cross-origin token
   leakage in the probe; `Link` pagination is bounded at 100 pages and
   origin-checked.
2. **Shell quoting prevents command injection.** A value
   `'; touch /tmp/sw_pwned_marker; echo '` was single-quoted correctly and did
   not execute. The exposure is argv visibility (SW-04), not evaluation.
3. **Vercel provider design is careful.** Edit-only `PATCH`, `sensitive` and
   `secret` types preserved, ids percent-encoded, ambiguous keys degraded to
   masked placeholders, truncated lists refused, stored forms treated as
   write-only and never written over local values, branch-scoped records
   excluded.
4. **Orchestrator merge logic is sound.** Later providers override earlier
   ones; write-only placeholders never override a readable value; read failures
   are named, not silently skipped; every provider is attempted before a
   non-zero exit.
5. **Parser is hardened against YAML abuse.** Duplicate keys rejected, deep
   nesting fails fast, alias expansion fails fast, inheritance cycles rejected
   at load and re-checked in the resolver.
6. **Push refuses to write non-secrets.** Mask text and empty values are
   filtered (empty only for env-file-only stages); an empty push source fails
   rather than going green.
7. **Write-only semantics are enforced end to end.** `pull` refuses write-only
   providers; `validate` skips format/length checks on masked keys; `get_all`
   refuses to treat stored forms as values.
8. **Audit exception process is real.** Machine-readable `ignore` list, human
   registry, expiry/owner/rationale, drift detection, 180-day cap, no
   suppressions currently.
9. **Incident-response material is strong** for a project this size:
   credential inventory, rotation duties, a hermetic tabletop drill and honest
   known-limitations text.
10. **Property tests and a fuzz corpus exist**, with blocking corpus replay in
    `fuzz.yml`.

---

## 4. Threat model

**Assets:** secret values (provider-side and in `.env` files); provider admin
tokens (`GITHUB_TOKEN`, `VERCEL_TOKEN`); the release artifact; the schema
(metadata only).

| Actor | Capability | Boundary |
|---|---|---|
| Developer on a shared host | `ps`, `/proc/*/cmdline`, same-user file read | local OS |
| CI runner / pull-request author | controls `.env` content, PR text, workflow logs | CI log is a publication channel |
| Malicious repository | controls `.env` keys/values, can plant symlinks | victim filesystem when `pull`/`push` runs |
| Network attacker | cannot read TLS (rustls) | transport |
| Provider API | returns error bodies, stored forms | trusted for availability, not secrecy |
| Supply chain | 223 crates, GitHub Actions, release artifacts | build and release |

The assumption that fails today is "values only leave through `--show-values`".
Failing `validate`, `list` defaults and raw output encoding break it.

---

## 5. Severity definitions

| Severity | Meaning |
|---|---|
| Critical | Unauthenticated compromise, or bulk secret exfiltration with no precondition |
| High | Secret disclosure or release-integrity failure on a realistic default path; blocks release |
| Medium | Disclosure or integrity impact requiring a local/preconditioned foothold, or a contained bypass |
| Low | Hardening, defence-in-depth, documentation or contract drift |
| Info | Observation with no direct security impact |

---

## 6. Findings

| ID | Severity | Title | Reproduced | Release blocker |
|---|---|---|---|---|
| SW-01 | High | `validate` echoes rejected secret values in every output format | Yes | Yes |
| SW-02 | High | `list` prints schema `default:` unmasked for sensitive secrets | Yes | Yes |
| SW-03 | Medium | Unescaped values and keys reach GitHub workflow commands and the raw terminal | Yes | Fix or accept |
| SW-04 | Medium | `shell` provider exposes the secret in child-process argv | Yes | Fix or accept |
| SW-05 | Medium | `github_actions` does not validate runtime key names; same-origin path traversal and query injection | Yes | Fix or accept |
| SW-06 | Medium | `env_file` writes are non-atomic, symlink-following and 0644 | Yes | Fix or accept |
| SW-07 | Low | `env_file` rewrite drops comments; duplicate keys persist | Yes | No |
| SW-08 | High (gate) | Release identity and artifact integrity are absent | Static | Yes |
| SW-09 | Medium | Merge controls are advisory; actions pinned by mutable tags | Static | Fix or record acceptance |
| SW-10 | Low | Provider error text embeds upstream response bodies | Static | No |
| SW-11 | Low | Documentation and contract drift (`--ci`, advisory count, Cargo.lock, `check` format) | Static | No |

### SW-01 — `validate` echoes rejected secret values in every output format

- **Severity:** High — release blocker.
- **Affected:** 0.1.0 through `9f0edbe`; proposed 0.2.0.
- **Location:** `src/engine/checker.rs:130-158` (stores `got`),
  `src/schema/dependency.rs:49-71`, `src/main.rs:432-460` (JSON and
  `github-actions`), `src/main.rs:522-547` (`format_issue`),
  `src/main.rs:487-493` (human).
- **Preconditions:** a value that fails a `format:` or `enum:` check. The value
  comes from the stage's readable providers (`.env`, Vercel plaintext) and can
  be `sensitive: true`.
- **Scenario:** a developer runs `secretweaver validate --stage production`
  locally or in CI. A malformed credential (a rotated key with a stray newline,
  a placeholder pasted into the wrong field, a value from a compromised
  provider) is printed verbatim into the terminal, the CI job log and, with
  `--format github-actions`, a pull-request annotation.
- **Impact:** disclosure of the exact secret to CI logs, reviewers, log
  aggregators and ticket attachments. Contradicts `FR-SEC-2` and `FR-CLI-12`
  (both P0).
- **Evidence:** reproduced with synthetic `.env.production` containing
  `DB_URL=SENTINEL_FORMAT_LEAK_9f3a` and `MODE=SENTINEL_ENUM_LEAK_7c1b`,
  `sensitive: true`. The sentinel appeared in human output, JSON
  `issues[].detail`, and the `github-actions` annotation. Confidence high;
  reproduced: yes.
- **Fix:** remove `got` from `InvalidFormat`/`InvalidEnum`, or replace it with a
  non-reversible descriptor (`len=…`, `sha256:<8 hex>`); never interpolate a raw
  value in `format_issue`, including via JSON and workflow commands. Add
  regression tests for all three formats.

### SW-02 — `list` prints schema `default:` unmasked for sensitive secrets

- **Severity:** High — release blocker.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/main.rs:945-946` (default branch), display at
  `src/main.rs:956`.
- **Preconditions:** a secret is unset in the provider and the schema defines
  `default:` for the stage (child defaults win, then parents).
- **Scenario:** a user puts a real or realistic value in `default:` (nothing
  prevents it). `secretweaver list --stage production` prints `(VALUE)` even
  when `sensitive: true` and `--show-values` was not passed.
- **Impact:** violates `FR-SEC-2` and the schema-reference statement that
  `sensitive: true` masks values in `list`. Because the schema is committed,
  the incremental exposure is the log and paste channel, which is exactly what
  the masking contract promises to close.
- **Evidence:** reproduced with
  `default: {production: "SENTINEL_DEFAULT_LEAK_5e8d"}` and an empty
  `.env.production`: `API_KEY ○ default yes (SENTINEL_DEFAULT_LEAK_5e8d)` in
  both the default and `--show-values` runs. Confidence high; reproduced: yes.
- **Fix:** mask the default like a value (print `****` for sensitive, or
  `(default set)` for all secrets unless `--show-values`); document `default:`
  as a non-secret placeholder and consider rejecting values that fail the
  secret's own format/pattern. Add a regression test.

### SW-03 — Unescaped values and keys reach GitHub workflow commands and the raw terminal

- **Severity:** Medium.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/main.rs:451-460` (`github-actions` output),
  `src/main.rs:479-497` (human output), `src/main.rs:522-547` (issue text).
- **Preconditions:** a value or key containing `\r`, `\n`, `%` or ESC/OSC bytes
  reaches `validate` or `list` output. Values are attacker-influenceable in the
  malicious-repository, compromised-provider and pasted-`.env` models.
- **Scenario:** a multiline value produces forged workflow commands
  (`::error title=INJECTED::FORGED ANNOTATION`, `::warning::…`), which GitHub
  renders as real annotations and can hide a failure or mislead a reviewer. A
  value containing ESC/OSC bytes is written raw to the terminal, enabling title
  changes, hyperlink spoofing and clipboard writes.
- **Impact:** integrity of CI signalling and of the developer's terminal
  display; a social-engineering aid that degrades trust in the tool's own
  security output.
- **Evidence:** reproduced; forged commands appeared on stdout and raw
  `\x1b]2;pwned\x07\x1b[31m` bytes appeared in human output. Confidence high;
  reproduced: yes.
- **Fix:** escape `%`, `\r` and `\n` in workflow-command messages and titles;
  strip or replace C0/C1 controls and ESC in every human-rendered value and
  key. Unit tests for both helpers and a CLI test asserting no extra `::` lines
  and no ESC bytes.

### SW-04 — `shell` provider exposes the secret in child-process argv

- **Severity:** Medium.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/providers/shell.rs:149-152`
  (`Command::new("sh").arg("-c").arg(command)`), rendering at `74-120`, quoting
  at `296`.
- **Preconditions:** a `shell` provider with `{{value}}` in `push_command` or
  `check_command` (the documented usage) on a multi-user host or a host with
  argv-capturing EDR/audit.
- **Scenario:** during `push`, any local user or process-accounting agent can
  read the rendered command, including the secret, for the command's lifetime
  (up to the 30 s timeout).
- **Impact:** local secret disclosure on shared runners, jump hosts and
  developer machines; secrets captured in process telemetry. Quoting prevents
  execution, not observation.
- **Evidence:** reproduced; `ps` showed
  `sh -c sleep 3; echo PUSHED '; touch /tmp/sw_pwned_marker; echo '` with the
  value visible, and the injection marker was not created. Confidence high;
  reproduced: yes.
- **Fix:** stop interpolating the value into the command string; pass it via an
  environment variable or stdin (`SECRETWEAVER_VALUE`), and document a
  `{{value_env}}`/stdin contract. At minimum, disclose the argv exposure in the
  provider reference. Add a probe test that asserts the sentinel is absent from
  argv.

### SW-05 — `github_actions` does not validate runtime key names (path traversal, query and fragment injection)

- **Severity:** Medium.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/providers/github_actions.rs:595-612` (`set`), `552-577`
  (`get`), `615-626` (`delete`), `215-219` (`effective_name` fallback),
  `639-666` (`validate_secret_name`, only called from `with_options` at
  `177-209`).
- **Preconditions:** `push --from <file>` where the source contains a key that
  is not in the schema, and the name is attacker-influenced (or a typo).
- **Scenario:** `../evil=value` produced `PUT /repos/owner/repo/actions/evil`
  with the admin `Bearer` token. `KEY?x=y` injected a query string;
  `KEY#frag` truncated the name, so the secret landed under a different name
  than reported. `..%2F..%2Foctocat%2Fother` stayed percent-encoded and was
  created under a literal encoded name.
- **Impact:** integrity and authorization scope: the secrets-admin token can be
  pointed at arbitrary same-origin REST paths with a PUT and a JSON body, and a
  successful write can be reported under the wrong name. Cross-origin token
  leakage is not possible; the `ApiOrigin` guard held.
- **Evidence:** reproduced against a local mock; the server log recorded the
  normalized paths and the bearer header. Confidence high; reproduced: yes.
- **Fix:** call `validate_secret_name` and `percent_encode_path_segment` inside
  `set`, `get` and `delete` for every key; reject keys absent from the schema by
  default (require an explicit opt-in). Add mock-server tests for `../evil`,
  `A?x`, `A#f`, `A%2F`, `A B`, `GITHUB_X` and empty names, asserting no request
  is made.

### SW-06 — `env_file` writes are non-atomic, symlink-following and 0644

- **Severity:** Medium.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/providers/env_file.rs:59-73` (`write_entries`,
  `fs::write`), `src/main.rs:842-885` (`pull` output path), `src/main.rs:329`
  (`init`).
- **Preconditions:** local `push`/`pull`/`init`; for symlink abuse, a repository
  that can plant a link and a user who runs `pull --output <link>`.
- **Scenario:** (1) `pull --output linked.env` with
  `linked.env -> victim.txt` overwrote the victim file with managed `.env`
  content. (2) New files are created `0644` under `umask 022`, readable by
  every local user. (3) `fs::write` truncates then writes, so an interruption
  or concurrent reader sees a partial file and a crash can lose every secret.
- **Impact:** local disclosure (0644), arbitrary-file overwrite via symlink, and
  data loss.
- **Evidence:** reproduced for all three: victim file overwritten through the
  symlink, `-rw-r--r--` on new files, same-file pull truncating and rewriting.
  Confidence high; reproduced: yes.
- **Fix:** write to a same-directory temp file with `create_new` and mode
  `0600`, `fsync`, then `rename`; refuse symlinks (or `O_NOFOLLOW` + explicit
  opt-in); preserve an existing file's mode; create new `.env` files `0600`.
  Add Unix tests for mode, symlink refusal and interrupted-write safety.

### SW-07 — `env_file` rewrite drops comments and persists duplicate keys

- **Severity:** Low.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/providers/env_file.rs:66-71` (rewrite from scratch),
  `345-371` (`set` updates only the first match), `277-293` (`format_line`).
- **Preconditions:** any `push`/`pull`/`set` against a hand-maintained `.env`.
- **Scenario:** `pull` replaced `# my hand-written comment` with
  `# Managed by SecretWeaver`; a file with two `API_KEY=` lines kept both and
  `pull` wrote the duplicate twice; `set` updates only the first occurrence,
  leaving a stale second value.
- **Impact:** loss of user comments and ordering; ambiguous effective value
  depending on the reader; confusing diffs. No direct disclosure.
- **Evidence:** reproduced. Confidence high; reproduced: yes.
- **Fix:** retain comments, blank lines and per-key ordering; update in place;
  reject or normalise duplicate keys at parse time and make `set` update all
  matches or fail loudly. Golden-file round-trip test.

### SW-08 — Release identity and artifact integrity are absent

- **Severity:** High — release gate blocker.
- **Affected:** the proposed v0.2.0.
- **Location:** `Cargo.toml:3` (`version = "0.1.0"`), `CHANGELOG.md`
  (`[Unreleased]`), `dist-workspace.toml:5` ("not exercised by CI"),
  `docs/engineering/distribution.md:72-77` (manual v0.1.0 checklist); no
  release workflow; no `v0.2.0` tag.
- **Preconditions:** none; this is the current state.
- **Scenario:** a user installs "v0.2.0" and cannot bind the artifact to a
  commit, verify a checksum or signature, or reproduce the build.
- **Impact:** supply-chain integrity: tampered or misidentified binaries, no
  verifiable provenance, no signed release. For a secrets-manager binary this
  is a material trust gap.
- **Evidence:** static, from the files above. Confidence high; reproduced: n/a.
- **Fix:** bump to `0.2.0`, add a dated changelog section, commit, create a
  signed annotated tag, and add a release workflow (or enable cargo-dist) that
  builds the target matrix, emits checksums, signs them and attaches them to the
  GitHub Release. Verify with `cargo dist plan` and a scratch-tag dry run.

### SW-09 — Merge controls are advisory; actions are pinned by mutable tags

- **Severity:** Medium.
- **Affected:** repository configuration, all releases.
- **Location:** `.github/workflows/ci.yml:67-74` and following
  (`actions/checkout@v7`, `dtolnay/rust-toolchain@stable`,
  `Swatinem/rust-cache@v2`), `.github/workflows/main-guard.yml:1-7`
  (advisory), `.githooks/pre-push` (opt-in via `core.hooksPath`),
  `scripts/branch-protection.json` (payload not applied), `fuzz.yml:9-14`
  (not a required check).
- **Preconditions:** none; this is the current state.
- **Scenario:** a contributor pushes directly to `main` from a clone without
  the hook; `main-guard` fails after the push and cannot block. A compromised
  mutable action tag can change code that runs with `contents: write` in the
  auto-commit jobs. No server-side required status checks exist.
- **Impact:** supply-chain and change-control weakness; the audit's "green
  checks" evidence cannot be enforced by the platform.
- **Evidence:** static; the plan-gated exception is documented in ADR-0011.
  Confidence high; reproduced: n/a.
- **Fix:** pin every action to a full commit SHA and lint for unpinned `uses:`;
  apply the branch-protection payload (or record a dated acceptance); make
  `build-and-test`, `audit`, `clippy`, `fmt`, `doc` and `msrv` required.

### SW-10 — Provider error text embeds upstream response bodies

- **Severity:** Low.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Location:** `src/providers/github_actions.rs:383-405`
  (`body.chars().take(200)`, `GitHub says: '{message}'`),
  `src/providers/vercel.rs:217-269`.
- **Preconditions:** a provider returns a non-2xx response whose body reflects
  request data or contains sensitive detail.
- **Scenario:** up to 200 characters of the upstream body are included in CLI
  error text and therefore in logs. If a provider ever reflects the submitted
  value or a token fragment, it would be republished. No such reflection was
  observed.
- **Impact:** potential secondary disclosure and terminal-injection surface;
  defence in depth.
- **Evidence:** static only; not reproduced. Confidence low-medium; reproduced:
  no.
- **Fix:** report the status and a stable error code by default; put the raw
  body behind `--verbose` and sanitize it with SW-03's display filter. Add a
  mock-server test with a sentinel in the body.

### SW-11 — Documentation and contract drift

- **Severity:** Low.
- **Affected:** 0.1.0 through `9f0edbe`.
- **Findings:**
  - `src/main.rs:43-45` defines `--ci` as "Non-interactive mode" and
    `src/main.rs:151-152` only logs it. There is no interactive prompting to
    disable, so the flag is a no-op, while `README.md:26`,
    `docs/user/reference/cli-reference.md:12` and
    `docs/user/how-to/ci-cd.md` present it as functional.
  - `SECURITY.md:161-166` says "the one informational advisory
    (RUSTSEC-2024-0449)"; `cargo audit` reports two (also RUSTSEC-2021-0137).
  - `README.md:47` says "A `Cargo.lock` is not checked in yet"; it is committed.
  - `src/main.rs:355` — `check --format github-actions` falls through to human
    prose and emits no annotations.
  - `docs/engineering/frd.md:71` (FR-SEC-1) says docs SHALL state the schema is
    safe to commit; `default:` accepts arbitrary values and `list` prints them,
    so the guarantee is weaker than stated.
- **Impact:** users rely on controls that do nothing; the posture is
  misdescribed; CI users get no annotations from `check`.
- **Evidence:** static, read and cross-checked. Confidence high; reproduced:
  n/a.
- **Fix:** implement `--ci` or remove it from code and docs; correct the
  advisory sentence; delete the stale Cargo.lock note; implement
  `check --format github-actions` or reject the combination; align FR-SEC-1
  with the `default:` reality.

---

## 7. Coverage matrix

Statuses: PASS = reviewed with no issue; FINDING = see ID; PARTIAL = reviewed
with gaps; NOT ASSESSED = no evidence, never a pass.

| Area | Status | Evidence |
|---|---|---|
| A. Repository and build integrity | PASS (local) | All commands exit 0; lockfile committed; 223 packages, 0 build scripts; audit clean with 2 acknowledged warnings; exceptions validated. Not GitHub Actions. |
| B. Schema parsing and validation correctness | PASS | Adversarial probes fail fast and safely; cycles rejected. Value echo is an output issue (SW-01), not a parser correctness issue. |
| C. Output and secret disclosure | FINDING | SW-01 (High), SW-02 (High), SW-03 (Medium). `diff` prints key names only; write-only masking is correct. |
| D. Providers | FINDING | SW-04, SW-05, SW-06, SW-07. Vercel design and write-only handling PASS by code review; AWS/Vault are stubs, not assessed. |
| E. Network and transport | PASS | rustls only; `ApiOrigin` scheme/host/port and base path; sealed box correct; 100-page bound; `Link` origin-checked; token only in `send_url`. SW-05 is same-origin path construction, not a transport break. |
| F. CI/CD, release and supply chain | FINDING | SW-08 (High gate), SW-09 (Medium). No release workflow; fuzz replay is blocking but not a required check. |
| G. Documentation, contracts and incident response | FINDING (Low) | SW-11; docs are otherwise candid; the incident-response drill is hermetic and documented. |

---

## 8. Release gate checklist (v0.2.0)

| # | Gate | Status |
|---|---|---|
| 1 | `cargo fmt --check` | PASS (local) |
| 2 | `cargo clippy --locked --all-targets -- -D warnings` | PASS (local) |
| 3 | `cargo test --locked` | PASS (local) |
| 4 | `cargo test --release --locked` | PASS (local) |
| 5 | `cargo build --release --locked` | PASS (local) |
| 6 | MSRV `cargo +1.89.0 check --locked` | PASS (local) |
| 7 | `cargo audit` and exception policy | PASS (2 acknowledged warnings) |
| 8 | Independent review recorded | PARTIAL (single pass; no separate reviewer) |
| 9 | SW-01 fixed with regression tests | FAIL |
| 10 | SW-02 fixed with regression tests | FAIL |
| 11 | SW-03 and SW-05 fixed or accepted | FAIL |
| 12 | SW-04 and SW-06 fixed or disclosed | FAIL |
| 13 | Version 0.2.0 and dated changelog | FAIL |
| 14 | Signed tag, artifacts and checksums | FAIL |
| 15 | Required status checks enforced | FAIL |
| 16 | Actions pinned to SHAs | FAIL |
| 17 | Fuzzing evidence for the RC | NOT ASSESSED |
| 18 | Live provider conformance for the RC | NOT ASSESSED |
| 19 | Platform matrix build | NOT ASSESSED |

**Gate result: FAIL.** Items 9–12 are security blockers; 13–16 are
release-integrity blockers.

---

## 9. Residual risks

| Risk | Likelihood | Impact | Owner | Review | Disclosure |
|---|---|---|---|---|---|
| Secret values in process memory; no zeroization | Medium | Medium | maintainer | permanent, documented | `security.md` states it |
| Local attacker reads argv (until SW-04 is fixed) | Medium | Medium | maintainer | next release | add to the `shell` provider reference |
| `default:`/`example:` may hold real values; schema is committed | Medium | Medium | user | ongoing | strengthen `why-schema-is-safe.md` |
| Provider API drift; N+1 reads and rate limits | Medium | Low | maintainer | each release | `providers.md` |
| `serde_yaml` deprecated, `unsafe-libyaml` unmaintained (RUSTSEC-2024-0449) | Medium | Low | maintainer | 2027-02-08 | `SECURITY.md`; add a `tracking` link |
| `sodiumoxide` unmaintained (RUSTSEC-2021-0137) | Low | Low | maintainer | 2027-05-15 | `SECURITY.md` prose fix |
| 223 transitive crates not source-reviewed; actions on mutable tags | Low-Medium | High | maintainer | continuous | `distribution.md`, `SECURITY.md` |
| No server-side required checks (plan-gated) | Medium | Medium | maintainer | before first production release (ADR-0011) | ADR / CONTRIBUTING |
| Fuzzing and live-provider evidence stale for the RC | Medium | Medium | maintainer | before tag | release notes |
| Live-looking `VERCEL_TOKEN` in an untracked `.env` | — | High if exposed | operator | rotate now | not a repository artifact |

Accepted risks must be recorded with owner and expiry. This audit does not
accept them on the maintainer's behalf.

---

## 10. Fix verification plan

| ID | Verification |
|---|---|
| SW-01 | CLI tests for human, JSON and `github-actions`: the sentinel is absent from stdout and stderr; the issue class is still reported. |
| SW-02 | `list` tests: a sensitive `default:` sentinel is absent with and without `--show-values`. |
| SW-03 | Unit tests for `escape_workflow_command` and `sanitize_display`; CLI test asserting exactly one annotation line and no ESC bytes. |
| SW-04 | Probe test that prints its own argv/environ and asserts the sentinel is absent; the existing injection test stays green. |
| SW-05 | Mock-server tests for `../evil`, `A?x`, `A#f`, `A%2F`, `A B`, `GITHUB_X` and empty names: no request, exit 1. |
| SW-06 | Unix tests: symlink target unchanged or refused; new file mode `0600`; overwrite preserves mode; interrupted write leaves the old file intact. |
| SW-07 | Golden round-trip preserving comments and order; duplicate-key behaviour pinned. |
| SW-08 | `cargo dist plan` in CI; scratch-tag dry run; checksum verification from a clean machine; `git tag -v`. |
| SW-09 | `gh api` read-back of required checks; a failing PR cannot merge; an action-pin lint. |
| SW-10 | A 4xx body containing a sentinel is not echoed at default verbosity. |
| SW-11 | Doc link checks; `--ci` implemented and tested or removed; `check --format github-actions` test. |

---

## 11. Tracking

| Finding | Priority | Issue |
|---|---|---|
| SW-01 | P0 | #102 |
| SW-02 | P0 | #103 |
| SW-03 | P1 | #104 |
| SW-04 | P1 | #105 |
| SW-05 | P1 | #106 |
| SW-06 | P1 | #107 |
| SW-07 | P2 | #108 |
| SW-08 | P0 | #73 (release), with #52 and #20 |
| SW-09 | P1 | #7 |
| SW-10 | P2 | #109 |
| SW-11 | P2 | #110 |

Findings that already had a tracking issue (SW-08, SW-09) were recorded as
comments on #73 and #7 instead of opening duplicates. Priority labels:
`priority:p0` (release blocker), `priority:p1` (fix or record a dated
acceptance), `priority:p2` (hardening/follow-up).

---

## 12. Attestation and limits

- No repository changes were made during the audit itself; build artifacts
  stayed under the ignored `target/`.
- No real credentials were used or transmitted. The only token-like string was
  the synthetic `ghp_FAKE_AUDIT_TOKEN`, sent only to local mocks.
- Limits: one AI auditor; static review plus synthetic reproduction; no
  separate human reviewer; no live provider calls; no fuzzing execution; no
  Windows run; no independent cryptographic review; no source audit of
  transitive dependencies. Findings marked "static" are reasoned from code, not
  reproduced.
