#!/usr/bin/env python3
"""Phase 2 "Environment Featured" backlog update for jtanori/SecretSurfer.

Applies the issue and milestone changes approved in
plans/phase-2-environment-featured.md (section 5):

  milestones  retitle milestone 2, create "Phase 2.1", extend milestone 4
  new issues  N1-N5: provider capabilities, provider inheritance, release
              v0.2.0, the sodiumoxide advisory, orchestration policies
  rewrites    the bodies of #8, #13, #14 and #15
  notes       one line appended to #11 and #12
  moves       #11 #12 #16 #18 -> Phase 2.1; #19-#23 -> milestone 4

Usage:
    python3 scripts/phase2-backlog.py --dry-run          # show what would change
    python3 scripts/phase2-backlog.py                    # apply
    python3 scripts/phase2-backlog.py --dry-run --show-bodies
    python3 scripts/phase2-backlog.py --milestones-only  # milestone changes only

Idempotent: the script reads the current state first and skips whatever is
already in place, so an interrupted run is simply repeated.

Guard rails:
  * Every precondition is checked before the first write: the touched issues
    exist, are open, carry the expected titles and sit in the expected
    milestone; the labels exist; milestone descriptions are the known ones.
    A failed precondition exits with code 2 and changes nothing.
  * A body is replaced only while it still equals the text this script was
    written against, or already equals the new text. The replaced text of #8,
    #13, #14 and #15 stays available in scripts/create-backlog.py and in
    GitHub's edit history.
  * The first failed write stops the run (exit code 1).
  * After the run the result is read back and compared with the plan (exit
    code 1 if a check fails). A dry run with nothing left to change performs
    the same comparison, so it doubles as a check of the finished update.

Requires Python 3.8+ and the GitHub CLI (`gh`), logged in as an account that
may write issues and milestones. The Arena agent's GitHub app may write
milestones but only read issues: it applied the milestone changes on
2026-11-11 with `--milestones-only`; the issue changes need an operator.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import time

REPO = "jtanori/SecretSurfer"
PLAN = "plans/phase-2-environment-featured.md"

# Seconds between writes. GitHub asks for at least one second between
# requests that create or change content.
PAUSE = 1.0

# The read-back after the writes is repeated this often, this many seconds
# apart, before a difference is reported: lists can lag a moment behind writes.
READBACK_ATTEMPTS = 3
READBACK_WAIT = 3.0

# ── Milestones ────────────────────────────────────────────────────────────
# Milestones 2 and 4 exist and are addressed by number. "Phase 2.1" is created
# by this script and found by its title; PHASE21 stands for it until then.
PHASE2 = 2
DISTRIBUTION = 4
PHASE21 = "Phase 2.1"

M2_TITLE_OLD = "Phase 2 — Environments & Providers (v0.2.0)"
M2_TITLE = "Phase 2 — Environment Featured (v0.2.0)"
M2_DESC_OLD = (
    "GitHub Actions/AWS/Vault/Vercel/Shell providers, stage inheritance in CLI, "
    ".env hardening, npm/cargo-dist/Docker/GHA distribution."
)
M2_DESC = (
    "Shell, Vercel and GitHub Actions providers; provider capabilities; stage "
    "inheritance for requirements and providers; multi-provider orchestration "
    "(push to all, pull first hit, merged list and diff). "
    "Scope: plans/phase-2-environment-featured.md."
)

M21_TITLE = "Phase 2.1 — Cloud Providers & CLI follow-ups (v0.2.x)"
M21_DESC = (
    "AWS Secrets Manager and HashiCorp Vault providers; orchestration policies; "
    "diff expansion; doctor."
)

M4_TITLE = "Distribution & Ecosystem (v1.0.0 candidate)"
M4_DESC_OLD = (
    "mdBook site on Pages, Scoop/winget/Homebrew, GitLab/Bitbucket examples, "
    "Scorecard, Codecov."
)
M4_DESC = (
    "mdBook site on Pages, Scoop/winget/Homebrew, GitLab/Bitbucket examples, "
    "Scorecard, Codecov; npm wrapper, cargo-dist, Docker image, composite GitHub "
    "Action, release-plz."
)

# Issue counts per milestone once everything is applied (plan section 5.7).
EXPECTED_COUNTS = {
    PHASE2: (8, 9),
    PHASE21: (5, 0),
    DISTRIBUTION: (14, 0),
}

# ── Issue text (identical to plan section 5.4) ────────────────────────────
# `#N1` ... `#N5` stand for the numbers of the new issues and are substituted
# once those issues exist.

BODY_8 = """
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
"""

BODY_13 = """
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
"""

BODY_14 = """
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
"""

BODY_15 = """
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
"""

BODY_N1 = """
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
"""

BODY_N2 = """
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
"""

BODY_N3 = """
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
"""

BODY_N4 = """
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
"""

BODY_N5 = """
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
"""

MOVED_NOTE = (
    "Moved to Phase 2.1: the Phase 2 proposal defers AWS Secrets Manager and "
    "Vault (plans/phase-2-environment-featured.md)."
)

# ── What changes ──────────────────────────────────────────────────────────

# (reference, title, labels, milestone, body), created in this order.
NEW_ISSUES = [
    (
        "N1",
        "Provider capabilities: `ProviderCapabilities` and `capabilities()` replace `values_readable()`",
        ["kind:feature", "area:providers"],
        PHASE2,
        BODY_N1,
    ),
    (
        "N2",
        "Stage inheritance for providers: `effective_providers`, optional `providers` on child stages, `info` shows the parent",
        ["kind:feature", "area:schema", "area:engine"],
        PHASE2,
        BODY_N2,
    ),
    (
        "N3",
        'Release v0.2.0 "Environment Featured"',
        ["kind:chore", "area:distribution"],
        PHASE2,
        BODY_N3,
    ),
    (
        "N4",
        "`sodiumoxide` is unmaintained (RUSTSEC-2021-0137): record the exception, decide on a replacement",
        ["kind:chore", "area:security", "dependencies"],
        PHASE2,
        BODY_N4,
    ),
    (
        "N5",
        "Orchestration policies: configurable write policy and conflicting-value detection",
        ["kind:feature", "area:providers"],
        PHASE21,
        BODY_N5,
    ),
]

# Existing issues this script touches, with the titles they must carry.
TOUCHED = {
    8: "GitHub Actions provider (environment/repository scopes)",
    11: "AWS Secrets Manager provider",
    12: "HashiCorp Vault provider (token, AppRole, Kubernetes auth)",
    13: "Vercel provider (project env variables)",
    14: "Shell provider (escape hatch)",
    15: "Multi-provider orchestration per stage",
    16: "Diff expansion: created/updated/unchanged",
    18: "`secretweaver doctor` — environment diagnostics",
    19: "npm wrapper package @secretweaver/cli",
    20: "cargo-dist: plan, artifacts, installers",
    21: "Docker image (distroless, GHCR)",
    22: "Composite GitHub Action for PR validation",
    23: "release-plz: automated release PRs",
}

# issue -> (SHA-256 of the body this script replaces, new body). The hash is
# taken over normalize(body) as read on 2026-11-11; that text is the one in
# scripts/create-backlog.py.
REWRITES = {
    8: ("ff61de0e6e7150959964eec8ca8a57c79a2c9fe8ec4987b8b1507673e1b4afb4", BODY_8),
    13: ("3878ce8d782896773f0a86afd8326591becd4fd83d9f582fb9a4a7c2efa54ada", BODY_13),
    14: ("ac7b17e05587a5c9cacc59ad4180e3d91217e08c18231e53ad9430e87a7812ca", BODY_14),
    15: ("988e953e618ca5ee9f0077ae735a8e14ca43cb58b45de0105c67113c06c3054a", BODY_15),
}

# Issues that get MOVED_NOTE appended.
NOTED = (11, 12)

# issue -> target milestone. All of them sit in PHASE2 before the update.
MOVES = {
    11: PHASE21,
    12: PHASE21,
    16: PHASE21,
    18: PHASE21,
    19: DISTRIBUTION,
    20: DISTRIBUTION,
    21: DISTRIBUTION,
    22: DISTRIBUTION,
    23: DISTRIBUTION,
}

REF_TOKEN = re.compile(r"#(N[1-5])\b")


# ── GitHub access ─────────────────────────────────────────────────────────


class GhError(RuntimeError):
    """A failed `gh api` call."""

    def __init__(self, method: str, path: str, stderr: str, stdout: str) -> None:
        self.method = method
        self.path = path
        self.stderr = (stderr or "").strip()
        self.stdout = (stdout or "").strip()
        match = re.search(r"HTTP (\d{3})", self.stderr)
        self.status = int(match.group(1)) if match else None
        super().__init__(f"{method} {path} failed: {self.stderr or self.stdout}")

    def explain(self) -> str:
        lines = [f"  request : {self.method} {self.path}"]
        if self.stderr:
            lines.append(f"  gh said : {self.stderr}")
        if self.stdout:
            lines.append(f"  response: {self.stdout[:600]}")
        if self.status in (401, 403):
            lines.append(
                f"  This login may not write issues or milestones in {REPO}. Run the script\n"
                "  with an account that can (check `gh auth status`), then repeat it:\n"
                "  completed steps are skipped."
            )
        return "\n".join(lines)


def json_documents(text: str) -> list:
    """Parse back-to-back JSON documents (`gh api --paginate` prints one per page)."""
    decoder = json.JSONDecoder()
    documents, position = [], 0
    while True:
        while position < len(text) and text[position].isspace():
            position += 1
        if position >= len(text):
            return documents
        document, position = decoder.raw_decode(text, position)
        documents.append(document)


def gh_api(method: str, path: str, payload: dict | None = None, paginate: bool = False) -> list:
    """Run `gh api` and return the JSON documents it printed."""
    command = ["gh", "api", "--method", method, path]
    if paginate:
        command.append("--paginate")
    data = None
    if payload is not None:
        command += ["--input", "-"]
        data = json.dumps(payload)
    try:
        result = subprocess.run(command, input=data, capture_output=True, encoding="utf-8")
    except FileNotFoundError:
        sys.exit("error: the GitHub CLI (`gh`) is not on PATH - see https://cli.github.com")
    if result.returncode != 0:
        raise GhError(method, path, result.stderr, result.stdout)
    return json_documents(result.stdout)


def get_one(path: str) -> dict:
    return gh_api("GET", path)[0]


def get_list(path: str) -> list:
    merged = []
    for page in gh_api("GET", path, paginate=True):
        merged.extend(page)
    return merged


class State:
    """Milestones, issues (pull requests excluded) and labels as they are now."""

    def __init__(self) -> None:
        base = f"repos/{REPO}"
        self.milestones = get_list(f"{base}/milestones?state=all&per_page=100")
        everything = get_list(f"{base}/issues?state=all&per_page=100")
        self.issues = [item for item in everything if "pull_request" not in item]
        self.pull_requests = {item["number"] for item in everything if "pull_request" in item}
        self.labels = {label["name"] for label in get_list(f"{base}/labels?per_page=100")}
        self.by_number = {issue["number"]: issue for issue in self.issues}

    def milestone(self, number: int) -> dict | None:
        for milestone in self.milestones:
            if milestone["number"] == number:
                return milestone
        return None

    def phase21(self) -> int | None:
        """Number of the Phase 2.1 milestone, if it exists."""
        found = [m for m in self.milestones if m["title"] == M21_TITLE]
        return found[0]["number"] if len(found) == 1 else None

    def titled(self, title: str) -> list:
        return [issue for issue in self.issues if issue["title"] == title]

    def new_issue_numbers(self) -> dict:
        """{reference: number} of the new issues that exist (None if not)."""
        refs = {}
        for ref, title, _labels, _target, _body in NEW_ISSUES:
            found = self.titled(title)
            refs[ref] = found[0]["number"] if len(found) == 1 else None
        return refs

    def counts(self, milestone_number: int) -> tuple:
        members = [issue for issue in self.issues if milestone_of(issue) == milestone_number]
        is_open = len([issue for issue in members if issue["state"] == "open"])
        return is_open, len(members) - is_open


def milestone_of(issue: dict) -> int | None:
    return issue["milestone"]["number"] if issue.get("milestone") else None


def number_of(target, p21: int | None) -> int | None:
    """Milestone number of a target; None while Phase 2.1 does not exist."""
    return p21 if target == PHASE21 else target


def name_of(target, p21: int | None) -> str:
    if target == PHASE21:
        return "Phase 2.1" if p21 is None else f"Phase 2.1 (milestone {p21})"
    return f"milestone {target}"


def normalize(text: str | None) -> str:
    """Body text for comparison: unified newlines, no trailing blanks."""
    lines = (text or "").replace("\r\n", "\n").replace("\r", "\n").strip().split("\n")
    return "\n".join(line.rstrip() for line in lines)


def sha256(text: str | None) -> str:
    return hashlib.sha256(normalize(text).encode("utf-8")).hexdigest()


def resolve(body: str, refs: dict) -> str:
    """Replace `#N1`-style tokens by the numbers of the new issues that exist."""

    def substitute(match):
        number = refs.get(match.group(1))
        return f"#{number}" if number else match.group(0)

    return REF_TOKEN.sub(substitute, body.strip())


def with_note(body: str | None) -> str:
    return (body or "").rstrip() + "\n\n" + MOVED_NOTE


# ── Preconditions ─────────────────────────────────────────────────────────


def preflight(state: State, milestones_only: bool) -> list:
    """Return every reason not to start. An empty list means: go."""
    problems = []

    known = {
        PHASE2: ((M2_TITLE_OLD, M2_TITLE), (M2_DESC_OLD, M2_DESC)),
        DISTRIBUTION: ((M4_TITLE,), (M4_DESC_OLD, M4_DESC)),
    }
    for number, (titles, descriptions) in known.items():
        milestone = state.milestone(number)
        if milestone is None:
            problems.append(f"milestone {number} does not exist")
            continue
        if milestone["title"] not in titles:
            problems.append(f"milestone {number} has an unexpected title: {milestone['title']!r}")
        if (milestone["description"] or "") not in descriptions:
            problems.append(
                f"milestone {number} has a description this script does not know; it would be "
                f"overwritten: {milestone['description']!r}"
            )
    if len([m for m in state.milestones if m["title"] == M21_TITLE]) > 1:
        problems.append(f"more than one milestone is titled {M21_TITLE!r}")

    if milestones_only:
        return problems

    wanted = {label for _ref, _title, labels, _target, _body in NEW_ISSUES for label in labels}
    for label in sorted(wanted - state.labels):
        problems.append(f"label {label!r} does not exist")

    for ref, title, _labels, _target, _body in NEW_ISSUES:
        found = state.titled(title)
        if len(found) > 1:
            numbers = ", ".join(f"#{issue['number']}" for issue in found)
            problems.append(f"{ref}: more than one issue carries its title ({numbers})")

    refs = state.new_issue_numbers()
    p21 = state.phase21()

    for number in sorted(TOUCHED):
        issue = state.by_number.get(number)
        if issue is None:
            kind = "a pull request" if number in state.pull_requests else "missing"
            problems.append(f"#{number} is {kind}")
            continue
        if issue["title"] != TOUCHED[number]:
            problems.append(
                f"#{number} has an unexpected title: {issue['title']!r} "
                f"(expected {TOUCHED[number]!r})"
            )
        if issue["state"] != "open":
            problems.append(f"#{number} is {issue['state']}, expected open")

        if number in REWRITES:
            replaced_sha, new_body = REWRITES[number]
            current = normalize(issue.get("body"))
            if sha256(current) != replaced_sha and current != normalize(resolve(new_body, refs)):
                problems.append(
                    f"#{number}: the body is neither the text this script replaces nor the text "
                    "it writes; refusing to overwrite it"
                )

        # An issue is where it started (Phase 2) or, after a run, where it belongs.
        allowed = {PHASE2}
        target = number_of(MOVES.get(number, PHASE2), p21)
        if target is not None:
            allowed.add(target)
        if milestone_of(issue) not in allowed:
            expected = " or ".join(str(n) for n in sorted(allowed))
            problems.append(f"#{number} is in milestone {milestone_of(issue)}, expected {expected}")

    return problems


# ── Applying ──────────────────────────────────────────────────────────────


class Writer:
    """Performs the writes, or only announces them in a dry run."""

    def __init__(self, dry_run: bool) -> None:
        self.dry_run = dry_run
        self.changes = 0

    def skip(self, what: str) -> None:
        print(f"[skip]    {what}")

    def write(self, method: str, path: str, payload: dict, what: str) -> dict | None:
        """Returns GitHub's answer; None in a dry run. Stops the run on failure."""
        self.changes += 1
        if self.dry_run:
            print(f"[dry-run] {what}")
            return None
        try:
            documents = gh_api(method, path, payload)
        except GhError as error:
            print(f"[FAILED]  {what}")
            print(error.explain())
            print("\nStopped at the first failed write. Nothing after it was attempted.")
            sys.exit(1)
        print(f"[done]    {what}")
        time.sleep(PAUSE)
        return documents[0] if documents else None


