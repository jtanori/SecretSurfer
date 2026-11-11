#!/usr/bin/env python3
"""Phase 3 "Fully Featured" + Phase 3.2 backlog update for jtanori/SecretSurfer.

Applies the issue and milestone changes of
plans/phase-3-fully-featured.md (section 5), approved by the maintainer on
2026-11-11 (decisions D3-D6 of its section 4):

  milestones  create "Phase 3.2 — Provider expansion (v0.3.x)"; extend the
              description of milestone 3 (Security & Compliance)
  new issues  N1-N8: git-crypt integration, schema splitting, and the
              1Password, GitLab, GCP, Azure, Netlify and Kubernetes providers
  rewrites    the bodies of #31, #32, #33, #34, #35 and #36
  notes       one line appended to #11 and #12

Usage:
    python3 scripts/phase3-backlog.py --dry-run          # show what would change
    python3 scripts/phase3-backlog.py                    # apply
    python3 scripts/phase3-backlog.py --dry-run --show-bodies
    python3 scripts/phase3-backlog.py --milestones-only  # milestone changes only

Idempotent: the script reads the current state first and skips whatever is
already in place, so an interrupted run is simply repeated.

Guard rails (same contract as scripts/phase2-backlog.py):
  * Every precondition is checked before the first write: the touched issues
    exist, are open, carry the expected titles and sit in milestone 3; their
    bodies are still the text this script was written against; the labels
    exist; milestone 3 carries the expected title. A failed precondition
    exits with code 2 and changes nothing.
  * A body is replaced only while it still equals the old text or already
    equals the new text. The old texts stay in GitHub's edit history.
  * The first failed write stops the run (exit code 1).
  * After the run the result is read back and compared with the plan (exit
    code 1 if a check fails). A dry run with nothing left to change performs
    the same comparison, so it doubles as a check of the finished update.

Requires Python 3.8+ and the GitHub CLI (`gh`), logged in as an account that
may write issues and milestones. The Arena agent's GitHub app may write
milestones but only read issues: it can run `--milestones-only`, the issue
changes need an operator.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time

REPO = "jtanori/SecretSurfer"
PLAN = "plans/phase-3-fully-featured.md"

PAUSE = 1.0
READBACK_ATTEMPTS = 3
READBACK_WAIT = 3.0

# ── Milestones ─────────────────────────────────────────────────────────
M3 = 3
M3_TITLE = "Phase 3 — Security & Compliance (v0.3.0)"
M32 = "Phase 3.2 — Provider expansion (v0.3.x)"
M32_DESC = (
    "1Password Connect, GitLab CI, GCP Secret Manager, Azure Key Vault, "
    "Netlify and Kubernetes Secrets providers, adapted to the provider trait. "
    "Scope: plans/phase-3-fully-featured.md."
)
M3_ADDITION = "Git-crypt integration and schema splitting; tamper-evident audit log."

LABELS = ["kind:feature", "area:security", "area:providers"]

# ── The bodies to rewrite (old text = guard, new text = plan section 5.2) ──
# The old bodies are the issue texts as read from GitHub on 2026-11-11.

OLD_31 = """## Scope
Schema `rotate_every_days` per secret; `.secretweaver/rotation.json` (gitignored) records last-rotated; `secretweaver rotation status|mark` commands; CI-friendly output (json) + exit codes.

## Docs
- docs/engineering/security.md (Rotation & Policy)

## Acceptance criteria
- [ ] rotation status lists overdue/soon secrets
- [ ] mark updates state file atomically
- [ ] state file contains no values

**FRD**: FR-SEC-5
"""

NEW_31 = """## Scope
Rotation tracking on the names this issue has always specified, with the
Phase 3 proposal's capabilities added: `rotation status`, `rotation mark KEY`,
`rotation check-stale`, `rotation push-new [--max-age-days N]`;
`.secretweaver/rotation.json` (gitignored) records last-rotated per (stage,
key); a schema `rotate_every_days` per secret overrides the default age;
CI-friendly output (json) + exit codes.

