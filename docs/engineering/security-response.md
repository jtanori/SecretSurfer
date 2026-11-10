# Security Response

What to do when a secret value leaks into this repository or a vulnerability
is reported, and the record of the exercises that tested the procedure.

- Policy and response targets, as promised to reporters:
  [SECURITY.md](../../SECURITY.md)
- Threat model: [security.md](security.md)

| | |
|---|---|
| Owner | [@jtanori](https://github.com/jtanori), sole maintainer (`CODEOWNERS`) |
| Last exercised | 2026-11-10, [Exercise 1](#exercise-1-2026-11-10-secret-value-leaked-in-a-pull-request) |
| Exercise again | before the repository is made public, after any real incident, and at least every 12 months |
| Replay | `scripts/security-drill.sh` (needs `git-filter-repo` 2.47 or later) |

## Roles

| Role | Who | Responsibility |
|---|---|---|
| Incident lead | @jtanori | Decides severity, containment and disclosure. This is the only account with admin rights and there is no backup: if the lead is unreachable, the response waits. Accepted for a single-maintainer project; revisit when a second maintainer joins. |
| Credential owner | Whoever issued the leaked credential | Revokes and rotates it at the provider. Nobody else can, except for GitHub tokens (step A1). |
| Automation | Coding-agent sessions that push `arena/*` branches for the maintainer; Dependabot | They hold clones and push branches, so they are stopped before a history rewrite and restarted from new clones after it (step A5). They do not rotate credentials or decide disclosure. |
| Third-party scanner | GitGuardian GitHub App | Scans the commits of every pull request, when it is opened and after each push, and reports within half a minute in the "GitGuardian Security Checks" check run. What it flags and who is alerted has not been tested (F1). It is also a reader: a value pushed to a pull request has reached GitGuardian. |
| GitHub Support | [support.github.com](https://support.github.com) | The only party that can remove pull-request refs, cached views and unreachable commits. The Free plan carries no response-time commitment. |

## Severity

| Level | Meaning for this project | Examples |
|---|---|---|
| Critical | A live credential with write or production scope is exposed, or a release can compromise its users | A publishing token in a commit; a tampered release artifact or installer |
| High | The tool reveals secret values where it promises not to, in default use; or a live credential with limited scope is exposed | A value printed to a CI log; a test-mode API key in a pull request |
| Medium | Exposure that needs a non-default flag, local access or an unusual setup | A file written with wider permissions than intended |
| Low | Hardening; misleading documentation | A stale claim in the docs |

The response targets for each level are in
[SECURITY.md](../../SECURITY.md#response-targets). SECURITY.md is the
authoritative copy of every target quoted on this page.

## Runbook A: leaked secret value

Use it when a real secret value has reached a commit, a pull request, an
issue or comment, or a CI log of this repository. A "GitGuardian Security
Checks" run that reports a secret on a pull request is such a report.

Treat the value as compromised from the moment it was pushed: CI ran on it,
everyone with read access could fetch it, and every clone keeps it. The order
is therefore **revoke, record, scope, contain, purge (rarely), verify**.
Cleaning the repository first is the classic mistake.

Commands marked † were not executed in the exercise, because they change the
real repository or a real credential. They were checked against GitHub's REST
API description. Every other block was run as printed: the git steps against
the stand-in server, also with faults injected (a failed clone, a missing
patterns file, a push during the purge), and the read-only queries against
this repository.

The blocks in parentheses run in a subshell that stops at the first error and
does not change your directory. Each ends by printing a summary line. If that
line is missing, the step failed and nothing can be concluded from it.

### A0. Prepare

```bash
umask 077
REPO=jtanori/SecretSurfer
W=$(mktemp -d)         # working directory for this incident
P="$W/patterns.txt"    # the leaked value, one per line
cat > "$P"             # paste the value, press Enter, then Ctrl-D
wc -l < "$P"           # must print the number of values, not 0
```

From here on the value lives in that file only. It never goes on a command
line, into a note, or into a hash in a note (a hash of a guessable value can
be brute-forced). Delete `$W` when the incident is closed.

### A1. Revoke (owner told within 1 hour of reading the report)

- Tell the credential's owner to revoke it now, and to check the provider's
  logs for use since the first push. If a running service depends on it,
  issue the replacement first, then revoke.
- A GitHub token (`ghp_`, `github_pat_`, `gho_`, `ghu_`, `ghr_`) can be
  revoked by anyone who has it †:

  ```bash
  jq -R -s '{credentials: (split("\n") | map(select(length > 0)))}' "$P" > "$P.json"
  curl -sS -o /dev/null -w '%{http_code}\n' -X POST \
    https://api.github.com/credentials/revoke \
    -H 'Accept: application/vnd.github+json' \
    -H 'Content-Type: application/json' --data @"$P.json"    # expect 202
  ```

  The call must be anonymous: no token, and not `gh api`. An authenticated
  request is refused with HTTP 403 ("can only be accessed anonymously"). The
  exercise sandbox adds credentials to every request, got that answer, and
  could not test the call. Revocation cannot be undone, and GitHub notifies
  the token's owner.

### A2. Record

Start an incident log ([template](#incident-log-template)) with UTC times,
and snapshot the refs before changing anything:

```bash
git ls-remote "https://github.com/$REPO.git" > "$W/refs-at-report.txt"
```

Identify the value by kind and location (commit, path, line), never by
content.

### A3. Scope

```bash
(
  set -euo pipefail
  rm -rf "$W/scope.git" "$W/hits.txt"    # always scan a new clone
  git clone -q --mirror "https://github.com/$REPO.git" "$W/scope.git"
  cd "$W/scope.git"

  # every commit whose tree contains the value, oldest first
  git rev-list --all --reverse | while read -r c; do
    if git grep -q -F -f "$P" "$c" --; then echo "$c"; fi
  done > "$W/hits.txt"

  # the files that hold it
  while read -r c; do
    git grep -l -F -f "$P" "$c" --
  done < "$W/hits.txt" | cut -d: -f2- | sort -u

  # every ref from which one of those commits can still be fetched
  while read -r c; do
    git for-each-ref --contains "$c" --format='%(refname)'
  done < "$W/hits.txt" | sort -u

  echo "scanned $(git rev-list --all --count) commits: $(wc -l < "$W/hits.txt") contain the value"
  echo "commit messages that contain it: $(git log --all --format=%B | grep -c -F -f "$P")"
)
```

It prints the files, then the refs, then two summary lines. A mirror clone
includes `refs/pull/*`; an ordinary clone does not. Scan history, not tips:
once a later commit removes the value, every ref tip scans clean while the
original commit stays fetchable. `0 contain the value` means it is in no file
of any commit; it can still be in text or logs.

Then the places that are not git objects:

| Place | Find it | Remove it |
|---|---|---|
| Titles, bodies and comments of issues and pull requests; review comments | search below | Edit it out, then delete the old revision from the comment's edit history; or delete the comment |
| Actions logs, annotations, job summaries, artifacts | runs of the branch (A4) | Delete the runs |
| Actions caches | caches of the branch and of `refs/pull/N/merge` (A4) | Delete them |
| Release assets, published packages | by hand | Delete the asset. Assume a published package version stays available somewhere |
| Clones, forks, notification e-mail, agent session transcripts, third-party apps that read the repository (GitGuardian) | cannot be listed | Cannot be recalled. This is why A1 comes first |

```bash
(
  set -euo pipefail
  for e in "issues?state=all&" "issues/comments?" "pulls/comments?" "comments?"; do
    gh api --paginate "repos/$REPO/${e}per_page=100"
  done > "$W/text.json"
  jq -r --rawfile p "$P" '
    ($p | split("\n") | map(select(length > 0))) as $values
    | .[] | select(any(.. | strings; . as $s | any($values[]; . as $v | $s | contains($v))))
    | .html_url' "$W/text.json"
  echo "searched $(jq -s 'map(length) | add' "$W/text.json") issues, pull requests and comments"
)
```

It prints the URL of every issue, pull request or comment that contains one
of the values, then how many it searched. It reads the current text only: a
text that was edited afterwards keeps the value in its edit history, which
step 3 of the [gate](#pre-publication-gate) reads.

### A4. Contain (within 4 hours)

```bash
N=123 BRANCH=arena/example    # the pull request and its branch

gh pr close "$N" -R "$REPO" --delete-branch                             # †

# CI logs and annotations: every run of the branch (push and pull_request)
gh api --paginate "repos/$REPO/actions/runs?branch=$BRANCH&per_page=100" \
  --jq '.workflow_runs[].id' > "$W/runs.txt"
while read -r id; do
  gh api -X DELETE "repos/$REPO/actions/runs/$id"                       # †
done < "$W/runs.txt"

# caches written by those runs
for ref in "refs/heads/$BRANCH" "refs/pull/$N/merge"; do
  gh api --paginate "repos/$REPO/actions/caches?ref=$ref&per_page=100" \
    --jq '.actions_caches[].id'
done > "$W/caches.txt"
while read -r id; do
  gh api -X DELETE "repos/$REPO/actions/caches/$id"                     # †
done < "$W/caches.txt"
```

- Do not merge the pull request. If it is already merged, the value is on
  `main`: decide A5.
- Do not comment on the offending line. A review comment keeps a copy of the
  diff lines it is attached to.
- Closing the pull request and deleting its branch remove nothing by
  themselves: `refs/pull/N/head` keeps the commit fetchable by anyone who can
  read the repository. After A1 that residue is a dead credential.
- Whether deleting a run also removes its annotations from the commit's
  Checks tab was not verified. Look, and put what is left into the Support
  request (A5).

### A5. Purge history (only when needed)

| Situation | Rewrite history? |
|---|---|
| The value is revoked and only ever sat on a pull-request branch | No. After A4 the only ref left is the read-only pull-request ref, which a rewrite cannot touch |
| The value is revoked and reached `main` or a tag | Optional. Decide before the repository is made public ([gate](#pre-publication-gate)) |
| The value cannot be revoked or rotated | Yes, now, and ask GitHub Support within 1 business day |

A rewrite changes the ID of every commit after the first changed one, breaks
open pull requests and invalidates every clone. Before starting:

1. Stop every automation session and tell everyone with a clone not to push.
2. Merge or close the open pull requests you can.
3. Install `git-filter-repo` 2.47 or later.

```bash
(
  set -euo pipefail
  rm -rf "$W/purge.git"    # always rewrite a new clone
  git ls-remote "https://github.com/$REPO.git" > "$W/refs-before-clone.txt"
  git clone -q --mirror "https://github.com/$REPO.git" "$W/purge.git"
  cd "$W/purge.git"
  git filter-repo --sensitive-data-removal --replace-text "$P"
  #   to drop whole files instead:     --invert-paths --path path/to/file
  #   value also in a commit message:  add  --replace-message "$P"
  cut -d' ' -f1 filter-repo/first-changed-commits > "$W/old-commits.txt"
  touch rewrite-complete
  echo "rewrite complete: $(grep -c '^refs/pull/.*/head$' filter-repo/changed-refs) pull requests affected"
)
```

Nothing has left your machine yet. Go on only if the last line printed is
`rewrite complete`; its number is the count GitHub Support asks for. Then the
step that cannot be taken back:

```bash
# nobody pushed since the snapshot? then replace the server's branches and tags
test -e "$W/purge.git/rewrite-complete" &&
  git ls-remote "https://github.com/$REPO.git" | diff - "$W/refs-before-clone.txt" &&
  git -C "$W/purge.git" push --force --mirror origin
```

What the exercise showed about this step:

- **Clone with `--mirror`.** GitHub's article uses a plain clone. With it,
  git-filter-repo 2.47.0 leaves pull-request refs out of `changed-refs`, and
  the count that Support asks for comes out as 0.
- **The push makes the server identical to your clone.** It deletes branches
  pushed since you cloned and rewinds branches that moved. That is what step
  1 and the `diff` guard are for. If `diff` prints anything, someone pushed
  after the snapshot and nothing has been pushed: run both blocks again.
- **The push exits 1**, with a `! [remote rejected] refs/pull/...` line for
  every pull-request ref, affected or not. That is expected: those refs are
  read-only. Any other rejected ref is a real failure.
- **A closed pull request that contained the value keeps serving it** until
  Support removes it.
- **Branch protection will be in the way.** The rule planned in ADR-0011
  denies force pushes, so once it is applied the push to `main` is refused
  until the rule is lifted for the purge. No rule is applied today. Expect
  the advisory `Main guard` workflow to fail on the rewritten `main`: its
  commits no longer belong to a merged pull request.
- **`--replace-text` is not always literal.** A line that contains `==>`, or
  starts with `regex:`, `glob:` or `literal:`, is interpreted
  (`git filter-repo -h`).

Then ask GitHub Support to finish. Send the repository name, the number of
affected pull requests, the contents of
`$W/purge.git/filter-repo/first-changed-commits`, and the reason rotation
does not remove the risk. Support dereferences or deletes the affected pull
requests, runs garbage collection and clears cached views, and it only does
so when rotation is not enough. For a private repository it first asks the
owner for temporary access.

### A6. Verify and close

1. Run the A3 block again; it scans a new clone. Until Support has acted,
   every ref it lists must be under `refs/pull/`. Afterwards it must end with
   `0 contain the value`.
2. Keep `old-commits.txt` with the incident log (commit IDs are not
   sensitive). Before merging anything that predates the purge, check it in a
   clone of the repository:

   ```bash
   N=123    # the pull request
   test -s "$W/old-commits.txt" && git fetch -q origin "pull/$N/head" &&
     if [ "$(git rev-list FETCH_HEAD | grep -c -F -x -f "$W/old-commits.txt")" != 0 ]; then
       echo "PR $N brings the old history back: do not merge"
     else
       echo "PR $N is clear of the purged commits"
     fi
   ```

   No verdict means the check did not run.

- Trust only a check that says what it scanned. In the exercise a
  verification that ran in the wrong directory reported a clean result.
- Every clone made before the purge is deleted, not updated. In the exercise
  one ordinary `git pull` and `git push` from an old clone put the value back
  on `main`.
- Close the log entry and file the follow-ups as issues. Keep
  `old-commits.txt`, then delete `$W`: its clones and dumps hold the value.

## Runbook B: vulnerability report

Targets are counted from receipt of the report.

| Step | Target | What |
|---|---|---|
| B1. Acknowledge | 48 hours | Reply on the channel the report came in on. Say when the triage verdict is due. |
| B2. Reproduce | | Privately. Never in a public issue, pull request or branch. Once the repository is public, work in the advisory's temporary private fork. |
| B3. Triage | 7 days | Accept or decline, assign a [severity](#severity), tell the reporter the plan. A vulnerability in a third-party dependency is out of scope as a report: point the reporter upstream and handle it under [Dependency Advisories](../../SECURITY.md#dependency-advisories-cargo-audit). If the report contains a live secret value, run Runbook A for it as well. |
| B4. Fix | Critical and High: 14 days. Medium and Low: next release, 90 days at most | Fix with a regression test and release per [development.md](development.md#release-procedure). If the date cannot be met, send the reporter a mitigation plan with a new date. |
| B5. Disclose | with the release | Publish the advisory and a `Security` entry in `CHANGELOG.md`. Request a CVE through the advisory when a released version is affected. Credit the reporter unless they decline. |
| B6. Close | | Add an entry to the [log](#log); file follow-ups as issues. |

While a report is open, the reporter gets a status update at least every 14
days. The default embargo is 90 days from the report. An issue that is
already public or being exploited has no embargo.

## Credential inventory

| Credential | Where it lives | Owner | Rotation |
|---|---|---|---|
| `GITHUB_TOKEN` of each Actions job | Issued by GitHub per job. Its scope comes from `permissions:` in `.github/workflows/`: read-only by default; only the `lockfile` and `fmt-fix` jobs ask for `contents: write` | GitHub | None: it expires with the job |
| The maintainer's GitHub account: password, 2FA, tokens, SSH keys, authorised apps | github.com | Maintainer | Review at every exercise; rotate on suspicion |
| The GitHub token of a coding-agent session | Held by the agent platform. The session's sandbox has a placeholder, and the platform adds the token to the session's requests. It is a user access token of the platform's GitHub App: it acts as @jtanori (this exercise's branch and pull request carry that name), it expires within hours, and the app is installed on all repositories of the account, not only this one | The agent platform; the maintainer authorised the app | Expires by itself. On suspicion, revoke the app's authorisation (Settings, Applications) |
| Other GitHub Apps | GitGuardian. Its permissions: read contents; write checks, issues and pull requests | Maintainer | Review the list at every exercise; remove what is unused |
| Repository secrets and variables (Actions, Dependabot), deploy keys, webhooks | Repository settings | Maintainer | **Unverified.** The exercise could not read these lists (HTTP 403 for its token). Confirm they are empty, or add a row for each entry |
| Planned (M2): provider credentials for integration tests | Actions secrets; test accounts with least privilege | Maintainer | 90 days at most; on suspicion |
| Planned (M4): publishing credentials (Homebrew tap, npm, container registry; crates.io after 1.0) | Short-lived per-job credentials (OIDC) where the registry offers them; otherwise an Actions secret scoped to one repository or package, with an expiry date | Maintainer | 90 days at most; on suspicion; when someone with access leaves |

The workflows in this repository reference no stored secret today. A pull
request that adds one adds its row here.

## Pre-publication gate

Making the repository public exposes everything that is private today: all
history, every pull-request ref, every issue and comment with its edit
history, and the Actions logs. It is also the moment the reporting channel in
SECURITY.md starts to exist. This gate is in addition to the
branch-protection gate of ADR-0011.

Before the switch:

1. Close the action items marked "before publication" in the [log](#log),
   and look in the GitGuardian dashboard for open incidents on this
   repository. The exercise had no access to it.
2. Audit history, pull-request refs included. The scanner sees every version
   of every file once:

   ```bash
   REPO=jtanori/SecretSurfer
   W=$(mktemp -d)
   (
     set -euo pipefail
     git clone -q --mirror "https://github.com/$REPO.git" "$W/audit.git"
     cd "$W/audit.git" && mkdir "$W/blobs"
     git rev-list --all --objects |
       git cat-file --batch-check='%(objecttype) %(objectname) %(rest)' |
       awk '$1 == "blob"' | sort -u -k2,2 |
       while read -r _ id path; do
         name=${path##*/}
         git cat-file blob "$id" > "$W/blobs/$id.${name##*.}"
       done
     cd "$W/blobs" && detect-secrets scan --all-files . > "$W/audit.json"
     echo "scanned $(ls | wc -l) file versions from $(git -C "$W/audit.git" for-each-ref | wc -l) refs"
   )
   ```

3. Audit text: titles, bodies and comments, then their stored edit revisions.
   The query covers the first 100 issues and 100 pull requests, 30 comments
   on each and 20 revisions of each text:

   ```bash
   (
     set -euo pipefail
     for e in "issues?state=all&" "issues/comments?" "pulls/comments?" "comments?"; do
       gh api --paginate "repos/$REPO/${e}per_page=100"
     done > "$W/text.json"
     jq -r '.[] | .html_url, (.title // empty), (.body // empty)' "$W/text.json" > "$W/text.txt"

     gh api graphql -f owner="${REPO%/*}" -f name="${REPO#*/}" -f query='
       query($owner: String!, $name: String!) {
         repository(owner: $owner, name: $name) {
           issues(first: 100) { nodes { ...edits comments(first: 30) { nodes { ...edits } } } }
           pullRequests(first: 100) { nodes { ...edits comments(first: 30) { nodes { ...edits } } } }
         }
       }
       fragment edits on Comment { userContentEdits(first: 20) { nodes { diff } } }' > "$W/edits.json"
     jq -r '.. | .diff? // empty' "$W/edits.json" > "$W/edits.txt"

     cd "$W" && detect-secrets scan text.txt edits.txt > "$W/text-audit.json"
     echo "scanned $(jq -s 'map(length) | add' text.json) texts and $(jq '[.. | .diff? // empty] | length' edits.json) edit revisions"
   )
   ```

   Each block ends with a `scanned ...` line. If it is missing, the audit did
   not complete. Then read every flagged line:

   ```bash
   for a in audit text-audit; do
     jq -r '.results | to_entries[] | .key as $f | .value[] | "\($f) \(.line_number)"' "$W/$a.json"
   done | while read -r f n; do
     if [ -e "$W/blobs/$f" ]; then sed -n "${n}p" "$W/blobs/$f"; else sed -n "${n}p" "$W/$f"; fi
   done | sort -u
   ```

   The scanner misses a plain value under a schema `default:` or `example:`
   (F2), so list those values as well and read them:

   ```bash
   awk '/^ *(default|example):/ { print; match($0, /^ */); ind = RLENGTH; blk = ($0 ~ /: *$/); next }
        blk { match($0, /^ */); if (RLENGTH > ind) print; else blk = 0 }' \
     "$W"/blobs/*.yaml "$W"/blobs/*.yml | sed 's/^ *//' | sort -u
   ```

   To trace a line to its commits, `grep -rlF 'the text' "$W/blobs"` gives
   the blob ID (the file name up to the dot) and
   `git -C "$W/audit.git" log --all --oneline --find-object=ID` the commits.
4. Delete all workflow runs and caches †:

   ```bash
   gh api --paginate "repos/$REPO/actions/runs?per_page=100" \
     --jq '.workflow_runs[].id' > "$W/runs.txt"
   while read -r id; do
     gh api -X DELETE "repos/$REPO/actions/runs/$id"
   done < "$W/runs.txt"
   gh api --paginate "repos/$REPO/actions/caches?per_page=100" \
     --jq '.actions_caches[].id' > "$W/caches.txt"
   while read -r id; do
     gh api -X DELETE "repos/$REPO/actions/caches/$id"
   done < "$W/caches.txt"
   ```

5. Confirm that the fallback contact in SECURITY.md is the address you want
   reports sent to.

Within the hour after the switch:

6. Enable private vulnerability reporting †:
   `gh api -X PUT "repos/$REPO/private-vulnerability-reporting"`, or
   Settings, Security.
7. Watch the repository with "All Activity" or with custom "Security alerts".
   Without one of them a report arrives with no notification.
8. Check that secret scanning and push protection are on (free for public
   repositories) and triage the first alerts. The scanner's tests contain
   Stripe's documented test key (`src/security/scanner.rs`), which may raise
   one.
9. Apply `scripts/branch-protection.json` (ADR-0011).

If the audit finds something that only Support can remove and Support
declines, publish from a new repository instead: push branches and tags only.
Pull-request refs, logs and comments do not travel with a push.

## Incident log template

```markdown
### Incident YYYY-MM-DD: <kind of credential> in <where>

| Field | Value |
|---|---|
| Reported by, at (UTC) | |
| Read by the lead at | |
| Credential kind and owner | never the value, never a hash of it |
| Where | commits, paths, refs, pull request and issue numbers |
| First pushed at, revoked at | the exposure window |
| Who could read it | |
| Owner told to revoke at | target: 1 hour |
| Contained at | target: 4 hours |
| Purge needed? Requested at | target: 1 business day |
| Verified clean at | |
| Evidence of misuse | provider logs checked by whom, result |
| Follow-ups | issue numbers |
```

## Log

No real incident has been recorded.

### Exercise 1 (2026-11-10): secret value leaked in a pull request

| | |
|---|---|
| Scope | The scenario of issue #38 (BF-037): a schema and a value leaked in a pull request |
| Responder | An AI coding agent working for the maintainer in a sandbox. No person took part in real time, so no human reaction time was measured |
| Target | A throw-away bare repository seeded from this repository's tree, with `refs/pull/*` closed to pushes as on GitHub. The real repository was only read |
| Planted value | A random 40-character canary generated at run time. No real credential existed, so revocation was a paper step |
| Tools | git 2.39.5, git-filter-repo 2.47.0, detect-secrets 1.5.0 |
| Second pass | The blocks of Runbook A and of the gate were then run as printed: the git steps against a second stand-in with faults injected (a failed clone, a missing patterns file, a second value, a push during the purge), the read-only queries against this repository |
| Evidence | `scripts/security-drill.sh` replays the scenario and exits 1 if a step the runbook relies on stops behaving as recorded here |

#### Scenario

1. **T0.** A pull request adds a schema fixture whose `default:` holds a
   real-looking key, plus the `.env` fixture it was tested with
   (`tests/fixtures/schemas/billing.yaml`,
   `tests/fixtures/env_files/billing_local.env`).
2. The author notices and pushes a second commit that replaces the value.
3. The pull request is merged anyway. A tag and further branches are cut.
4. Another session pushes a branch while the purge is running (replay only).
5. A clone taken before the purge commits, pulls and pushes.
6. GitHub Support removes the closed pull request's ref (simulated).

#### Timeline of the first pass (UTC)

| Time | Event |
|---|---|
| 04:51:30 | Stand-in server seeded from the tree at `2dbfa21` |
| 04:51:42 | **T0.** Leak commit pushed; pull request 1 opened |
| 04:51:51 | Scanner run on the two new files. The responder already knew, so this tested the tool, not detection |
| 04:52:50 | Fix-forward pushed. Triage: every tip is clean, the leak commit is still reachable from the branch and from `refs/pull/1/head` |
| 04:53:03 | Pull request merged, tag and branches cut. The leak commit is reachable from 7 refs |
| 04:53:14 | Revocation (paper step). Branch deleted: still reachable from 6 refs |
| 04:53:22 | History rewritten, following GitHub's article. The first attempt failed on an artefact of the stand-in (git-filter-repo refuses a clone made from a local path without `--no-local`). The documented pull-request count printed 0 with two pull requests affected |
| 04:54:22 | Same rewrite from a mirror clone: the count is 2 (F5) |
| 04:56:47 | `git push --force --mirror` |
| 04:56:59 | Verified from a new clone: branches and tags clean, closed pull request 1 still serves the value |
| 04:57:06 | A clone from before the purge pulls and pushes: the value is back on `main` |
| 04:57:25 | Second purge. Support step simulated. Verification reported clean, but had run in the wrong directory (F9) |
| 04:57:36 | Verification repeated against the server: clean. **T0 + 5 min 54 s** |

#### Timings

The first pass took 5 min 54 s from the push to a verified clean server.
3 min 26 s of that passed between the rewrite and the push, spent on F5, and
about 20 s went into two slips (a rewrite that had to be repeated, a
verification in the wrong directory). The scripted replay, 10 runs of the
final script on a 2-core Linux sandbox:

| Phase | Replay | What sets the time in a real incident |
|---|---|---|
| Detect | not measured | A person noticing, or the GitGuardian check if it flags the value (F1) |
| Revoke and rotate | paper step | The credential owner and the provider |
| Scope: mirror clone, scan of all history | 38 to 55 ms | Minutes |
| Contain: delete the branch | 8 to 9 ms | Minutes, plus the GitHub UI for text and logs |
| Purge: mirror clone and rewrite | 110 to 130 ms | Stopping automation and closing pull requests first |
| Purge: force-push | 20 to 27 ms | |
| GitHub Support | simulated | Unknown. No response-time commitment on the Free plan |
| Verify: new clone, all history | 40 to 50 ms | Minutes |
| Whole drill | 0.8 to 1.2 s | Detection and people, not git |

The git work is not the bottleneck. The targets in SECURITY.md are set by
when a person reads the report, and this exercise did not test that. The
[walk-through](#walk-through-for-the-maintainer) does.

#### Findings

Detection:

| # | Finding | Consequence |
|---|---|---|
| F1 | **Detection depends on one third-party check, and the exercise did not test it.** `.gitignore` stops `.env` and `.env.*`, not `billing_local.env` and not a schema file. GitHub secret scanning and push protection are not available for a private repository owned by a user account, and no workflow here looks for values. The GitGuardian GitHub App scans pull requests: every time one was opened or pushed to (35 times up to 06:10 UTC), it posted a check run within half a minute, and every one says "No secrets detected". The drill ran on a local stand-in, so whether the check flags the scenario's value, and who is alerted, is unknown. The 20 pushes to `main` or to a branch that had no pull request yet have no check run, and no rule makes a failed check block a merge | Time to detect is unknown: seconds if the check flags the value and the alert is read, unbounded if not. Actions 3, 4 and 9 |
| F2 | **A generic scanner sees half of it.** detect-secrets 1.5.0 flags the `.env` line and misses the same value under a schema `default:` or `example:` when it is prefixed hex or a human-chosen password: the key next to the value is the stage name, so only entropy can catch it. It does catch base64-like tokens and URLs with credentials there | The CI scan of #35 has to understand the schema; until then the gate lists those values for reading. Action 3 |
| F3 | **Fixing forward hides the leak.** After the second commit every ref tip scans clean, while the leak commit stays fetchable from the branch and from `refs/pull/1/head`. After the merge it was reachable from 7 refs | A3 scans history, not tips |

Containment and purge:

| # | Finding | Consequence |
|---|---|---|
| F4 | **Closing the pull request and deleting its branch remove nothing.** The pull-request ref keeps the commit | A1 comes first; A4 says what the residue is |
| F5 | **GitHub's documented purge under-counts.** With the plain clone the article prescribes, `changed-refs` listed no pull-request ref: 0 instead of 2 in the drill, and 0 instead of 6 in a local, unpushed rewrite of a clone of the real repository. git-filter-repo 2.47.0 records the ref list before it fetches `refs/pull/*`; a mirror clone has them from the start | A5 clones with `--mirror`. Action 8 |
| F6 | **The mirror push is all or nothing.** It deleted a branch that another session had pushed after the purge clone was taken, and it exits 1 because pull-request refs are read-only | A5: stop automation first, compare `git ls-remote` before pushing, expect the exit code |
| F7 | **Old clones undo the purge.** One `git pull` and `git push` from a clone taken earlier put the leak commit back on `main`. Here the old clones are the maintainer's own and every running agent session | A6: delete old clones; check old pull requests before merging |
| F8 | **The last step belongs to GitHub Support.** Only Support can drop a pull-request ref, it acts only when rotation is not enough, and the Free plan has no response time | Revocation is the containment; the purge is hygiene. The gate has a fallback |
| F9 | **Checks passed for the wrong reason.** A verification ran in the wrong directory and reported a clean result. When the blocks of this runbook were then run with faults injected, two of the first draft failed open: after a failed clone the purge went on in the current directory, and the text search matched nothing once the patterns file held two values | Every block now stops at the first error, uses absolute paths and prints what it scanned. Each check in the replay was made to fail once on purpose |

The tool and this repository (code read at `54aab50`, CI as on `main` at
`6432a0c`; the binary could not be built in the sandbox):

| # | Finding | Consequence |
|---|---|---|
| F10 | **`validate` prints the value it rejects.** A value that fails a `format:` check (url, boolean, integer, json, base64, hex) or an `enum` check is copied into the message, whether or not the secret is `sensitive`: `checker.rs` stores it in `got`, `format_issue` in `main.rs` prints it. It reaches the terminal, the JSON `detail` field and the `::error` lines of `--format github-actions`. The tutorial shows the output (`got 'not-a-url'`). A mistyped database URL in CI therefore puts its password in the log. This contradicts FR-CLI-12, FR-SEC-2, TRD §9 and SECURITY.md | High by the table above. Action 1. Until then: SECURITY.md, Known Gaps |
| F11 | **`list` prints a schema `default:` unmasked**, also for a `sensitive` secret, which is the default. `schema-reference.md` teaches a `default:` on a `sensitive: true` secret, and nothing checks what a `default:` or `example:` contains | Action 2 |
| F12 | **CI multiplies what a test prints.** A branch with an open pull request runs CI twice per push, and `scripts/ci_annotate.sh` copies failing-test output into annotations. Caches written by the workflow as it was before #59 hold all of `target/`; with `Swatinem/rust-cache` they hold dependencies only | A4 deletes the runs and caches of the branch |

Process:

| # | Finding | Consequence |
|---|---|---|
| F13 | **The reporting channel did not exist.** SECURITY.md named only GitHub private vulnerability reporting. That feature exists for public repositories only, must be switched on, and notifies the maintainer only with the right watch setting. There was no fallback | Fixed in SECURITY.md; gate steps 6 and 7 |
| F14 | **One responder, no inventory.** Nobody stands in for the maintainer, and no list said which credentials the project holds. The first inventory of this exercise was written from the files in the repository and missed what only GitHub's API shows: the GitGuardian app, noticed when it checked this exercise's own pull request, and the reach of the agent sessions' token | Roles and the inventory above. Action 5 |
| F15 | **The bug template invites pasted `validate` output**, which F10 can fill with a value. The templates hold issue-form YAML in `.md` files, and GitHub documents `.yml` for forms, so the form and its "I redacted all secret values" checkbox may not be shown. Not verified | Action 7 |

A side audit of the real repository, read-only, with the commands of the
gate, at 05:56 UTC: 21 refs (10 branches, 1 tag, 10 pull-request refs), 65
commits and 314 distinct file versions gave 41 scanner hits on 25 distinct
lines. The 62 texts (52 issues, 8 pull requests, 2 comments) and their 10
stored edit revisions gave 1 hit. Read one by one, all 26 lines are
placeholders, documentation examples, test vectors or prose that mentions a
keyword, and the 11 distinct `default:` and `example:` lines are harmless.
The 86 workflow runs and 18 caches were not inspected. This is a snapshot of
a repository that other sessions were pushing to; the gate repeats it.

#### Action items

| # | Action | Priority | Where it belongs |
|---|---|---|---|
| 1 | `validate`: never print the rejected value, in any output format; add a regression test (F10) | High: fix or mitigation within 14 days, and before publication | New issue (bug, area:security) |
| 2 | `list`: mask a `default:` on a sensitive secret. `check`: warn when a sensitive secret has a `default:`. Fix the example in `schema-reference.md` (F11) | Medium, before publication | New issue; related to #30 |
| 3 | Detection: the CI scan and the pre-commit hook read `default:` and `example:` and scan fixtures. Ignore `*.env` by default, with one explicit exception per fixture file (F1, F2) | Medium | #35, #33 |
| 4 | Run the [pre-publication gate](#pre-publication-gate) | Before publication | With the ADR-0011 gate |
| 5 | Confirm repository secrets, deploy keys and webhooks, and the apps installed on or authorised for the account; complete the inventory (F14) | Low, ten minutes | Maintainer |
| 6 | Timed [walk-through](#walk-through-for-the-maintainer) | Low, thirty minutes | Maintainer |
| 7 | Check that the issue templates render as forms; rename them to `.yml` if not (F15) | Low | New issue |
| 8 | Report F5 upstream: git-filter-repo (`changed-refs`), GitHub docs (plain clone) | Low | Upstream |
| 9 | Find out what the GitGuardian check catches and who is alerted: in a throw-away repository that has the app, open a pull request with the drill's two fixture files and a value shaped like a real key. Then decide whether the check joins `build-and-test` and `audit` as a required check in `scripts/branch-protection.json` (F1) | Medium, before publication | Maintainer |

#### Limits

- No person was timed. Detection, the decision to revoke and all
  communication were not exercised.
- No real credential was used. Revocation and the provider's logs were not
  exercised.
- The target was not GitHub. The stand-in models read-only pull-request refs
  and nothing else. Not exercised: the GitGuardian check, GitHub Support,
  cached views, the web UI, deleting runs, caches and comment revisions,
  notification e-mail.
- `secretweaver` was not run. F10 and F11 come from reading the code and from
  the output documented in the tutorial.

#### Walk-through for the maintainer

Start a timer and answer each inject before reading the runbook step. The
times replace the estimates above and confirm or change the targets in
SECURITY.md.

| # | Inject | Question | Step | Minutes |
|---|---|---|---|---|
| 1 | A pull request adds `tests/fixtures/schemas/billing.yaml` with a real-looking `default:`, and `tests/fixtures/env_files/billing_local.env`. CI is green | Did the GitGuardian check flag it, and did it reach you? Would you have noticed otherwise? Who owns the key, and how do you reach them? | A1 | |
| 2 | The author pushes "fix: remove real key from fixtures" | Is it gone? How do you check? | A3 | |
| 3 | The pull request was merged an hour ago and a release was tagged | Rewrite or not? What has to stop first? | A5 | |
| 4 | An agent session pushes a branch while you rewrite | What does your push do to it? | A5 | |
| 5 | A week later a pull request from an old clone is green and ready | Merge it? | A6 | |
| 6 | The key cannot be rotated and Support has not answered in five days | What now? | Gate | |

#### Replay

```bash
pip install git-filter-repo detect-secrets    # detect-secrets is optional
scripts/security-drill.sh
```

The script works in a temporary directory, never contacts the real remote,
and never prints the planted value. Exit status 0 means every step behaved
as recorded, 1 means a runbook assumption no longer holds, 2 means a setup
error.