def show_body(body: str) -> None:
    print("          " + "-" * 60)
    for line in body.split("\n"):
        print("          | " + line)
    print("          " + "-" * 60)


def apply_milestones(state: State, writer: Writer) -> int | None:
    """Returns the number of the Phase 2.1 milestone (None in a dry run that would create it)."""
    base = f"repos/{REPO}/milestones"

    m2 = state.milestone(PHASE2)
    if m2["title"] == M2_TITLE and (m2["description"] or "") == M2_DESC:
        writer.skip(f"milestone {PHASE2} is already titled {M2_TITLE!r}")
    else:
        writer.write(
            "PATCH",
            f"{base}/{PHASE2}",
            {"title": M2_TITLE, "description": M2_DESC},
            f"milestone {PHASE2}: retitle to {M2_TITLE!r} and rewrite the description",
        )

    p21 = state.phase21()
    if p21 is not None:
        writer.skip(f"milestone {M21_TITLE!r} exists (number {p21})")
    else:
        created = writer.write(
            "POST",
            base,
            {"title": M21_TITLE, "description": M21_DESC, "state": "open"},
            f"create milestone {M21_TITLE!r}",
        )
        if created is not None:
            p21 = created["number"]

    m4 = state.milestone(DISTRIBUTION)
    if (m4["description"] or "") == M4_DESC:
        writer.skip(f"milestone {DISTRIBUTION} description already lists the distribution issues")
    else:
        writer.write(
            "PATCH",
            f"{base}/{DISTRIBUTION}",
            {"description": M4_DESC},
            f"milestone {DISTRIBUTION}: add the distribution issues to the description",
        )
    return p21