"Maintain current plus new additions" (maintainer decision 2026-11-11).
Implementation candidate: plans/proposals/phase-3-part-2-audit-rotation-hooks.md
(its save() must be made atomic).

## Docs
- docs/engineering/security.md (Rotation & Policy)
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] `rotation status` lists overdue/soon secrets; `rotation mark KEY` records a rotation
- [ ] `rotation check-stale` and `rotation push-new --max-age-days N` behave as the proposal specifies
- [ ] The state file is written atomically (temp file + rename)
- [ ] state file contains no values
- [ ] Schema `rotate_every_days` per secret overrides the default age
- [ ] JSON output mode with stable keys and documented exit codes

**FRD**: FR-SEC-5
"""

OLD_32 = """## Scope
Load per-stage policies: min_score, forbidden_patterns, allowed_enums?; validate --strict fails on breach; `secretweaver policies check` for CI; clear error messages and docs.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Policies parse, validate, enforce
- [ ] Unknown policy keys rejected
- [ ] Example policies committed under examples/

**FRD**: FR-SEC-6
"""

NEW_32 = """## Scope
Per-stage policies in `.secretweaver/policies.yaml` (the file this issue has
always specified), with the Phase 3 proposal's sections added beside the
scope's own `min_score` and `forbidden_patterns`: min_length,
required_fields, provider_rules (allowed / forbidden /
production_forbidden), rotation and naming. `secretweaver policies check`
enforces the file (for CI) and `secretweaver policies init` scaffolds it;
`validate --strict` fails on a breach (together with #30).

"Maintain current plus new additions" (maintainer decision 2026-11-11).
Implementation candidate: plans/proposals/phase-3-part-1-scanner-policy.md
(its policy engine, adapted to this file name and these keys).

## Docs
- docs/engineering/security.md
- examples/ (example policy files)

## Acceptance criteria
- [ ] Policies parse, validate, enforce
- [ ] Unknown policy keys rejected (ADR-0012)
- [ ] `min_score`, `forbidden_patterns` and the proposal's sections all supported
- [ ] Example policies committed under examples/

**FRD**: FR-SEC-6
"""

OLD_33 = """## Scope
`secretweaver scan --staged` (or pre-commit framework snippet): scans staged files for likely secrets + validates schema; documented install via pre-commit config and manual hook.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Hook fails commit on critical findings
- [ ] Bypass documented with warning
- [ ] pre-commit config snippet verified

**FRD**: FR-SEC-7
"""

NEW_33 = """## Scope
The hook this issue specifies (scan staged files for likely secrets +
validate the schema; install documented via pre-commit config and a manual
hook), with the Phase 3 proposal's installer added:
`secretweaver hook install|uninstall|status` installs a shim that runs
`secretweaver scan --staged` and `secretweaver policies check`. The hook
fails the commit on critical findings; the bypass is documented with a
warning.

"Maintain current plus new additions" (maintainer decision 2026-11-11).
Implementation candidate: plans/proposals/phase-3-part-2-audit-rotation-hooks.md
(its installer; the scanning itself is `scan --staged`).

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Hook fails commit on critical findings; only staged files are scanned
- [ ] Bypass documented with warning
- [ ] pre-commit config snippet verified
- [ ] `hook install|uninstall|status` work; a foreign existing hook is never overwritten without --force and never deleted

**FRD**: FR-SEC-7
"""

OLD_34 = """## Scope
Append-only `.secretweaver/audit.log` (JSON lines): timestamp, command, stage, key names (never values), actor (env USER). Opt-in via policies/config. rotation commands included.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Log written on mutations
- [ ] No secrets in log (tested)
- [ ] Rotate/truncate guidance documented

**FRD**: FR-SEC-8
"""

NEW_34 = """## Scope
Append-only `.secretweaver/audit.log` (JSON lines): timestamp, command, stage,
key names (never values), actor. Opt-in via the policy/config file (off by
default), covering push/pull/delete and the rotation commands. The Phase 3
proposal adds a SHA-256 hash chain (`audit verify` detects tampering) and
`audit list` shows recent entries.

Implementation candidate: plans/proposals/phase-3-part-2-audit-rotation-hooks.md.

## Docs
- docs/engineering/security.md

## Acceptance criteria
- [ ] Log written on mutations when enabled; nothing written when disabled
- [ ] No secrets in log (tested)
- [ ] Rotate/truncate guidance documented
- [ ] `audit verify` detects a modified or deleted entry (hash chain)

**FRD**: FR-SEC-8
"""

OLD_35 = """## Scope
CI job that scans the repo for committed secrets with awareness of secretweaver.yaml (ignore declared var names, focus on .env*, flag schema-like values). Builds on gitleaks or a vendored scanner.

## Docs
- docs/engineering/security.md
- .github/workflows/ci.yml

## Acceptance criteria
- [ ] Job fails on committed .env with values
- [ ] False-positive tuning documented

**FRD**: FR-SEC-3, FR-SEC-4
"""

NEW_35 = """## Scope
CI job that scans the repo for committed secrets with awareness of
secretweaver.yaml (ignore declared var names, focus on .env*, flag
schema-like values). The engine is `secretweaver scan`, the leak scanner of
the Phase 3 proposal (plans/proposals/phase-3-part-1-scanner-policy.md);
gitleaks remains a documented alternative.

## Docs
- docs/engineering/security.md
- .github/workflows/ci.yml

## Acceptance criteria
- [ ] Job fails on committed .env with values
- [ ] False-positive tuning documented
- [ ] Findings reference file and line; matched values are redacted

**FRD**: FR-SEC-3, FR-SEC-4
"""

OLD_36 = """## Scope
Standalone advisory scan of a stage's provider: prints per-secret score + findings; json output; exit 0 always unless --strict (then 1 on below-threshold).

## Docs
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] scan --stage works against env_file fixture
- [ ] json output schema-stable
- [ ] Documented in CLI reference

