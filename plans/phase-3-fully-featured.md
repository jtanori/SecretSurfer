# Phase 3 "Fully Featured" and Phase 3.2: evaluation and backlog plan

- **Status:** evaluation complete; all four decisions (D3–D6) resolved by the maintainer on 2026-11-11 — D3 "keep both scanners", D5 "maintain current plus new additions". The milestone changes and the 16 issue changes were applied to GitHub the same day (milestones from the sandbox with `--milestones-only`, the issue part from the maintainer's machine); the repository documents were synced in the follow-up (§5.5). No Phase 3 code has been built.
- **Date:** 2026-11-11.
- **Proposal:** six documents pasted by the maintainer across two messages: "Phase 3 Plan: Fully Featured + Phase 3.1 Providers" in four parts and "Phase 3.2" in two parts. The original messages are kept verbatim in [`proposals/`](proposals/): [`phase-3-part-1-scanner-policy.md`](proposals/phase-3-part-1-scanner-policy.md), [`phase-3-part-2-audit-rotation-hooks.md`](proposals/phase-3-part-2-audit-rotation-hooks.md), [`phase-3-part-3-encryption-aws.md`](proposals/phase-3-part-3-encryption-aws.md), [`phase-3-part-4-vault-1password-gitlab.md`](proposals/phase-3-part-4-vault-1password-gitlab.md), [`phase-3.2-part-1-gcp-azure.md`](proposals/phase-3.2-part-1-gcp-azure.md), [`phase-3.2-part-2-netlify-kubernetes.md`](proposals/phase-3.2-part-2-netlify-kubernetes.md).
- **Baseline:** `main` at `8afc334` (PR #76 merged 2026-11-11; Phase 2 re-scoped and its backlog applied the same day).
- **Not verified by building:** the sandbox has no Rust toolchain and no crates.io access. Every statement about what compiles or passes comes from reading the code and the upstream API specifications it calls. The sources cited in §3.3 were fetched read-only from GitHub.

## 1. Summary

The six documents are a complete Phase 3 design: a leak scanner, a policy engine, rotation tracking, an append-only audit log with a tamper-evident hash chain, a pre-commit hook, two encryption strategies (git-crypt integration and schema splitting), and eight providers (AWS, Vault, 1Password, GitLab, GCP, Azure, Netlify, Kubernetes). They contain 42 shell heredocs that write whole files (7, 9, 11, 6, 4, 5 per part).

The documents cannot be run as written (§3.2): from part 4 on they implement a provider trait that no document defines, they replace the schema types with a different data model than parts 1–3 use, and the `Cargo.toml` replacements undo the dependency bump of #56. Six upstream API calls are wrong in ways that would fail on first use (§3.3).

The scope maps onto the roadmap only partially (§3.1): about half of M3 (Security & Compliance, #30–#37) is covered with naming conflicts, two issues are untouched, and two of them would regress because the proposal deletes the scanner they build on. Encryption is new scope with no issue, and six of the eight providers have no issue at all.

This plan follows the Phase 2 rule: the proposal is the specification and is implemented on top of `main` (Option A). Where it contradicts work that is already approved and shipped (the schema model, `provider_options`, ADR-0003, ADR-0012, the Phase 2 trait), the approved work stands and the proposal's code is adapted. Section 4 records the maintainer's decisions of 2026-11-11 (D3–D6, all resolved).

## 2. The proposal as specified

Transcribed from the six documents; the exact file bodies are in the stored originals.

**Headline scope.** "SecretWeaver v1.0" with 12 native providers plus a Shell escape hatch; commands `init`, `check`, `validate`, `push`, `pull`, `list`, `generate`, `diff`, `info`, `scan`, `policy`, `rotate`, `audit`, `hook`, `encrypt` (the document calls this 14, then lists 15 rows). Each part ends with `cargo build` and `cargo test` claims.

| Part | Files written (heredocs) | Delivers |
|---|---|---|
| 3.1 part 1 | `Cargo.toml`, `src/lib.rs`, `src/security/{mod,scanner,policy}.rs`, `src/main.rs`, `tests/cli/security_tests.rs` (7) | Leak scanner (10 regex patterns, known-value matching, `{{redact}}`), policy engine (`secretweaver.policy.yaml`: min_length, required_fields, provider_rules, rotation, naming), commands `scan`, `policy check\|init` |
| 3.1 part 2 | `src/lib.rs`, `src/audit/mod.rs`, `src/security/{mod,rotation}.rs`, `src/hooks/{mod,precommit}.rs`, `src/main.rs`, `tests/cli/audit_rotation_tests.rs`, `.gitignore` append (9) | JSONL audit log with SHA-256 hash chain at `.secretweaver/audit.log`; rotation state at `.secretweaver/rotation.json`; `rotate`, `audit list\|verify`, `hook install\|uninstall\|status` (bash shim in `.git/hooks/pre-commit`) |
| 3.1 part 3 | `Cargo.toml`, `src/lib.rs`, `src/encryption/{mod,git_crypt,split}.rs`, `src/schema/{parser,types}.rs`, `src/providers/{aws,mod}.rs`, `src/main.rs`, `tests/cli/encryption_tests.rs` (11) | `encrypt git-crypt-init\|git-crypt-status\|split\|status`; schema split into `secretweaver.yaml` + `secretweaver.private.yaml`; AWS provider (SSM + Secrets Manager, AWS SDK); `create_provider` becomes async |
| 3.1 part 4 | `src/providers/{vault,onepassword,gitlab,mod}.rs`, `src/schema/types.rs`, `tests/cli/provider_integration_tests.rs` (6) | Vault (KV v2, token/AppRole), 1Password Connect, GitLab CI variables; a rewritten `types.rs` |
| 3.2 part 1 | `src/providers/{gcp,azure,mod}.rs`, `src/schema/types.rs` (4) | GCP Secret Manager (access token or metadata server), Azure Key Vault (client-credentials) |
| 3.2 part 2 | `src/providers/{netlify,kubernetes,mod}.rs`, `src/schema/types.rs`, `tests/cli/phase32_provider_tests.rs` (5) | Netlify env vars, Kubernetes Secrets via `kubectl`; the document's "final state" tables |

**Design decisions stated in part 1:** the audit log is local-first; the policy file is separate from the schema; AI is a Cargo feature (`--features ai`, deferred to the documents' "Phase 3.3"); git-crypt and schema splitting are orthogonal; rotation is advisory; the hook is written in Rust and installs a small shell shim.

**Naming in the documents vs the roadmap.** The documents number their work "Phase 3.1" (AWS, Vault, 1Password, GitLab) and "Phase 3.2" (GCP, Azure, Netlify, Kubernetes), and name future phases "3.3" (AI), "4.x" and "5.0". The roadmap has no Phase 3.1/3.2: M2.1 already holds AWS (#11) and Vault (#12), M4 holds distribution (#19–#23), and M5 holds the AI exploration (#48). The roadmap numbering stands (§4, D6).

## 3. Evaluation

### 3.1 Proposal against the roadmap (M3 = #30–#37)

| M3 issue | What the documents deliver | Verdict |
|---|---|---|
| #30 Wire heuristic scanner into `validate --strict` | Nothing. `validate` is unchanged; the value-heuristics scanner on `main` (`SecurityScanner` in `src/security/scanner.rs`) is **replaced** by the file-leak scanner | Not implemented; the code it needs is deleted |
| #31 Rotation tracking | `rotate [--push-new] [--check-stale] [--max-age-days N]`, `.secretweaver/rotation.json` | Partial: no `rotate_every_days` in the schema (a flag instead); `save()` is `fs::write`, not atomic (criterion fails) |
| #32 Policies enforcement | `secretweaver.policy.yaml`, `policy check\|init`; min_length, required_fields, provider_rules, rotation, naming | Partial: the issue wants `.secretweaver/policies.yaml` with `min_score`, `forbidden_patterns`; no unknown-key rejection (ADR-0012) |
| #33 Pre-commit hook | `hook install\|uninstall\|status`, a shim that copies staged files to a temp dir and runs `scan` + `policy check` | Partial: no `scan --staged`, no pre-commit-framework snippet (both in the issue) |
| #34 Audit log | `.secretweaver/audit.log`, JSONL, keys never values, SHA-256 hash chain, `audit list\|verify` | Mostly: but always-on, while the issue says opt-in; no rotate/truncate guidance |
| #35 Schema-aware secret-scan CI job | — | Missing entirely |
| #36 `scan` standalone command | `scan [--path .] [--include-known] [--stage S]`, file findings, exit 1 on critical | Different feature: the issue wants per-secret provider scores; the exit behaviour contradicts its "exit 0 unless --strict" criterion |
| #37 Production safety rules pack | — | Missing (and the scanner it extends is removed) |

**Scope no issue tracks:** git-crypt integration, schema splitting, the audit hash chain, and six providers (1Password, GitLab, GCP, Azure, Netlify, Kubernetes). AWS and Vault (#11/#12, M2.1) arrive earlier than their milestone.

### 3.2 What running the scripts as written would do

They would not build. Three independent breaks:

1. **A provider trait that does not exist.** Parts 4 and 3.2 implement `push_secret`, `pull_secret`, `delete_secret`, `list_secrets`, `secret_exists`, a `supports_encryption` capability and `ProviderError::{Api, Connection, Authentication, Configuration}`. No document defines any of that. `main` and the approved Phase 2 trait use `get`/`get_all`/`set`/`delete`/`exists`/`list_keys`/`health_check` and `ProviderError::{Auth, NotFound, Unsupported, Validation, Io, Other}`. Part 3's `aws.rs` is written against the Phase 2 trait (it would still need the `capabilities()` work of #71); the other seven files are not written against any trait in the repository or the proposals.
2. **Two schema languages.** Part 3's `types.rs` evolves `main`'s model; part 4 replaces it with a smaller one (`project: String`, `SecretDef`, `inherits`, per-stage overrides). `main.rs`, `parser.rs` and `policy.rs` from parts 1–3 keep using `SecretDefinition`, `GenerateType`, `inherits_from` and would not compile against it. The part-4-onwards model also drops `provider_options` (#9, shipped) and the strict parser's shape (ADR-0012).
3. **`Cargo.toml` regressions.** The replacements pin `rand 0.8`, `thiserror 1`, `colored 2`, `base64 0.22` (undoing #56/#69) and drop `clap_complete`, `rust-version` and `publish = false` (killing the `completions` command of #25 and the MSRV job). They also add `sha2`, `hex`, `walkdir` and the three AWS SDK crates.

They would also remove shipped behaviour: the hardened dotenv parser, `provider_options`, the mocked GitHub Actions tests, and the strict parser's unknown-key checks.

### 3.3 Defects verified against upstream sources

Fetched read-only on 2026-11-11. These are wrong in the documents' code, whatever trait they are adapted to.

| Provider | Defect | Source |
|---|---|---|
| GCP | `pull` calls `GET /v1/projects/{p}/secrets/{k}:access?filter=versions/latest`. The route is `/v1/{name=projects/*/secrets/*/versions/*}:access` — the path must end `/versions/latest:access` — and there is no `filter` parameter on it (that is a list parameter). Every pull would 404. | [`google/cloud/secretmanager/v1/service.proto`](https://github.com/googleapis/googleapis/blob/master/google/cloud/secretmanager/v1/service.proto) (binding at line 158) |
| 1Password | Updates send `PATCH {"fields":[…]}`. `PATCH /v1/vaults/{v}/items/{i}` takes an RFC 6902 JSON Patch **array** (`[{op, path, value}]`); the body as written is rejected. `PUT` with the full item is the plain update. | [`docs/openapi/spec.yaml`](https://github.com/1Password/connect/blob/main/docs/openapi/spec.yaml), `PatchVaultItem` |
| Azure | Secret names must match `^[0-9a-zA-Z-]+$` — schema keys like `DATABASE_URL` can never be written. List-item `id`s end in `/{version}`, so the code's `rsplit('/')` extracts the version as the name. `GET /secrets` pages (25 per page, `nextLink`) and the code reads one page. | Key Vault data-plane [7.4 `secrets.json`](https://github.com/Azure/azure-rest-api-specs/tree/main/specification/keyvault/data-plane/Legacy/stable/7.4) |
| Netlify | Writes target `POST/PUT/DELETE /sites/{id}/env...`, which the official spec does not define; the documented write API is account-scoped (`/accounts/{account_id}/env`), and the provider has no `account_id` field at all. Only `GET /api/v1/sites/{site_id}/env` exists as used. | [`swagger.yml`](https://github.com/netlify/open-api/blob/master/swagger.yml) (2026-10-29) |
| git-crypt | `check_status` looks for `<repo>/.git-crypt`, which `init` does not create (the symmetric key lives in `<git-dir>/git-crypt/keys/default`; the root `.git-crypt/keys` appears with `add-gpg-user`). A normal init is reported "not initialized". And the `locked` probe tests for `"encrypted:"`, which also matches `not encrypted:` — the flag is wrong in both directions. | AGWA/git-crypt 0.8.0 `commands.cpp` (`get_internal_key_path`, `status` output at lines 1659/1675) |
| Kubernetes | `kubectl create secret --dry-run -o yaml | kubectl apply -f -` re-applies a **one-key** manifest; under apply's three-way merge the other keys of the Secret can be dropped. And `--from-literal={key}={value}` puts the secret value on the kubectl command line, visible in `ps` and `/proc` to every local user. | kubectl apply/create semantics |
| Rotation (all) | `RotationTracker::save` is `fs::write` (not the atomic replace #31 asks for); `stale_secrets` returns a `HashMap` iteration order. | the documents' own code |

### 3.4 Other findings

- **Two scanners, one name.** The documents' `Scanner` finds leaks in files (patterns, known values, hardcoded schema keys). `main`'s `SecurityScanner` scores *values* (weak patterns, examples, production safety). #30, #36 and #37 are written against the second one; the documents delete it. Both are worth having (D3).
- **Command names.** `rotate` vs #31's `rotation status|mark`; `policy check` vs #32's `policies check`; `secretweaver.policy.yaml` vs `.secretweaver/policies.yaml`; `hook install` vs #33's `scan --staged`; `scan` exit 1 on critical vs #36's exit 0 unless `--strict`. By the Phase 2 rule the proposal's names win and the issue texts are rewritten (D5) — but the hook *needs* `scan` to exit non-zero on findings to block a commit, so that rewrite is load-bearing.
- **Audit log is always on.** Every command logs to `.secretweaver/audit.log`; #34 says opt-in. The log contains keys, stages and actor names, never values (there is a test for that); the document's claim that it is "safe to commit or not" is a judgement call the plan leaves to #34.
- **Test files are not registered.** None of the parts updates `tests/cli/main.rs`, so Cargo would not run the new integration tests (ADR-0007). Some assertions are vacuous (`assert!(!out.status.success() || true)` in parts 4 and 3.2).
- **The documents' "final state" tables are marketing, not scope**: "SecretWeaver v1.0", 12 providers, "zero runtime dependencies beyond libsodium" (the binary needs none; libsodium is a build-time C library). The roadmap's versioning stands.

## 4. Decisions (maintainer, 2026-11-11)

The maintainer answered on 2026-11-11: D3 "keep both" (after the
explanation below); D4 "go with your recommendation"; D5 "maintain current
plus new additions"; D6 "yes". D5's reading was spelled out as a command
surface and confirmed.

**D3 — The two scanners: resolved — keep both.** Two different things are called "the scanner". The value/safety scanner on `main` (`SecurityScanner`) scores secret *values* of a stage (weak patterns like `password`/`example`, production-safety problems like `sk_live` in a dev key) and backs `validate --strict` (#30) and the rules pack (#37). The documents' leak scanner searches *files* for leaked secret strings (AWS/GitHub/Slack/Stripe/OpenAI/Google/JWT/PEM patterns, plus known values behind `--include-known`) and backs `scan` (#36), the hook (#33) and the CI job (#35). Keeping both means two small engines over one policy file and the known-value list; keeping only the leak scanner would have dropped the ADR-0011 value-quality checks and forced #30/#36/#37 to be dropped or rewritten; keeping only the value scanner would have dropped file-leak scanning entirely. The maintainer resolved D3 as "keep both" on 2026-11-11; the rewrites of #35/#36 in `scripts/phase3-backlog.py` reflect it.

**D4 — Schema model and provider trait: resolved — `main`'s stand.** The part-4-onwards `types.rs` and the `push_secret` trait are design notes, not code to paste. The providers are adapted to the current `SecretProvider` trait (plus `capabilities()` once #71 lands) and to the current schema model, keeping `provider_options`, the explicit `#[serde(rename)]` variant names of ADR-0003 and the strict parser of ADR-0012.

**D5 — Command and file names: resolved — "maintain current plus new additions".** The names the issues already specify stay; the proposal's capabilities are added to them, and its brand-new command groups (`audit`, `hook`, `encrypt`) come in with its names. Issue texts of #31–#36 are rewritten to this surface; acceptance criteria the proposal does not meet stay criteria (atomic save, `rotate_every_days`, unknown-key rejection, `min_score`, `forbidden_patterns`, the pre-commit snippet, exit-code contract). The resulting surface:

| Area | Kept (the issues' names) | Added (the proposal) |
|---|---|---|
| Rotation (#31) | `rotation status`, `rotation mark KEY` | `rotation check-stale`, `rotation push-new --max-age-days N`; `.secretweaver/rotation.json`; schema `rotate_every_days` stays a criterion |
| Policies (#32) | `.secretweaver/policies.yaml`, `policies check` | `policies init`; the min_length, required_fields, provider_rules, rotation and naming sections beside `min_score` and `forbidden_patterns` |
| Hook (#33) | `scan --staged`, the pre-commit snippet | `hook install`, `hook uninstall`, `hook status` (a shim running `scan --staged` + `policies check`); foreign-hook protection |
| Scan (#36) | `scan`; exit 0 unless `--strict` | `--path`, `--include-known`, `--stage`, the leak patterns; `--staged` exits 1 on critical (the hook contract) |
| Audit (#34) | opt-in, no values in the log | `audit list`, `audit verify`, the SHA-256 hash chain |
| New groups | — | `encrypt git-crypt-init`, `encrypt git-crypt-status`, `encrypt split`, `encrypt status` (N1, N2) |

**D6 — Placement: resolved — new milestone M3.2, encryption in M3.** #11 (AWS) and #12 (Vault) stay in M2.1 as the approved Phase 2 plan says; the documents' code for them becomes their implementation candidate. The six remaining providers go to the new milestone **`Phase 3.2 — Provider expansion (v0.3.x)`** (the mirror of the Phase 2.1 pattern). git-crypt integration and schema splitting become two new issues in M3 (Security & Compliance), and M3's exit criteria gain one line. The two milestone changes were applied to GitHub on 2026-11-11 with `scripts/phase3-backlog.py --milestones-only`.

## 5. Plan (the proposals above applied)

### 5.1 Milestones

| Milestone | Change |
|---|---|
| New, Phase 3.2 | `Phase 3.2 — Provider expansion (v0.3.x)`. Description: "1Password Connect, GitLab CI, GCP Secret Manager, Azure Key Vault, Netlify and Kubernetes Secrets providers, adapted to the provider trait. Scope: plans/phase-3-fully-featured.md." |
| 3, Security & Compliance | Description gains: "git-crypt integration and schema splitting; tamper-evident audit log." Roadmap exit criteria gain the same. |
| 1, 2, 2.1, 4, 5 | Unchanged |

### 5.2 Existing issues

| Issue | Change |
|---|---|
| #30 heuristic scanner in `validate --strict` | Unchanged (D3 keeps it on the value scanner) |
| #31 rotation | Rewritten: `rotation status\|mark` kept, `rotation check-stale\|push-new` added (D5); criteria keep `rotate_every_days`, atomic state writes, no values in the state file |
| #32 policies | Rewritten: `.secretweaver/policies.yaml` and `policies check` kept, `policies init` + the proposal's sections added (D5); criteria keep unknown-key rejection (ADR-0012), `min_score`, `forbidden_patterns`, `examples/` |
| #33 pre-commit hook | Rewritten: `scan --staged` and the snippet kept, `hook install\|uninstall\|status` added (D5); criteria keep staged-only scanning, the bypass documentation and foreign-hook protection |
| #34 audit log | Rewritten: opt-in switch kept; hash chain and `audit list\|verify` added (D5); criteria keep "no secrets in log (tested)" and rotate/truncate guidance |
| #35 CI secret-scan job | Rewritten: the job runs `secretweaver scan` (the leak engine; D3 = keep both); criteria keep the ".env with values fails" behaviour and false-positive tuning |
| #36 `scan` command | Rewritten: `scan` name and exit-0-unless-`--strict` kept; leak patterns and `--include-known`\|`--stage`\|`--staged` added (D5; `--staged` exits 1 on critical for the hook); per-secret provider scoring moves to #30 |
| #37 production safety rules | Unchanged |
| #11 AWS, #12 Vault | One line appended: the Phase 3 proposal contains an implementation candidate (§3.3 fixes needed) |

### 5.3 New issues

| Ref | Title | Milestone | Labels |
|---|---|---|---|
| N1 | git-crypt integration: `encrypt git-crypt-init`, managed `.gitattributes`, status | M3 | kind:feature, area:security |
| N2 | Schema splitting: `encrypt split`, `secretweaver.private.yaml`, transparent merge | M3 | kind:feature, area:security |
| N3 | 1Password Connect provider | M3.2 | kind:feature, area:providers |
| N4 | GitLab CI variables provider (project and group level) | M3.2 | kind:feature, area:providers |
| N5 | GCP Secret Manager provider | M3.2 | kind:feature, area:providers |
| N6 | Azure Key Vault provider | M3.2 | kind:feature, area:providers |
| N7 | Netlify environment variables provider | M3.2 | kind:feature, area:providers |
| N8 | Kubernetes Secrets provider (kubectl) | M3.2 | kind:feature, area:providers |

Created on 2026-11-11 as N1 #78 (BF-077), N2 #79 (BF-078), N3 #80 (BF-079), N4 #81 (BF-080), N5 #82 (BF-081), N6 #83 (BF-082), N7 #84 (BF-083), N8 #85 (BF-084).

### 5.4 Issue text (new issues)

The exact bodies the script writes for all 14 touched issues live in [`scripts/phase3-backlog.py`](../scripts/phase3-backlog.py) (single source; not duplicated here). The new-issue bodies:

**N1 git-crypt integration: `encrypt git-crypt-init`, managed `.gitattributes`, status**

```markdown
## Scope
Phase 3 core: configure git-crypt from SecretWeaver (`encrypt git-crypt-init`,
`encrypt git-crypt-status`, `encrypt status`). A marker-managed block in
`.gitattributes` covers `.env*`, `secrets/**`, `*.secret`,
`secretweaver.private.yaml` and excludes templates. git-crypt does the
encryption; we only configure and report it.

The Phase 3 proposal (plans/proposals/phase-3-part-3-encryption-aws.md) has an
implementation candidate with known fixes: initialization detection must use
the git-dir key path (`<git-dir>/git-crypt/keys`), not a root `.git-crypt`
directory; `status` must not read `git-crypt status`'s "not encrypted:" lines
as encrypted.

## Docs
- docs/engineering/security.md
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] `encrypt git-crypt-init` runs `git-crypt init` and writes a managed, idempotent `.gitattributes` block that preserves user content
- [ ] `encrypt git-crypt-status`/`status` report installed/initialized/locked correctly (unit-tested against the real output shape)
- [ ] Works with and without GPG collaborators (symmetric-only repos detected)
- [ ] Clear errors when git-crypt is missing, with install hints

**FRD**: FR-SEC-11
```

**N2 Schema splitting: `encrypt split`, `secretweaver.private.yaml`, transparent merge**

```markdown
## Scope
Phase 3 core: `encrypt split` moves `default` values and `example` fields out
of `secretweaver.yaml` into `secretweaver.private.yaml` (gitignored); the
parser merges the private half transparently on load; `encrypt status` reports
whether a split is active. No cryptography: the private file simply never
enters git.

Implementation candidate: plans/proposals/phase-3-part-3-encryption-aws.md
(`src/encryption/split.rs`). It must run on the current schema model
(`SecretDefinition`), not the rewritten types of the later parts.

## Docs
- docs/engineering/security.md
- docs/user/guides/schema.md

## Acceptance criteria
- [ ] Split is lossless: load() of split files equals the original schema
- [ ] Round-trip is idempotent; the private file is written with 0600 permissions
- [ ] Unknown fields in the private file are rejected (ADR-0012)
- [ ] Documented migration path for existing schemas

**FRD**: FR-SEC-12
```

**N3 1Password Connect provider**

```markdown
## Scope
Provider `one_password` (vault + Connect host + `token_env_var`, default
`OP_CONNECT_TOKEN`) against the 1Password Connect API.

Implementation candidate: plans/proposals/phase-3-part-4-vault-1password-gitlab.md.
Verified fix needed before it works: updates must use `PUT` with the full item
(or an RFC 6902 patch array) — the candidate's `PATCH {"fields":[…]}` body is
not accepted by the Connect API.

## Docs
- docs/user/guides/providers.md

## Acceptance criteria
- [ ] Implements the provider trait (`capabilities()` per #71) and passes the conformance suite
- [ ] CRUD tested against a mock Connect server (wiremock), including the update path
- [ ] Missing-token and 404 paths produce the standard error taxonomy
- [ ] `token_env_var` honoured; no token in logs

**FRD**: FR-PRV-5, FR-PRV-1
```

**N4 GitLab CI variables provider (project and group level)**

```markdown
## Scope
Provider `gitlab_ci` (base_url default `https://gitlab.com`, `project_id` or
`group_id`, `environment` scope, `token_env_var` default `GITLAB_TOKEN`)
against the GitLab CI/CD variables API.

Implementation candidate: plans/proposals/phase-3-part-4-vault-1password-gitlab.md.
Fixes needed: updates should use the documented PUT/POST on
`/variables/{key}` (the candidate's scope filter encoding is wrong), and
listing must paginate.

## Docs
- docs/user/guides/providers.md (CI examples)

## Acceptance criteria
- [ ] Project-level and group-level variables work; environment scoping configurable
- [ ] Conformance suite passes; CRUD tested against a mock GitLab API
- [ ] Exactly one of project_id/group_id required (clear error otherwise)
- [ ] `token_env_var` honoured; masked writes where the API supports it

**FRD**: FR-PRV-5, FR-PRV-1
```

**N5 GCP Secret Manager provider**

```markdown
## Scope
Provider `gcp` (project + `token_env_var` default `GCP_ACCESS_TOKEN`, with the
GCE/GKE metadata server as fallback) against the Secret Manager REST API.

Implementation candidate: plans/proposals/phase-3.2-part-1-gcp-azure.md.
Verified fix needed: access must call
`.../secrets/{key}/versions/latest:access` (the candidate calls
`.../secrets/{key}:access?filter=...`, which 404s), and secret ids must be
validated against the API's id rules.

## Docs
- docs/user/guides/providers.md

## Acceptance criteria
- [ ] Push creates the secret idempotently (409 tolerated) and adds versions; pull reads the latest version
- [ ] Pagination on list; delete removes the secret resource
- [ ] Conformance suite passes; CRUD tested against a mock Secret Manager API
- [ ] Metadata-server fallback documented; token never logged

**FRD**: FR-PRV-5, FR-PRV-1
```

**N6 Azure Key Vault provider**

```markdown
## Scope
Provider `azure_key_vault` (vault name + tenant/client ids +
`client_secret_env_var` default `AZURE_CLIENT_SECRET`, OAuth2
client-credentials, API version pinned) against Key Vault.

Implementation candidate: plans/proposals/phase-3.2-part-1-gcp-azure.md.
Verified fixes needed: secret names must match `^[0-9a-zA-Z-]+$` (schema keys
need a documented mapping or a validation error), list-item ids carry the
version segment (do not parse it as the name), and `GET /secrets` must follow
`nextLink` pagination.

## Docs
- docs/user/guides/providers.md

## Acceptance criteria
- [ ] Key-name mapping (e.g. `_` to `-` and back) documented and round-trip safe, or invalid names fail validation with a clear error
- [ ] Pagination; soft-delete behaviour documented (delete of an already-deleted name)
- [ ] Conformance suite passes; CRUD tested against a mock Key Vault API
- [ ] Client secret read from the env var only; token never logged

**FRD**: FR-PRV-5, FR-PRV-1
```

**N7 Netlify environment variables provider**

```markdown
## Scope
Provider `netlify` (site id + deploy context + `token_env_var` default
`NETLIFY_TOKEN`) against the Netlify env-vars API.

Implementation candidate: plans/proposals/phase-3.2-part-2-netlify-kubernetes.md.
Verified fix needed: writes must use the documented account-scoped API
(`/accounts/{account_id}/env`, which the provider must be configured for) or
document the legacy site endpoints it uses; the candidate writes to endpoints
the official spec does not define.

## Docs
- docs/user/guides/providers.md

## Acceptance criteria
- [ ] Context-scoped values (production/preview/development/deploy-preview/all) round-trip
- [ ] Conformance suite passes; CRUD tested against a mock Netlify API
- [ ] Account/site configuration validated at construction
- [ ] `token_env_var` honoured; token never logged

**FRD**: FR-PRV-5, FR-PRV-1
```

**N8 Kubernetes Secrets provider (kubectl)**

```markdown
## Scope
Provider `kubernetes` (namespace + Secret resource name + optional context)
that maps schema keys onto the data keys of one Secret via `kubectl`.

Implementation candidate: plans/proposals/phase-3.2-part-2-netlify-kubernetes.md.
Verified fixes needed: writes must not replace the whole Secret with a single
key (merge-patch the data map instead), and values must not travel on the
command line (`--from-literal` is visible in `ps`); pass them via stdin or a
temporary file with 0600 permissions.

## Docs
- docs/user/guides/providers.md

## Acceptance criteria
- [ ] Push of one key preserves the other data keys (tested)
- [ ] No secret value appears in any process argument (tested)
- [ ] Namespace/context configurable; missing kubectl gives a clear error
- [ ] Conformance suite passes; CRUD tested against a kubectl mock on PATH

**FRD**: FR-PRV-5, FR-PRV-1
```

### 5.5 Repository documents (when the update is applied)

- `docs/engineering/roadmap.md`: phase-overview row for 3.2; M3 exit criteria gain encryption and the tamper-evident log; M3 gains N1/N2 rows; new M3.2 section with N3–N8 rows; counts 58 → 66; backlog-state note.
- `docs/engineering/frd.md`: FR-SEC-11 (git-crypt), FR-SEC-12 (schema splitting).
- `CHANGELOG.md`: one note that the Phase 3/3.2 proposals were evaluated and their backlog update applied.
- The user docs change when the features land, with their issues.

### 5.6 How the update is applied

[`scripts/phase3-backlog.py`](../scripts/phase3-backlog.py) mirrors `phase2-backlog.py`: `--dry-run` shows the planned changes and doubles as the check afterwards, `--milestones-only` applies the milestone parts, and a plain run applies everything. The Arena agent's token can write milestones but only read issues, so the issue changes are run by the maintainer, as on 2026-11-11. Preconditions (issues open, titles unchanged, labels exist, bodies unchanged) are checked before the first write.

### 5.7 Checks after the update

- `python3 scripts/phase3-backlog.py --dry-run` reports nothing left to change.
- The roadmap rows sit in the milestones of their sections and the counts match GitHub.
- `scripts/phase2-backlog.py --dry-run` still passes (the two plans do not overlap).

## 6. Suggested implementation order

1. Phase 2 core first: #71 (`capabilities()`), #72 (provider inheritance), then #15/#14/#13/#8 as in the Phase 2 plan — the providers below sit on that trait.
2. M3 core: #32 (policies) → #30 (`validate --strict`) → #36 (`scan`) → #33 (hook) → #31 (rotation) → #34 (audit) → #35 (CI job) → #37 (rules pack).
3. Encryption: N2 (schema splitting, pure Rust) → N1 (git-crypt, external tool).
4. Providers: #11 and #12 from M2.1 (the proposal's code, with the §3.3 fixes), then N3–N8 one issue per pull request.
5. Release v0.2.0 (#73) before v0.3.0 work starts, so the Phase 2 re-scope ships.

## Appendix: the literal alternative (not proposed)

Running the heredocs as written (the Phase 2 "Option B"): the tree would not
build (§3.2), `Cargo.lock` would be rewritten around downgraded crates, and
shipped work of #9, #10, #17, #24, #25, #56 and PRs #57/#58/#60/#62 would be
lost or broken. Costed only to be refused: it is not a viable path for any
of the six parts.