def apply_new_issues(state: State, writer: Writer, p21: int | None, show_bodies: bool) -> dict:
    """Creates the missing new issues. Returns {reference: number or None}."""
    refs = state.new_issue_numbers()
    for ref, title, labels, target, body in NEW_ISSUES:
        if refs[ref] is not None:
            writer.skip(f"{ref} exists as #{refs[ref]}: {title}")
            continue
        payload = {
            "title": title,
            "body": resolve(body, refs),
            "labels": labels,
            "milestone": number_of(target, p21),
        }
        if not writer.dry_run:
            ensure_complete(ref, payload)
        created = writer.write(
            "POST",
            f"repos/{REPO}/issues",
            payload,
            f"create {ref} in {name_of(target, p21)}: {title}",
        )
        if show_bodies:
            show_body(payload["body"])
        if created is not None:
            refs[ref] = created["number"]
            print(f"          {ref} = #{created['number']}")
    return refs


def apply_existing_issues(
    state: State, writer: Writer, p21: int | None, refs: dict, show_bodies: bool
) -> None:
    """One PATCH per issue that still differs from the plan."""
    for number in sorted(TOUCHED):
        issue = state.by_number[number]
        payload, parts = {}, []

        if number in REWRITES:
            new_body = resolve(REWRITES[number][1], refs)
            if normalize(issue.get("body")) != normalize(new_body):
                payload["body"] = new_body
                parts.append("rewrite the body")

        if number in NOTED and MOVED_NOTE not in (issue.get("body") or ""):
            payload["body"] = with_note(issue.get("body"))
            parts.append("append the Phase 2.1 note")

        if number in MOVES:
            target = number_of(MOVES[number], p21)
            if target is None or milestone_of(issue) != target:
                payload["milestone"] = target
                parts.append(f"move to {name_of(MOVES[number], p21)}")

        if not payload:
            writer.skip(f"#{number} is already as planned: {issue['title']}")
            continue
        if not writer.dry_run:
            ensure_complete(f"#{number}", payload)
        writer.write(
            "PATCH", f"repos/{REPO}/issues/{number}", payload, f"#{number}: {'; '.join(parts)}"
        )
        if show_bodies and "body" in payload:
            show_body(payload["body"])