**FRD**: FR-SEC-9
"""

NEW_36 = """## Scope
`secretweaver scan [--path .] [--include-known] [--stage S]` with the Phase 3
proposal's leak scanner added: pattern library (AWS, GitHub, Slack, Stripe,
OpenAI, Google, JWT, PEM, generic), known secret values from a stage's
providers with `--include-known`, JSON output, findings redacted. The exit
behaviour stays as this issue specifies — exit 0 unless `--strict` (then 1 on
below-threshold findings) — and the new `--staged` mode for the pre-commit
hook (#33) exits 1 on critical findings. Per-secret value scoring belongs to
the heuristic scanner wired by #30.

"Maintain current plus new additions" (maintainer decision 2026-11-11).
Implementation candidate: plans/proposals/phase-3-part-1-scanner-policy.md.

## Docs
- docs/user/reference/cli-reference.md

## Acceptance criteria
- [ ] `scan --stage --include-known` scans with known provider values
- [ ] `scan --staged` exits 1 on critical findings (hook contract); plain `scan` stays exit 0 unless --strict
- [ ] json output schema-stable; matched values always redacted
- [ ] Documented in CLI reference

**FRD**: FR-SEC-9
"""

REWRITES = {
    31: ("Rotation tracking", OLD_31, NEW_31),
    32: ("Policies enforcement", OLD_32, NEW_32),
    33: ("Pre-commit hook", OLD_33, NEW_33),
    34: ("Audit log", OLD_34, NEW_34),
    35: ("Schema-aware secret-scan CI job", OLD_35, NEW_35),
    36: ("`secretweaver scan` standalone command", OLD_36, NEW_36),
}

NOTE = (
    "\n\n---\n\n**Phase 3 note (2026-11-11):** the Phase 3 proposal "
    "(plans/proposals/, parts 3-4) contains an implementation candidate for "
    "this provider; see plans/phase-3-fully-featured.md §3.3 for the verified "
    "fixes it needs before use."
)
NOTES = {11: NOTE, 12: NOTE}

# ── New issues (titles and bodies = plan section 5.3/5.4) ──────────────
N1 = """## Scope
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
"""

N2 = """## Scope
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
"""

N3 = """## Scope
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
"""

N4 = """## Scope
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
"""

N5 = """## Scope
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
"""

N6 = """## Scope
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
"""

N7 = """## Scope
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
"""

N8 = """## Scope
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
"""

NEW_ISSUES = [
    ("N1", "git-crypt integration: `encrypt git-crypt-init`, managed `.gitattributes`, status", "M3", ["kind:feature", "area:security"], N1),
    ("N2", "Schema splitting: `encrypt split`, `secretweaver.private.yaml`, transparent merge", "M3", ["kind:feature", "area:security"], N2),
    ("N3", "1Password Connect provider", "M3.2", ["kind:feature", "area:providers"], N3),
    ("N4", "GitLab CI variables provider (project and group level)", "M3.2", ["kind:feature", "area:providers"], N4),
    ("N5", "GCP Secret Manager provider", "M3.2", ["kind:feature", "area:providers"], N5),
    ("N6", "Azure Key Vault provider", "M3.2", ["kind:feature", "area:providers"], N6),
    ("N7", "Netlify environment variables provider", "M3.2", ["kind:feature", "area:providers"], N7),
    ("N8", "Kubernetes Secrets provider (kubectl)", "M3.2", ["kind:feature", "area:providers"], N8),
]


# ── GitHub access ──────────────────────────────────────────────────────
class GhError(RuntimeError):
    pass


def gh_api(method: str, path: str, payload: dict | None = None) -> list:
    cmd = ["gh", "api", "-X", method, path]
    if payload is not None:
        cmd += ["-F", "body=" + json.dumps(payload)] if False else ["--input", "-"]
    try:
        proc = subprocess.run(cmd, check=False,
                              input=json.dumps(payload) if payload is not None else None,
                              capture_output=True, text=True)
    except FileNotFoundError as exc:
        raise GhError("gh is not installed") from exc
    if proc.returncode != 0:
        raise GhError("gh api %s %s failed: %s" % (method, path, proc.stderr.strip()[:400]))
    text = proc.stdout.strip()
    if not text:
        return []
    return json.loads(text) if text.startswith("[") else [json.loads(text)]


def get_one(path: str) -> dict:
    return gh_api("GET", path)[0]


def get_list(path: str) -> list:
    return gh_api("GET", path)


def normalize(text: str | None) -> str:
    return (text or "").replace("\r\n", "\n").rstrip() + "\n"


# ── Plan state ─────────────────────────────────────────────────────────
class State:
    def __init__(self) -> None:
        self.milestones = get_list("repos/%s/milestones?state=all&per_page=100" % REPO)
        self.issues = {n: get_one("repos/%s/issues/%d" % (REPO, n)) for n in list(REWRITES) + list(NOTES)}
        self.labels = {l["name"] for l in get_list("repos/%s/labels?per_page=100" % REPO)}
        existing = get_list("repos/%s/issues?state=all&per_page=100" % REPO)

        def find_created(ref: str) -> dict | None:
            title = next(t for r, t, *_ in NEW_ISSUES if r == ref)
            for issue in existing:
                if issue["title"] == title:
                    return issue
            return None

        self.created = {ref: find_created(ref) for ref, *_ in NEW_ISSUES}

    def milestone_by_title(self, title: str) -> dict | None:
        for m in self.milestones:
            if m["title"] == title:
                return m
        return None

    def milestone(self, number: int) -> dict:
        for m in self.milestones:
            if m["number"] == number:
                return m
        raise GhError("milestone %d not found" % number)


# ── Preconditions ──────────────────────────────────────────────────────
def preflight(state: State, milestones_only: bool) -> list:
    problems = []
    m3 = state.milestone(M3)
    if m3["title"] != M3_TITLE:
        problems.append("milestone %d is %r, expected %r" % (M3, m3["title"], M3_TITLE))
    for label in LABELS:
        if label not in state.labels:
            problems.append("label %r does not exist" % label)
    if milestones_only:
        return problems
    for number, (title_fragment, old, new) in REWRITES.items():
        issue = state.issues[number]
        if issue.get("state") != "open":
            problems.append("#%d is %s, expected open" % (number, issue.get("state")))
        if title_fragment not in issue["title"]:
            problems.append("#%d is %r, expected a title containing %r" % (number, issue["title"], title_fragment))
        if (issue.get("milestone") or {}).get("number") != M3:
            problems.append("#%d does not sit in milestone %d" % (number, M3))
        body = normalize(issue.get("body"))
        if body not in (normalize(old), normalize(new)):
            problems.append("#%d body changed since 2026-11-11; refusing to replace it" % number)
    for number in NOTES:
        issue = state.issues[number]
        if issue.get("state") != "open":
            problems.append("#%d is %s, expected open" % (number, issue.get("state")))
    return problems


# ── What would change ──────────────────────────────────────────────────
def planned(state: State, milestones_only: bool) -> list:
    out = []
    if state.milestone_by_title(M32) is None:
        out.append("create milestone %r" % M32)
    if M3_ADDITION not in (state.milestone(M3).get("description") or ""):
        out.append("extend the description of milestone %d" % M3)
    if milestones_only:
        return out
    for ref, title, where, labels, _ in NEW_ISSUES:
        if state.created[ref] is None:
            out.append("create %s %r (%s, %s)" % (ref, title, where, ", ".join(labels)))
    for number, (_, old, new) in REWRITES.items():
        body = normalize(state.issues[number].get("body"))
        if body == normalize(old):
            out.append("rewrite the body of #%d" % number)
    for number in NOTES:
        body = normalize(state.issues[number].get("body"))
        if not body.rstrip().endswith(NOTE.strip()):
            out.append("append the Phase 3 note to #%d" % number)
    return out


# ── Applying ───────────────────────────────────────────────────────────
class Writer:
    def __init__(self, dry_run: bool) -> None:
        self.dry_run = dry_run
        self.count = 0

    def write(self, what: str, method: str, path: str, payload: dict):
        if self.dry_run:
            print("  skip (dry run): %s" % what)
            return None
        print("  %s" % what)
        result = gh_api(method, path, payload)
        self.count += 1
        time.sleep(PAUSE)
        return result


def apply_all(state: State, writer: Writer, milestones_only: bool, show_bodies: bool) -> dict:
    created: dict[str, dict] = {}
    m32 = state.milestone_by_title(M32)
    if m32 is None:
        created_milestone = writer.write("create milestone %r" % M32, "POST",
                                         "repos/%s/milestones" % REPO,
                                         {"title": M32, "description": M32_DESC, "state": "open"})
        if created_milestone:
            m32 = created_milestone[0]
            state.milestones.append(m32)
        else:  # dry run: nothing was created; use a placeholder number
            m32 = {"number": 0, "title": M32, "description": M32_DESC, "state": "open"}
    else:
        print("  milestone %r exists (#%d)" % (M32, m32["number"]))
    m3 = state.milestone(M3)
    if M3_ADDITION not in (m3.get("description") or ""):
        desc = ((m3.get("description") or "").rstrip() + "\n\n" + M3_ADDITION).strip() + "\n"
        writer.write("extend the description of milestone %d" % M3, "PATCH",
                     "repos/%s/milestones/%d" % (REPO, M3), {"description": desc})
    else:
        print("  description of milestone %d already extended" % M3)
    if milestones_only:
        return created
    for ref, title, where, labels, body in NEW_ISSUES:
        if show_bodies:
            print("---- %s %s ----\n%s" % (ref, title, body))
        if state.created[ref] is not None:
            print("  %s exists (#%d)" % (ref, state.created[ref]["number"]))
            created[ref] = state.created[ref]
            continue
        milestone = M3 if where == "M3" else m32["number"]
        writer.write("create %s %r" % (ref, title), "POST", "repos/%s/issues" % REPO,
                     {"title": title, "body": body, "labels": labels, "milestone": milestone})
        created[ref] = {"title": title}
    for number, (_, old, new) in REWRITES.items():
        if show_bodies:
            print("---- new body of #%d ----\n%s" % (number, new))
        body = normalize(state.issues[number].get("body"))
        if body == normalize(new):
            print("  #%d already rewritten" % number)
        elif body == normalize(old):
            writer.write("rewrite the body of #%d" % number, "PATCH",
                         "repos/%s/issues/%d" % (REPO, number), {"body": new})
        else:
            raise GhError("#%d body changed during the run" % number)
    for number, note in NOTES.items():
        body = normalize(state.issues[number].get("body"))
        if body.rstrip().endswith(note.strip()):
            print("  #%d already has the Phase 3 note" % number)
        else:
            writer.write("append the Phase 3 note to #%d" % number, "PATCH",
                         "repos/%s/issues/%d" % (REPO, number), {"body": body.rstrip() + note})
    return created


# ── Checking the result ────────────────────────────────────────────────
def verify(state: State, milestones_only: bool) -> list:
    problems = []
    fresh = State()
    m32 = fresh.milestone_by_title(M32)
    if m32 is None:
        problems.append("milestone %r is missing" % M32)
    if M3_ADDITION not in (fresh.milestone(M3).get("description") or ""):
        problems.append("milestone %d description lacks %r" % (M3, M3_ADDITION))
    if milestones_only:
        return problems
    for ref, title, where, labels, body in NEW_ISSUES:
        issue = fresh.created[ref]
        if issue is None:
            problems.append("%s %r was not created" % (ref, title))
            continue
        want = M3 if where == "M3" else (m32 or {}).get("number")
        if (issue.get("milestone") or {}).get("number") != want:
            problems.append("%s (#%d) sits in milestone %s, expected %s"
                            % (ref, issue["number"], (issue.get("milestone") or {}).get("number"), want))
        missing = [l for l in labels if l not in {x["name"] for x in issue.get("labels", [])}]
        if missing:
            problems.append("%s (#%d) lacks labels %s" % (ref, issue["number"], missing))
    for number, (_, _, new) in REWRITES.items():
        body = normalize(fresh.issues[number].get("body"))
        if body != normalize(new):
            problems.append("#%d body is not the planned text" % number)
    for number, note in NOTES.items():
        body = normalize(fresh.issues[number].get("body"))
        if not body.rstrip().endswith(note.strip()):
            problems.append("#%d lacks the Phase 3 note" % number)
    return problems


# ── Entry point ────────────────────────────────────────────────────────
def main(argv: list | None = None) -> int:
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--show-bodies", action="store_true")
    parser.add_argument("--milestones-only", action="store_true")
    args = parser.parse_args(argv)

    try:
        state = State()
        problems = preflight(state, args.milestones_only)
        if problems:
            print("Preconditions failed; nothing was changed:")
            for p in problems:
                print("  - %s" % p)
            return 2
        todo = planned(state, args.milestones_only)
        if todo:
            print("Planned changes%s:" % (" (dry run)" if args.dry_run else ""))
            for change in todo:
                print("  - %s" % change)
        else:
            print("Nothing to change.")
        if args.dry_run:
            if todo:
                apply_all(state, Writer(dry_run=True), args.milestones_only, args.show_bodies)
                return 0
            problems = verify(state, args.milestones_only)
            if problems:
                print("Verification failed:")
                for p in problems:
                    print("  - %s" % p)
                return 1
            print("All checks passed: the backlog matches the plan.")
            return 0
        if not todo:
            problems = verify(state, args.milestones_only)
            if problems:
                print("Verification failed:")
                for p in problems:
                    print("  - %s" % p)
                return 1
            print("All checks passed: the backlog matches the plan.")
            return 0
        created = apply_all(state, Writer(dry_run=False), args.milestones_only, args.show_bodies)
        if created:
            print("\nCreated issues (write them into the plan as the real numbers):")
            for ref, issue in created.items():
                print("  %s -> %s" % (ref, ("#%d" % issue["number"]) if "number" in issue else "created"))
        for attempt in range(READBACK_ATTEMPTS):
            problems = verify(state, args.milestones_only)
            if not problems:
                print("\nAll checks passed: the backlog matches the plan.")
                return 0
            if attempt + 1 < READBACK_ATTEMPTS:
                time.sleep(READBACK_WAIT)
        print("\nVerification failed after the run:")
        for p in problems:
            print("  - %s" % p)
        return 1
    except GhError as exc:
        print("error: %s" % exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
