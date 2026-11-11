# Phase 2 "Environment Featured": evaluation and backlog plan

- **Status:** approved by the maintainer on 2026-11-11 (decisions in §4) and applied to GitHub the same day (§5.6). The new issues are #71 to #75. No source code has been changed.
- **Date:** 2026-11-11.
- **Proposal:** two shell scripts pasted by the maintainer, "Phase 2: Environment Featured" and its completion patch. The original message with both scripts is kept verbatim in [`proposals/phase-2-environment-featured.md`](proposals/phase-2-environment-featured.md).
- **Baseline:** `main` at `f83b282` (v0.1.0 released 2026-11-10, CI green on that commit).
- **Not verified by building:** the evaluation was written in a sandbox without a Rust toolchain and without access to crates.io. Every statement about what compiles or passes comes from reading the code. An offline build loop for the sandbox was added afterwards (`scripts/agent-sandbox.py`, [development.md](../docs/engineering/development.md#building-without-cratesio-agent-sandboxes)).

## 1. Summary

The proposal adds what Phase 2 still lacks on `main`: a Shell provider, a Vercel provider, multi-provider orchestration, provider inheritance between stages and a capability-aware provider contract. All of it can be tracked in Phase 2 with four rewritten issues and four new ones.

The scripts were written against the v0.1.0 code, not against today's `main`. Run as written, they overwrite at least nine existing files and remove work merged since v0.1.0 (§3.2). This plan therefore treats the proposal as the specification for Phase 2 and lands it on top of `main` (Option A in §4). Replacing the files literally (Option B) is costed in the appendix.

Two decisions were needed before the update: how the proposal supersedes existing work (D1), and where the seven Phase 2 issues it does not mention should go (D2). The maintainer chose Option A for D1 and the default for D2.

## 2. The proposal as specified

Transcribed from the two scripts pasted in the session: "Phase 2: Environment Featured" and its completion patch. The exact text is in [`proposals/phase-2-environment-featured.md`](proposals/phase-2-environment-featured.md); this section is a summary of it.

Headline scope: Shell provider, GitHub Actions provider, Vercel provider, stage inheritance, multi-provider orchestration, version 0.2.0. The scripts end with `cargo build` and `cargo test`.

| File | What the proposal specifies |
|---|---|
| `Cargo.toml` | Version 0.2.0. Pins include `rand 0.8`, `thiserror 1`, `colored 2`, `base64 0.22`, `reqwest 0.12` (rustls), `sodiumoxide 0.2`. Dev: `tempfile`, `assert_cmd`, `predicates`, `tokio-test` |
| `src/lib.rs` | Modules `schema`, `providers`, `engine`, `stage` |
| `src/schema/types.rs` | `StageConfig.providers` defaulted. `ProviderConfig` tagged by `type` with `rename_all = "snake_case"`. New fields `shell.name`, `shell.list_command`, `shell.exists_command`, `vercel.token_env_var`. New `display_name()` |
| `src/providers/traits.rs` | `ProviderCapabilities { can_read_values, can_list_keys, can_delete, supports_scoping }` and a required `capabilities()`. No `values_readable()` |
| `src/providers/shell.rs` (new) | Commands run through `sh -c` with `{{key}}` and `{{value}}`; only the value is single-quote-escaped. A failing `get` means not present. `delete` unsupported. `exists` uses `exists_command` (`true`, `1`, `yes`), else `get`. `list_keys` uses `list_command`. No timeout |
| `src/providers/github.rs` (new) | `GitHubProvider::new(repository, environment, token_env_var)`. `api.github.com` fixed. Repository or environment secrets, sealed-box encryption. `get` unsupported, `get_all` masked. Single-page list. No tests |
| `src/providers/vercel.rs` (new) | `VercelProvider::new(project_id, team_id, target, token_env_var)`. `VERCEL_TOKEN` by default. Targets default to production, preview, development. `/v10/projects/{id}/env`, health through `/v9/projects/{id}`. `set` deletes the existing variable, then creates it as `encrypted`. All capabilities true. No tests |
| `src/providers/mod.rs` | `create_provider(config)`. AWS and Vault answer "coming in Phase 2.1" |
| `src/providers/env_file.rs` | Simpler dotenv parser with `capabilities()` |
| `src/providers/conformance.rs` | `run_suite` returns a list of failures and is capability-gated |
| `src/stage/resolver.rs` | `inheritance_chain`, `effective_providers` (base first, child last, error if none), `effective_secrets` |
| `src/engine/orchestrator.rs` (new) | `Orchestrator`: `push_all`, `pull_first`, `get_all_merged` (later overrides earlier; write-only providers contribute masked keys), `list_all_keys`, `health_check_all`, `first_readable`, `first`, `provider_count`, `provider_names` |
| `src/main.rs` | Commands `init`, `check`, `validate`, `push`, `pull`, `list`, `generate`, `diff`, `info`. `build_orchestrator` skips unusable providers with a warning. `validate` reads the first readable provider; `push` writes to all; `pull` and `list` use the merged view; `diff` is missing/extra over all keys; `info` shows `display_name()` and `← parent` |
| `tests/cli/` | `shell_provider_tests.rs`: push and validate, list keys, missing required. `multi_provider_tests.rs`: inheritance, diff, `info` shows inheritance, `check` JSON output |

## 3. Evaluation

### 3.1 Proposal against `main`

| Proposal element | On `main` today | Issue |
|---|---|---|
| Shell provider | Not implemented; the factory returns `Unsupported` | #14, open |
| Vercel provider | Not implemented | #13, open |
| GitHub Actions provider | Shipped in PR #60, hardened in PR #62 | #8, open for one criterion |
| Multi-provider orchestration | The CLI uses only the first provider of a stage | #15, open |
| Stage inheritance of requirements | Shipped | #10, closed |
| Stage inheritance of providers | Not implemented; `providers` is required on every stage | none |
| `ProviderCapabilities` | Only `values_readable()` | none |
| New schema fields, `display_name()`, `info` shows the parent | Absent | none |
| Shell and multi-provider CLI tests | Absent | none |
| Version 0.2.0 | 0.1.0 | none |
| AWS and Vault deferred to "Phase 2.1" | Not implemented | #11, #12, in Phase 2 |
| Not in the proposal | n/a | #16, #18, #19–#23, in Phase 2 |

### 3.2 What running the scripts as written would do

The scripts target the v0.1.0 tree. They pin `rand 0.8`, `thiserror 1` and `colored 2`, which `main` left behind in the dependency bump (#56). They present libsodium as new, although `main` has linked it since PR #60. Their GitHub provider, resolver and dotenv parser are separate, simpler implementations that do not build on PRs #57, #58, #60 and #62.

They would not build or pass as written. These points should be confirmed against the script files once they are in the repository:

- `rename_all = "snake_case"` names the GitHub variant `git_hub_actions`. ADR-0003 records this pitfall. `type: github_actions` would stop parsing.
- The strict parser (ADR-0012, `src/schema/parser.rs`, not touched by the scripts) rejects `shell.name`, `shell.list_command`, `shell.exists_command` and `vercel.token_env_var` as unknown fields.
- Files the scripts leave alone use what they remove: `src/schema/dependency.rs` calls `resolve_inheritance`, and `src/engine/checker.rs` calls `values_readable()`.
- Existing tests need what the scripts drop: `tests/cli/completions_tests.rs` (the `completions` command), `tests/property/` (`proptest`), `tests/cli/github_actions_tests.rs` (the scoped dry-run plan).
- The two new test files are not registered in `tests/cli/main.rs`, so Cargo would not run them (ADR-0007).
- As I read it, `multi_provider_inheritance` expects validation to pass, while `validate` reads only the first readable provider, which lacks the child-only secret.

They would remove shipped behaviour:

- Shell completions (#25), the hardened dotenv parser (#17), `provider_options` in the factory and the GitHub provider (#9), inheritance-aware `list` and `diff` output (#10), the `security` module export.
- From the GitHub provider: pagination, the GitHub Enterprise base URL, per-secret scoping, the credential-free dry-run, the write-only `pull` refusal, and its mock-server tests. The proposal's provider has no tests.
- `rust-version` (the MSRV job), `publish = false` (ADR-0008) and the dependency bump.

The token-forwarding bug of #70 would not return, because the code path it guarded (following `Link` headers) is removed as well. Lists would stop at the first page instead.

PR #64 proposed reverting the GitHub provider wholesale. It was closed with the maintainer decision to fix forward instead.

### 3.3 Gaps in the proposal's new code

| Area | Gap | Existing criterion |
|---|---|---|
| Shell | The key is substituted into `sh -c` unescaped. No timeout | #14: injection-resistant substitution, timeout |
| Vercel | An update deletes the variable and then creates it, so a failed create loses it. The API offers `upsert=true` on create and `PATCH` on a variable | none |
| Vercel | The list endpoint returns encrypted values unless decryption is requested. The provider declares values readable and, as far as the script shows, does not request decryption. `validate` and `pull` would then work on ciphertext | none |
| Vercel | No request IDs in errors. No tests | #13: request IDs |
| GitHub | First page only, fixed `api.github.com`, no tests | #8 |
| Orchestration | One fixed policy (write all, read first). No conflict detection | #15: configurable write policy, conflict detection |

Vercel API facts come from the `vercel/sdk` repository, `docs/sdks/projects/README.md` (`filterProjectEnvs`, `createProjectEnv`, `getProjectEnv`, `editProjectEnv`).

### 3.4 Other findings

- **libsodium is not a new system dependency.** `Cargo.lock` has `sodiumoxide` 0.2.7 since PR #60. The `libsodium-sys` 0.2.7 build script compiles its bundled libsodium unless `SODIUM_LIB_DIR` or `SODIUM_USE_PKG_CONFIG` is set. No workflow installs libsodium or sets either variable. A `pkg-config libsodium` preflight would fail on machines where the build succeeds.
- **`development.md` is stale on prerequisites.** It lists OpenSSL headers as a Phase 2 requirement, although the HTTP stack is rustls, and it does not mention libsodium.
- **`sodiumoxide` is flagged unmaintained.** RUSTSEC-2021-0137 is informational and has no patched version. `security/audit-exceptions.toml` holds one record (RUSTSEC-2024-0449) and none for this advisory, although ADR-0016 requires informational advisories to be acknowledged there. I could not read the `audit` job log to confirm the warning text.
- **#8 is open on purpose.** PR #60 left one criterion: a live test against a real repository and environment.
- **#70 is open on purpose.** PR #62 fixed the token forwarding; the path-scoping limitation is the residual. Its status line still says the fix is "not yet on `main`".
- **The Arena GitHub app can only read issues.** Its installation has `issues: read`; contents and pull requests are writable, and so are milestones (the changes of §5.1 were applied with it). `roadmap.md`, `scripts/create-backlog.py` and #70 record the same limit for earlier sessions. Issue changes need the maintainer to run a script (§5.6).

## 4. Decisions

Both were decided by the maintainer on 2026-11-11: **D1 is Option A** ("proposal on top of main") and **D2 is the default**. The maintainer also chose to run the issue update as one script (§5.6) and to keep the proposal's two scripts in the repository.

### D1. How the proposal supersedes existing work

**Option A (chosen).** The proposal is the specification for Phase 2: scope, architecture, CLI semantics and tests. It is implemented on top of `main`. Where the two designs differ, the proposal's wins:

- `capabilities()` replaces `values_readable()`.
- The orchestrator replaces the first-provider CLI.
- The resolver gains the proposal's API and provider inheritance.
- The conformance suite becomes capability-gated.
- The Shell provider uses `{{key}}` and `{{value}}`.
- AWS and Vault move to Phase 2.1.

Behaviour the proposal does not mention stays. Under Option A the result differs from the scripts' text in these places:

1. Dependency versions, `rust-version` and `publish = false` stay as on `main`. `clap_complete`, `wiremock` and `proptest` stay.
2. `ProviderConfig` keeps explicit variant names (ADR-0003), so `github_actions` keeps parsing.
3. The GitHub provider is adapted, not replaced. The factory keeps `create_provider(config, secrets)`, which `provider_options` needs.
4. The hardened dotenv parser stays and gains `capabilities()`.
5. The CLI keeps `completions`, the credential-free dry-run, the write-only `pull` refusal and inheritance-aware output.
6. The `security` module stays exported.
7. The strict parser is extended for the new fields.
8. The new tests are registered in `tests/cli/main.rs`.
9. The safety criteria from §3.3 are kept for Shell and Vercel.

**Option B (not chosen).** The scripts' files replace the ones on `main`. The appendix lists what that adds to the backlog.

### D2. The seven open Phase 2 issues the proposal does not mention

They are #16 (diff expansion), #18 (`doctor`) and #19–#23 (npm wrapper, cargo-dist, Docker image, composite Action, release-plz).

**Default (chosen).** #16 and #18 move to Phase 2.1, because both build on the orchestrator. #19–#23 move to milestone 4, "Distribution & Ecosystem". v0.2.0 is released with the manual procedure, which `development.md` keeps as the documented fallback.

**Alternative (not chosen).** Keep some or all of them in Phase 2. v0.2.0 then waits for them.

## 5. Plan (Option A, D2 default)

### 5.1 Milestones

| Milestone | Change |
|---|---|
| 2, Phase 2 | Title becomes `Phase 2 — Environment Featured (v0.2.0)`. Description becomes: "Shell, Vercel and GitHub Actions providers; provider capabilities; stage inheritance for requirements and providers; multi-provider orchestration (push to all, pull first hit, merged list and diff). Scope: plans/phase-2-environment-featured.md." |
| New, Phase 2.1 | `Phase 2.1 — Cloud Providers & CLI follow-ups (v0.2.x)`. Description: "AWS Secrets Manager and HashiCorp Vault providers; orchestration policies; diff expansion; doctor." |
| 4, Distribution & Ecosystem | Description gains the npm wrapper, cargo-dist, Docker image, composite Action and release-plz |
| 1, 3, 5 | Unchanged |

### 5.2 Existing issues

| Issue | Now | Change |
|---|---|---|
| #8 GitHub Actions provider | Open, Phase 2 | Stays. Body rewritten: shipped in PR #60 and #62; what remains is `capabilities()`, behaviour under the orchestrator and the live test |
| #13 Vercel provider | Open, Phase 2 | Stays. Body rewritten to the proposal's design plus the criteria from §3.3 |
| #14 Shell provider | Open, Phase 2 | Stays. Body rewritten to the proposal's design. `{{key}}` and `{{value}}` replace `{key}`, `{value}` and `{file}`. Escaping and timeout are kept |
| #15 Multi-provider orchestration | Open, Phase 2 | Stays. Body rewritten to the `Orchestrator` API and the CLI semantics. The configurable write policy and conflict detection move to N5 |
| #11 AWS, #12 Vault | Open, Phase 2 | Move to Phase 2.1, as the proposal says. One line added to each body |
| #16 diff expansion, #18 `doctor` | Open, Phase 2 | Move to Phase 2.1 (D2) |
| #19, #20, #21, #22, #23 | Open, Phase 2 | Move to milestone 4 (D2) |
| #9, #10, #17, #24–#29 | Closed, Phase 2 | No change. #9, #10, #17, #24 and #25 become "must not regress" criteria in the issues above |
| #70 | Open, no milestone | Stays open. Optional: correct the status line to say the fix is on `main` since PR #62 |
| #7, #66, milestones 3 and 5 | n/a | Not touched |

### 5.3 New issues

| Ref | Title | Milestone | Labels |
|---|---|---|---|
| N1 | Provider capabilities: `ProviderCapabilities` and `capabilities()` replace `values_readable()` | Phase 2 | `kind:feature`, `area:providers` |
| N2 | Stage inheritance for providers: `effective_providers`, optional `providers` on child stages, `info` shows the parent | Phase 2 | `kind:feature`, `area:schema`, `area:engine` |
| N3 | Release v0.2.0 "Environment Featured" | Phase 2 | `kind:chore`, `area:distribution` |
| N4 | `sodiumoxide` is unmaintained (RUSTSEC-2021-0137): record the exception, decide on a replacement | Phase 2 | `kind:chore`, `area:security`, `dependencies` |
| N5 | Orchestration policies: configurable write policy and conflicting-value detection | Phase 2.1 | `kind:feature`, `area:providers` |

N4 is not from the proposal; it comes from §3.4. The maintainer kept it. N5 carries the two criteria removed from #15.

Created on 2026-11-11: N1 is #71, N2 is #72, N3 is #73, N4 is #74 and N5 is #75. The rest of this document keeps the references N1 to N5, because §5.4 is the text `scripts/phase2-backlog.py` wrote.

Coverage of the proposal:

| Proposal element | Tracked by |
|---|---|
| Shell provider, its schema fields, its three CLI tests | #14 |
| Vercel provider, `token_env_var` | #13 |
| GitHub Actions provider | #8 |
| `Orchestrator`, CLI rewire, four multi-provider CLI tests | #15 |
| `ProviderCapabilities`, capability-gated conformance suite | N1 |
| Resolver API, provider inheritance, `display_name()`, `info` shows the parent | N2 |
| Version 0.2.0, build and test green, build prerequisites | N3 |
| AWS and Vault in "Phase 2.1" | #11, #12 |

### 5.4 Issue text

This is the text the update writes. Each body follows the format of the existing backlog. `#N1` and `#N5` stand for the numbers of the new issues; `scripts/phase2-backlog.py` substitutes them once those issues exist.

**#8 GitHub Actions provider (environment/repository scopes)**

```markdown
## Scope
The provider shipped in PR #60 and was hardened in PR #62: repository and environment scopes, `provider_options` (`scope`, `key_name`), sealed-box encryption, `Link` pagination with the same-origin token guard (#70), GitHub Enterprise Server through `SW_GITHUB_API_URL`, and a credential-free `push --dry-run`. Phase 2 "Environment Featured" (plans/phase-2-environment-featured.md) finishes it: the provider adopts the capability contract, works under the orchestrator and is verified against a real repository.

## Docs
- docs/user/reference/providers.md
- docs/engineering/trd.md (§6A)

## Acceptance criteria
- [x] Push creates and updates secrets through the API, covered by mock-server tests; dry-run prints the plan (PR #60)
- [x] Write-only behaviour is documented; errors for 401/403/404/422 are actionable (PR #60)
- [ ] `capabilities()` implemented: values not readable, keys listable, delete and scoping supported. `values_readable()` is gone (see #N1)
- [ ] In a stage that also has an `env_file` provider, `push` writes to both, `pull` reads from `env_file` only, and `list` and `diff` show the GitHub keys masked (see #15)
- [ ] Existing behaviour and its tests are kept: scopes and `provider_options`, pagination and the origin guard, the Enterprise base URL, the credential-free dry-run
- [ ] Pushed once to a real repository secret and a real environment secret; the result is recorded here

**FRD**: FR-PRV-4, FR-PRV-1, FR-PRV-6
```

**#13 Vercel provider (project env variables)**

```markdown
## Scope
`vercel` provider as specified by the Phase 2 proposal (plans/phase-2-environment-featured.md): `VercelProvider::new(project_id, team_id, target, token_env_var)`. The token comes from the variable named by `token_env_var` (default `VERCEL_TOKEN`), never from the schema. `target` defaults to production, preview and development. The provider uses `/v10/projects/{id}/env` (with `teamId` when set) and checks health through `/v9/projects/{id}`. Variables are written as type `encrypted`. All four capabilities are declared.

New schema field: `token_env_var` on the `vercel` provider block.

## Docs
- docs/user/reference/providers.md
- docs/user/reference/schema-reference.md

## Acceptance criteria
- [ ] `push` creates and updates variables for the configured targets; `pull`, `list`, `diff` and `validate` work through the orchestrator
- [ ] Updating a variable never leaves it deleted: the API's upsert or edit call is used instead of delete-then-create
- [ ] A value is treated as readable only when the API returned it decrypted; anything else is masked, not format-checked and not written by `pull`
- [ ] `list` shows names only; errors include the Vercel request ID; 401/403/404 say what to fix
- [ ] Mock-HTTP tests cover create, update, delete, list, team scoping and an auth failure; the conformance suite passes
- [ ] `check` accepts `token_env_var` and still rejects unknown fields (ADR-0012)

**FRD**: FR-PRV-5, FR-PRV-1
```

**#14 Shell provider (escape hatch)**

```markdown
## Scope
`shell` provider as specified by the Phase 2 proposal (plans/phase-2-environment-featured.md): user-defined commands run through `sh -c`, with `{{key}}` and `{{value}}` placeholders. Fields: `name` (default `shell`), `push_command`, `pull_command`, `check_command`, `list_command`, `exists_command`. `get` runs `pull_command`. `set` runs `push_command`. `exists` runs `exists_command` (`true`, `1` or `yes` means present) and falls back to `get`. `list_keys` runs `list_command`. `delete` is unsupported.

This replaces the earlier `{key}`, `{value}` and `{file}` syntax. `{file}` is out of scope.

## Docs
- docs/user/reference/providers.md
- docs/user/reference/schema-reference.md
- docs/user/how-to/examples.md (Scenario C)

## Acceptance criteria
- [ ] Commands run with the placeholders substituted; stdout is captured
- [ ] Substitution cannot inject shell syntax through the value or the key (the proposal escapes only the value)
- [ ] Exit codes are defined and documented: a failing `pull_command` means "not present"; a failing `push_command` or `check_command` is an error that reports the exit code
- [ ] A command that hangs is stopped by a timeout and reported
- [ ] Secret values never appear in error output
- [ ] `check` accepts `name`, `list_command` and `exists_command` and still rejects unknown fields (ADR-0012)
- [ ] The proposal's CLI tests pass and are registered in `tests/cli/main.rs`: push and validate, list keys, missing required secret
- [ ] The conformance suite passes for the capabilities the provider declares

**FRD**: FR-PRV-5, FR-PRV-1
```

**#15 Multi-provider orchestration per stage**

```markdown
## Scope
Multi-provider orchestration as specified by the Phase 2 proposal (plans/phase-2-environment-featured.md). `engine::orchestrator::Orchestrator` drives every provider of a stage in schema order. `push_all` writes to all of them. `pull_first` returns the first readable hit. `get_all_merged` merges, with later providers overriding earlier ones and write-only providers contributing masked keys. It also offers `list_all_keys`, `health_check_all`, `first_readable`, `first`, `provider_count` and `provider_names`.

The CLI moves onto the orchestrator. `build_orchestrator` builds the stage's providers and skips one that cannot be used, with a warning. `push` writes to all providers. `pull` and `list` use the merged view. `diff` reports missing and extra keys over all providers. `validate` reads the first readable provider.

The earlier criteria "write policy configurable per provider block" and "conflicting-value detection" are not part of Phase 2. They move to #N5 in Phase 2.1.

## Docs
- docs/user/reference/schema-reference.md
- docs/user/reference/cli-reference.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] `Orchestrator` implemented, with unit tests for fan-out, first hit, override order and masked write-only keys
- [ ] Every stage command goes through it; a single-provider stage behaves as before and the existing CLI tests pass unchanged
- [ ] An unusable provider is skipped with a warning that names it; a stage with no usable provider is an error
- [ ] A provider that fails during `push` is reported by name and the command exits 1
- [ ] `push --dry-run` prints the plan per provider and needs no credentials; `pull` never reads from a write-only provider
- [ ] `completions` and inheritance-aware `validate`, `list` and `diff` keep working
- [ ] The proposal's CLI tests pass and are registered in `tests/cli/main.rs`: multi-provider inheritance, multi-provider diff, `info` shows inheritance, `check` JSON output
- [ ] Decided and documented: whether `validate` reads the first readable provider or the merged view (the proposal's inheritance test needs a child-only secret to validate)

**FRD**: FR-PRV-7
```

**N1 Provider capabilities**

```markdown
## Scope
Capability contract from the Phase 2 proposal (plans/phase-2-environment-featured.md): `ProviderCapabilities { can_read_values, can_list_keys, can_delete, supports_scoping }` and a required `capabilities()` on `SecretProvider`, replacing `values_readable()`. The shared conformance suite becomes capability-gated and returns its failures (`run_suite(...) -> Vec<String>`), so every provider can run the checks that apply to it.

## Docs
- docs/engineering/trd.md (§2, §6A)
- docs/user/reference/providers.md
- docs/engineering/decisions.md (new ADR, superseding the `values_readable` clause of ADR-0017)

## Acceptance criteria
- [ ] `ProviderCapabilities` and `capabilities()` in `src/providers/traits.rs`; `env_file` and `github_actions` implement it
- [ ] `values_readable()` is removed; `engine::checker` and the `pull` guard use capabilities instead
- [ ] Value checks are still skipped for providers that cannot return values
- [ ] The conformance suite is gated by capabilities; `env_file` passes every check, including the special-character round trip from #17
- [ ] No behaviour change for existing commands; existing tests pass

**FRD**: FR-PRV-1, FR-PRV-9 (new)
```

**N2 Stage inheritance for providers**

```markdown
## Scope
Provider inheritance from the Phase 2 proposal (plans/phase-2-environment-featured.md). `stage::resolver` gains `inheritance_chain`, `effective_providers` (the providers of the whole chain, base first and child last; an error if there are none) and `effective_secrets` (name and whether it is required). A stage with `inherits_from` may omit `providers`. `ProviderConfig` gains `display_name()`, and `info` shows it together with the parent stage (`staging ← base`).

## Docs
- docs/user/reference/schema-reference.md (stage inheritance)
- docs/engineering/trd.md

## Acceptance criteria
- [ ] The three resolver functions, with unit tests for chain order, provider order and the no-provider error
- [ ] `providers` is optional on a stage that inherits; a stage whose chain has no provider is an error that names the stage
- [ ] Requirement inheritance from #10 is unchanged: `tests/cli/inheritance_tests.rs` passes
- [ ] `info` prints each provider's `display_name()` and `← parent`
- [ ] Provider type names in YAML do not change (`github_actions`, ADR-0003)

**FRD**: FR-SCH-6, FR-SCH-7 (new)
```

**N3 Release v0.2.0 "Environment Featured"**

```markdown
## Scope
Release v0.2.0 once the other Phase 2 issues are closed: version bump, changelog, documentation status, tag and GitHub Release, following the manual procedure in docs/engineering/development.md.

## Docs
- CHANGELOG.md
- docs/engineering/development.md (requirements, release procedure)
- README.md, docs/engineering/roadmap.md, docs/user/reference/providers.md (status)

## Acceptance criteria
- [ ] Every other issue in the Phase 2 milestone is closed
- [ ] `Cargo.toml` is 0.2.0; `cargo build` and `cargo test` pass on CI for the release commit, with fmt, clippy, audit, MSRV, doc and the release profile green
- [ ] Build requirements are accurate: libsodium is compiled from the source bundled with `libsodium-sys` and needs a C toolchain; the OpenSSL notes are removed
- [ ] The provider status matrix, README and roadmap show Shell, Vercel and GitHub Actions as shipped
- [ ] `v0.2.0` is tagged on green `main` and published as a GitHub Release

**FRD**: FR-DIST-6
```

**N4 `sodiumoxide` is unmaintained (RUSTSEC-2021-0137)**

```markdown
## Scope
`sodiumoxide` provides the sealed-box encryption for the `github_actions` provider. RustSec lists it as unmaintained (RUSTSEC-2021-0137, informational, no patched version). ADR-0016 requires informational advisories to be acknowledged in `security/audit-exceptions.toml`, which has no record for it.

## Docs
- security/audit-exceptions.toml
- docs/engineering/decisions.md

## Acceptance criteria
- [ ] An `acknowledge` record with owner, rationale, expiry and this issue as tracking; `scripts/check_audit_exceptions.py` passes
- [ ] A recorded decision: keep `sodiumoxide` for v0.2.0, or move sealed-box encryption to a maintained crate
- [ ] If it is replaced, the mock-server test that decrypts the sealed box still passes and MSRV 1.89 holds

**FRD**: FR-DEV-3
```

**N5 Orchestration policies**

```markdown
## Scope
Follow-up to #15. Phase 2 ships one fixed policy: write to every provider, read the first hit. This issue carries the two criteria that were removed from #15: a write policy that can be configured per provider block, and detection of conflicting values between the providers of a stage.

## Docs
- docs/user/reference/schema-reference.md
- docs/engineering/trd.md

## Acceptance criteria
- [ ] The write policy is configurable per provider block; the default is the Phase 2 behaviour
- [ ] Conflicting values between readable providers are reported as an explicit error, without printing the values
- [ ] Both are documented

**FRD**: FR-PRV-7
```

**#11 and #12** get one appended line: "Moved to Phase 2.1: the Phase 2 proposal defers AWS Secrets Manager and Vault (plans/phase-2-environment-featured.md)."

### 5.5 Repository documents

One pull request from `arena/01b49a5e-secretsurfer`:

| File | Change |
|---|---|
| `docs/engineering/roadmap.md` | Status paragraph and date. Phase 2 row and a new Phase 2.1 row in the overview. M2 title, exit criteria and table. New M2.1 section. M4 table. Rows for N1–N5, numbered by the roadmap's rule (BF number = GitHub number minus one, as BF-062 is #63), so the numbers are filled in once the issues exist. Counts `M1 6 · M2 17 · M2.1 5 · M3 10 · M4 14 · M5 6 = 58`. BF-024 to BF-028 marked shipped |
| `docs/engineering/frd.md` | FR-PRV-5 phase becomes "2 (Vercel, Shell), 2.1 (AWS, Vault)". New FR-PRV-9 (capabilities) and FR-SCH-7 (provider inheritance). FR-PRV-7 reworded to the Phase 2 policy, phases 2 and 2.1, verified by test. FR-CLI-13 and FR-CLI-14 move to phase 2.1. FR-DIST-7 moves to phase 4 and loses "from v0.2.0" |
| `docs/engineering/development.md` | "From v0.2.0 onward" becomes "Once release-plz lands (#23)"; v0.2.0 follows the manual checklist |
| `docs/engineering/distribution.md` | cargo-dist is labelled M4 instead of M2/M4; the dry run is no longer tied to v0.2.0 |
| `docs/user/reference/providers.md`, `docs/user/reference/schema-reference.md` | AWS and Vault rows say Phase 2.1 |
| `docs/user/explanation/faq.md`, `docs/user/tutorials/getting-started.md` | One sentence each: the configurable write policy and the AWS provider are Phase 2.1 |
| `README.md` | Roadmap bullets for Phase 2 and Phase 2.1 |
| `scripts/phase2-backlog.py` | New: the idempotent update of §5.6 |
| `scripts/create-backlog.py` | Milestone 2 title constant; a note pointing to the new script |
| `CHANGELOG.md` | One line under `[Unreleased]`, `Changed` |
| `plans/phase-2-environment-featured.md` | This plan |

New M2 exit criteria: Shell, Vercel and GitHub Actions providers shipped and tested; stages inherit requirements and providers through `inherits_from`; multi-provider orchestration drives `push`, `pull`, `list`, `diff` and `validate`; every provider declares `capabilities()` and passes the capability-gated conformance suite; `provider_options` works; `cargo build` and `cargo test` green; v0.2.0 tagged and released.

`trd.md`, `decisions.md`, `cli-reference.md` and `examples.md` describe code, as do the provider sections of `providers.md` and `schema-reference.md`. They change with the implementation pull requests. This pull request only corrects the phase labels that the re-scope itself changes.

Left as they are, each with the issue that picks it up:

- `src/providers/mod.rs` still answers "Planned for Phase 2" for AWS and Vault. The proposal's factory message ("coming in Phase 2.1") lands with the provider work (#13, #14).
- The OpenSSL notes in `development.md`, `troubleshooting.md` and `trd.md` §8 go with N3.
- ADR-0011a says release-plz takes over "from v0.2.0", and the comment in `dist-workspace.toml` calls cargo-dist "Phase 2 release automation". Both go with #23 and #20.
- The bodies of #20 and #23 still mention the v0.2.0 dry run. They are moved, not rewritten.

### 5.6 How the update is applied

1. **Done.** `scripts/phase2-backlog.py` is idempotent, has `--dry-run`, uses `gh` and follows `scripts/create-backlog.py`. It creates the Phase 2.1 milestone, edits milestones 2 and 4, creates N1–N5, rewrites #8, #13, #14 and #15, moves #11, #12, #16 and #18–#23 and prints the numbers it created. It checks every precondition before the first write, never overwrites a body it does not recognise, stops at the first failed write and compares the result with this plan.
2. **Done, 2026-11-11.** The three milestone changes are applied (`--milestones-only`, run with the agent's token). Phase 2.1 is GitHub milestone 6. The script skips them from now on.
3. **Done, 2026-11-11.** The maintainer ran `python3 scripts/phase2-backlog.py`: 18 changes, issues #71 to #75 created. The issue changes needed this because of the permission limit in §3.4.
4. **Done, 2026-11-11, except the merge.** The agent read the result back from GitHub (the script's dry run reports nothing left to change and all checks passed), filled the new issue numbers into `roadmap.md`, ran the checks in §5.7 and opened the pull request under `docs/engineering/review-and-promotion.md`. The review is a disclosed self-review. Merging waits for the maintainer's authorization.

The script was tested against a stand-in for `gh` seeded with a snapshot of the live repository: a full run, a repeated run, a failure injected at each of the 21 writes followed by a resumed run, thirteen violated preconditions, a login without issue access, shifted issue numbers, CRLF bodies and pagination. The stand-in and these tests are scratch files and are not in the repository. Against GitHub itself, the agent executed the dry run and the `--milestones-only` run; the maintainer executed the issue writes.

### 5.7 Checks after the update

- Milestone 2 has 8 open issues (#8, #13, #14, #15, N1–N4) and 9 closed.
- Phase 2.1 has 5 open issues (#11, #12, #16, #18, N5).
- Milestone 4 has 14 open issues (#19–#23, #39–#47).
- Every row of the coverage table in §5.3 resolves to an open issue in the stated milestone.
- The bodies of #8, #13, #14 and #15 match §5.4.
- The counts in `roadmap.md` equal the GitHub milestone counts; the total is 58.

## 6. Suggested implementation order

1. N1, provider capabilities.
2. N2, provider inheritance.
3. #15, orchestrator and CLI.
4. #14 Shell and #13 Vercel, independent of each other.
5. #8, the remaining criteria and the live test.
6. N4, then N3, the release.

Each item is its own pull request. CI on the task branch is the reference for build and tests, as it was for the earlier pull requests. The sandbox can also build and test offline once a crates snapshot for the current `Cargo.lock` exists ([development.md](../docs/engineering/development.md#building-without-cratesio-agent-sandboxes)); that result is development evidence and does not replace CI.

## Appendix: Option B, literal replacement

If the scripts' files replace the ones on `main`, the backlog also needs:

- **#8 rewritten** as "replace the provider with the proposal's `GitHubProvider`". Per-secret scoping is dropped. #70 can be closed, because `Link` headers are no longer followed.
- **#9, #17 and #25 reopened** or replaced by new issues. The scripts' files do not contain `provider_options` consumption, the hardened dotenv parser or `completions`. #10 is affected in part, for inheritance-aware `list` and `diff` output.
- **New issues to make the scripts' output build and pass here:** the provider type name, the strict-parser field list, callers of removed functions, test registration, the dependency downgrade or a repeat of #56, MSRV and `publish = false`.
- **Superseding records** for ADR-0003, ADR-0008, ADR-0013 and ADR-0017, and reverted user documentation for the removed features.

In those areas v0.2.0 would do less than `main` does today.