def ensure_complete(what: str, payload: dict) -> None:
    """Never send a placeholder: every reference and milestone must be a real number."""
    if "body" in payload and REF_TOKEN.search(payload["body"]):
        sys.exit(f"internal error: {what} refers to a new issue that does not exist yet")
    if "milestone" in payload and payload["milestone"] is None:
        sys.exit(f"internal error: no milestone number for {what}")


# ── Checking the result ───────────────────────────────────────────────────


def verify(state: State, milestones_only: bool) -> list:
    """Compare the state with the plan. Returns the failed checks."""
    failures = []

    m2 = state.milestone(PHASE2)
    if m2["title"] != M2_TITLE or (m2["description"] or "") != M2_DESC:
        failures.append(f"milestone {PHASE2} does not have the new title and description")
    p21 = state.phase21()
    if p21 is None:
        failures.append(f"milestone {M21_TITLE!r} does not exist")
    if (state.milestone(DISTRIBUTION)["description"] or "") != M4_DESC:
        failures.append(f"milestone {DISTRIBUTION} does not have the new description")
    if milestones_only:
        return failures

    refs = state.new_issue_numbers()
    for ref, title, labels, target, body in NEW_ISSUES:
        number = refs[ref]
        if number is None:
            failures.append(f"{ref} does not exist: {title}")
            continue
        issue = state.by_number[number]
        wanted = number_of(target, p21)
        if wanted is None or milestone_of(issue) != wanted:
            failures.append(f"{ref} (#{number}) is not in {name_of(target, p21)}")
        if not set(labels) <= {label["name"] for label in issue.get("labels", [])}:
            failures.append(f"{ref} (#{number}) lacks some of its labels: {', '.join(labels)}")
        if normalize(issue.get("body")) != normalize(resolve(body, refs)):
            failures.append(f"{ref} (#{number}): the body differs from the plan")

    for number in sorted(TOUCHED):
        issue = state.by_number.get(number)
        if issue is None:
            failures.append(f"#{number} is missing")
            continue
        if number in REWRITES:
            if normalize(issue.get("body")) != normalize(resolve(REWRITES[number][1], refs)):
                failures.append(f"#{number}: the body differs from the plan")
        if number in NOTED and MOVED_NOTE not in (issue.get("body") or ""):
            failures.append(f"#{number}: the Phase 2.1 note is missing")
        target = MOVES.get(number, PHASE2)
        wanted = number_of(target, p21)
        if wanted is None or milestone_of(issue) != wanted:
            failures.append(f"#{number} is not in {name_of(target, p21)}")

    return failures


def report(state: State, milestones_only: bool) -> None:
    p21 = state.phase21()
    print("\nResult")
    if not milestones_only:
        refs = state.new_issue_numbers()
        for ref, title, _labels, _target, _body in NEW_ISSUES:
            number = f"#{refs[ref]}" if refs[ref] else "(missing)"
            print(f"  {ref} = {number}  {title}")
    for target in (PHASE2, PHASE21, DISTRIBUTION):
        number = number_of(target, p21)
        if number is None:
            print(f"  milestone {M21_TITLE!r}: missing")
            continue
        counts = state.counts(number)
        title = state.milestone(number)["title"]
        line = f"  milestone {number} {title!r}: {counts[0]} open, {counts[1]} closed"
        if not milestones_only:
            expected = EXPECTED_COUNTS[target]
            line += f"  (plan: {expected[0]} open, {expected[1]} closed)"
            if counts != expected:
                line += "  <- differs from the plan"
        print(line)


# ── Entry point ───────────────────────────────────────────────────────────


def main(argv: list | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=f"Apply the Phase 2 backlog update described in {PLAN}."
    )
    parser.add_argument(
        "--dry-run", action="store_true", help="print what would change; write nothing"
    )
    parser.add_argument(
        "--show-bodies", action="store_true", help="also print the issue text that is written"
    )
    parser.add_argument(
        "--milestones-only", action="store_true", help="apply the milestone changes only"
    )
    args = parser.parse_args(argv)

    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")

    try:
        repository = get_one(f"repos/{REPO}")["full_name"]
        try:
            login = get_one("user")["login"]
        except (GhError, KeyError, IndexError, TypeError):
            login = "unknown"
        mode = "dry run" if args.dry_run else "apply"
        print(f"Repository: {repository}   acting as: {login}   mode: {mode}")
        state = State()
    except GhError as error:
        print(f"error: could not read {REPO}")
        print(error.explain())
        return 1

    problems = preflight(state, args.milestones_only)
    if problems:
        print(f"\nNot started - {len(problems)} precondition(s) failed, nothing was changed:")
        for problem in problems:
            print(f"  - {problem}")
        return 2

    print("")
    writer = Writer(args.dry_run)
    p21 = apply_milestones(state, writer)
    if not args.milestones_only:
        refs = apply_new_issues(state, writer, p21, args.show_bodies)
        apply_existing_issues(state, writer, p21, refs, args.show_bodies)

    if args.dry_run:
        if writer.changes:
            print(f"\nDry run: {writer.changes} change(s) would be made. Nothing was written.")
            if args.show_bodies:
                print("(#N1 ... #N5 in the text above become the real issue numbers when applied.)")
            return 0
        print("\nDry run: nothing to change.")
    else:
        print(f"\n{writer.changes} change(s) made. Reading the result back ...")
        for attempt in range(READBACK_ATTEMPTS):
            if attempt:
                time.sleep(READBACK_WAIT)
            try:
                state = State()
            except GhError as error:
                print("error: could not read the result back")
                print(error.explain())
                return 1
            if not verify(state, args.milestones_only):
                break

    failures = verify(state, args.milestones_only)
    report(state, args.milestones_only)
    if failures:
        print(f"\n{len(failures)} check(s) failed:")
        for failure in failures:
            print(f"  - {failure}")
        return 1
    scope = "the milestones match" if args.milestones_only else "the backlog matches"
    print(f"\nAll checks passed: {scope} the plan.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
