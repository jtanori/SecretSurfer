#!/usr/bin/env bash
# Security-response tabletop drill (BF-037 / #38): "secret value leaked in a PR".
#
# Replays the scenario from docs/engineering/security-response.md against a
# throw-away bare repository that stands in for GitHub. Its refs/pull/* are
# hidden from pushes (receive.hideRefs) to model GitHub's read-only
# pull-request refs, so a purge leaves the residue it would leave on GitHub.
#
# Hermetic: works in a temp dir, seeds from `git archive HEAD` (no history, no
# remotes), ignores your git config, never touches the network or the real
# origin. The planted value is random, generated per run, and never printed.
#
# Usage:    scripts/security-drill.sh [--keep]
# Requires: bash, git, git-filter-repo >= 2.47 (pip or brew: git-filter-repo)
# Optional: detect-secrets (adds a "would a generic scanner catch it" check)
#
# Exit status: 0 when every step the runbook relies on behaved as documented,
# 1 when one did not (fix the runbook before trusting it), 2 on setup error.

# The check helpers below are called through expect/expect_not and the EXIT trap.
# shellcheck disable=SC2329

set -euo pipefail

KEEP=0
case ${1:-} in
  "") ;;
  --keep) KEEP=1 ;; # keep the temp dir (it contains the planted value)
  *)
    echo "usage: $0 [--keep]" >&2
    exit 2
    ;;
esac

REPO_ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
SEED_REV=$(git -C "$REPO_ROOT" rev-parse --short HEAD)

# `-h`, not `--help`: git turns `--help` into a man-page lookup.
if ! git filter-repo -h 2>/dev/null | grep -q -- '--sensitive-data-removal'; then
  echo "git-filter-repo >= 2.47 is required (pip install git-filter-repo)" >&2
  exit 2
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/secretweaver-drill.XXXXXX")
cleanup() { if [ "$KEEP" = 1 ]; then echo "kept: $WORK"; else rm -rf "$WORK"; fi; }
trap cleanup EXIT
# A command that fails outside a check is a broken drill, not a finding.
set -E
trap 'if [ "$BASH_SUBSHELL" = 0 ]; then echo "drill aborted: unexpected failure at line $LINENO" >&2; exit 2; fi' ERR
git -C "$REPO_ROOT" archive HEAD >"$WORK/seed.tar" # last use of the real repo

export HOME="$WORK/home" XDG_CONFIG_HOME="$WORK/home/.config"
export GIT_CONFIG_GLOBAL="$HOME/.gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0
mkdir -p "$HOME"
git config --global user.name "Drill"
git config --global user.email "drill@example.invalid"
git config --global init.defaultBranch main
git config --global advice.detachedHead false
git config --global pull.rebase false
umask 077

SERVER="$WORK/github.git"     # stand-in for github.com/<owner>/<repo>
PATTERNS="$WORK/patterns.txt" # the leaked value lives here, never in argv
FAILED=0
PR_COUNT=0
ROWS=()

now_ms() {
  if [ -n "${EPOCHREALTIME:-}" ]; then
    local t=${EPOCHREALTIME/[.,]/}
    echo "${t:0:13}"
  else
    echo "$(($(date +%s) * 1000))" # bash < 5: one-second resolution
  fi
}
T_START=$(now_ms)
T_PHASE=$T_START
say() { printf '\n== %s\n' "$*"; }
note() { printf '   %s\n' "$*"; }
phase_done() { # record how long the response phase that just ended took
  local t
  t=$(now_ms)
  ROWS+=("$1|$((t - T_PHASE))")
  T_PHASE=$t
}
# expect / expect_not <description> <command...>: a behaviour the runbook
# depends on. A miss fails the drill.
expect() {
  local what=$1
  shift
  if "$@" >/dev/null 2>&1; then
    note "ok    $what"
  else
    note "FAIL  $what"
    FAILED=1
  fi
}
expect_not() {
  local what=$1
  shift
  if "$@" >/dev/null 2>&1; then
    note "FAIL  $what"
    FAILED=1
  else
    note "ok    $what"
  fi
}

# Every commit of repo $1 whose tree contains the value, oldest first (A3).
history_hits() {
  local c
  for c in $(git -C "$1" rev-list --all --reverse); do
    if git -C "$1" grep -q -F -f "$PATTERNS" "$c" -- 2>/dev/null; then echo "$c"; fi
  done
}
# Does any commit reachable from the refs of repo $1 contain the value?
history_dirty() {
  local c
  for c in $(git -C "$1" rev-list --all); do
    if git -C "$1" grep -q -F -f "$PATTERNS" "$c" -- 2>/dev/null; then return 0; fi
  done
  return 1
}
# Does any ref *tip* of repo $1 contain the value?
tips_dirty() {
  local r
  for r in $(git -C "$1" for-each-ref --format='%(objectname)'); do
    if git -C "$1" grep -q -F -f "$PATTERNS" "$r" -- 2>/dev/null; then return 0; fi
  done
  return 1
}
server_refs_with() { git -C "$SERVER" for-each-ref --contains "$1" --format='%(refname)'; }
# The purge as the runbook prescribes it (A5): snapshot the server's refs,
# then rewrite in a new mirror clone...
purge_rewrite() {
  local dir=$1
  git ls-remote "$SERVER" >"$dir.before" || return 1
  git clone -q --no-local --mirror "$SERVER" "$dir" || return 1
  git -C "$dir" filter-repo --sensitive-data-removal --replace-text "$PATTERNS" >"$dir.log" 2>&1 || return 1
  PR_COUNT=$(grep -c '^refs/pull/.*/head$' "$dir/filter-repo/changed-refs" || true)
}
# ...check that nobody pushed since that snapshot...
server_unchanged() {
  local now
  now=$(git ls-remote "$SERVER") || return 1
  [ "$now" = "$(cat "$1.before")" ]
}
# ...then force-push the mirror. Only pull-request refs may be rejected.
purge_push() {
  local dir=$1 other
  git -C "$dir" push --force --mirror origin >"$dir.push" 2>&1 || true # exits 1: PR refs
  grep -q 'forced update' "$dir.push" || return 1
  other=$(grep '\[remote rejected\]' "$dir.push" | grep -v ' refs/pull/' || true)
  [ -z "$other" ]
}

say "Setup (git $(git --version | cut -d' ' -f3), seed: tree of $SEED_REV)"
git init -q --bare "$SERVER"
git -C "$SERVER" config receive.hideRefs refs/pull
git init -q "$WORK/seed"
tar -xf "$WORK/seed.tar" -C "$WORK/seed"
git -C "$WORK/seed" add -A
git -C "$WORK/seed" commit -q -m "chore: seed"
git -C "$WORK/seed" tag -a v0.1.0 -m v0.1.0
git -C "$WORK/seed" push -q "$SERVER" main v0.1.0

CANARY="swdrill_$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
printf '%s\n' "$CANARY" >"$PATTERNS"

say "T0  A PR adds a schema fixture with a real default: plus the *.env it was tested with"
C="$WORK/contributor"
LEAKED_FILES="tests/fixtures/env_files/billing_local.env tests/fixtures/schemas/billing.yaml"
git clone -q --no-local "$SERVER" "$C"
git -C "$C" checkout -q -b arena/drill-billing
cat >"$C/tests/fixtures/schemas/billing.yaml" <<EOF
version: "1"
project:
  name: "billing-fixture"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  BILLING_API_KEY:
    description: "Billing provider API key"
    required: [local]
    sensitive: true
    default:
      local: "$CANARY"
EOF
printf 'BILLING_API_KEY=%s\n' "$CANARY" >"$C/tests/fixtures/env_files/billing_local.env"
unset CANARY
for f in $LEAKED_FILES; do
  if git -C "$C" check-ignore -q "$f"; then note "ok    .gitignore stops $f"; else note "GAP   .gitignore does not stop $f"; fi
done
if command -v detect-secrets >/dev/null 2>&1; then
  for f in $LEAKED_FILES; do
    scan=$(cd "$C" && detect-secrets scan "$f" 2>/dev/null || true)
    case $scan in
      *'"line_number"'*) note "ok    detect-secrets flags $f" ;;
      *) note "GAP   detect-secrets misses $f" ;;
    esac
  done
fi
git -C "$C" add -A
git -C "$C" commit -q -m "test: add billing provider fixtures"
LEAK=$(git -C "$C" rev-parse HEAD)
git -C "$C" push -q origin arena/drill-billing
git -C "$SERVER" update-ref refs/pull/1/head "$LEAK" # GitHub opens PR #1

say "Inject: the author 'fixes forward' with a second commit"
sed -i.bak 's/^      local: .*/      local: "changeme"/' "$C/tests/fixtures/schemas/billing.yaml"
rm -f "$C/tests/fixtures/schemas/billing.yaml.bak"
printf 'BILLING_API_KEY=changeme\n' >"$C/tests/fixtures/env_files/billing_local.env"
git -C "$C" commit -q -am "fix: remove real key from fixtures"
git -C "$C" push -q origin arena/drill-billing
git -C "$SERVER" update-ref refs/pull/1/head "$(git -C "$C" rev-parse HEAD)"
expect_not "every ref tip scans clean after the fix-forward" tips_dirty "$SERVER"
expect "the value is still in history" history_dirty "$SERVER"

say "Inject: PR #1 is merged; a tag, another PR branch and a stale clone follow"
M="$WORK/merger"
git clone -q --no-local "$SERVER" "$M"
git -C "$M" merge -q --no-ff -m "Merge pull request #1" origin/arena/drill-billing
git -C "$M" tag -a v0.2.0 -m v0.2.0
git -C "$M" push -q origin main v0.2.0
git -C "$M" checkout -q -b arena/drill-other
echo "unrelated" >"$M/OTHER.md"
git -C "$M" add OTHER.md
git -C "$M" commit -q -m "feat: unrelated work"
git -C "$M" push -q origin arena/drill-other
git -C "$SERVER" update-ref refs/pull/2/head "$(git -C "$M" rev-parse HEAD)" # open PR #2
git clone -q --no-local "$SERVER" "$WORK/stale"
note "refs holding the leak commit: $(server_refs_with "$LEAK" | tr '\n' ' ')"

say "Respond 1/5  Revoke and rotate at the provider (paper step: a drill has nothing to revoke)"
T_PHASE=$(now_ms)

say "Respond 2/5  Scope: which commits, files and refs (mirror clone, all history)"
R="$WORK/scope.git"
git clone -q --no-local --mirror "$SERVER" "$R"
HITS=$(history_hits "$R")
expect "the history scan finds the leak commit and nothing else" test "$HITS" = "$LEAK"
note "files: $(git -C "$R" grep -l -F -f "$PATTERNS" "$LEAK" -- | cut -d: -f2- | tr '\n' ' ')"
note "refs:  $(git -C "$R" for-each-ref --contains "$LEAK" --format='%(refname)' | tr '\n' ' ')"
phase_done "Scope (mirror clone, scan all history)"

say "Respond 3/5  Contain: close the PR, delete its branch"
git -C "$M" push -q origin --delete arena/drill-billing
expect "deleting the branch does not remove the value" test -n "$(server_refs_with "$LEAK")"
phase_done "Contain (delete the PR branch)"

say "Respond 4/5  Purge: mirror clone, filter-repo, force-push"
expect "history rewritten in a mirror clone" purge_rewrite "$WORK/purge.git"
# Support asks for this number. A non-mirror clone reports 0 (filter-repo 2.47).
expect "changed-refs counts both affected pull requests" test "$PR_COUNT" = 2
expect "pre-push guard passes while nobody else has pushed" server_unchanged "$WORK/purge.git"
note "first changed commit: $(cut -d' ' -f1 "$WORK/purge.git/filter-repo/first-changed-commits" | tr '\n' ' ')"
phase_done "Purge 1/2 (mirror clone, rewrite)"

say "Inject: another session pushes a branch while the purge is running"
git -C "$M" checkout -q -b arena/drill-bystander main
echo "work" >"$M/BYSTANDER.md"
git -C "$M" add BYSTANDER.md
git -C "$M" commit -q -m "feat: pushed while the purge was running"
git -C "$M" push -q origin arena/drill-bystander
expect_not "pre-push guard catches the push made mid-purge" server_unchanged "$WORK/purge.git"
T_PHASE=$(now_ms)
expect "force-push is rejected for refs/pull/* only" purge_push "$WORK/purge.git"
expect_not "guard ignored: the mirror push deletes the branch pushed mid-purge" git -C "$SERVER" rev-parse -q --verify refs/heads/arena/drill-bystander
# GitHub moves the head ref of an *open* PR when its branch is force-pushed.
git -C "$SERVER" update-ref refs/pull/2/head "$(git -C "$SERVER" rev-parse refs/heads/arena/drill-other)"
phase_done "Purge 2/2 (force-push)"

say "Respond 5/5  Verify from a new clone"
git clone -q --no-local "$SERVER" "$WORK/verify-heads"
expect_not "branches and tags are clean" history_dirty "$WORK/verify-heads"
expect "closed PR #1 still serves the value (refs/pull/1/head)" test "$(server_refs_with "$LEAK")" = "refs/pull/1/head"
phase_done "Verify (new clone, scan all history)"

say "Inject: the stale clone commits, pulls and pushes"
S="$WORK/stale"
echo "notes" >"$S/NOTES.md"
git -C "$S" add NOTES.md
git -C "$S" commit -q -m "docs: notes from a stale clone"
git -C "$S" pull -q --no-edit origin main
git -C "$S" push -q origin main
expect "an ordinary pull + push puts the value back on main" git -C "$SERVER" merge-base --is-ancestor "$LEAK" refs/heads/main
T_PHASE=$(now_ms)
expect "second rewrite succeeds" purge_rewrite "$WORK/purge2.git"
expect "second force-push succeeds" purge_push "$WORK/purge2.git"
phase_done "Purge again after the recontamination"

say "GitHub Support (simulated): dereference closed PR #1 and garbage-collect"
git -C "$SERVER" update-ref -d refs/pull/1/head
git -C "$SERVER" reflog expire --expire=now --all
git -C "$SERVER" gc -q --prune=now
expect_not "the leak commit is gone from the server" git -C "$SERVER" cat-file -e "$LEAK"
git clone -q --no-local --mirror "$SERVER" "$WORK/verify-all.git"
expect_not "no commit in a new mirror clone contains the value" history_dirty "$WORK/verify-all.git"

say "Mechanical timings on this machine (no human, no provider console, no GitHub Support)"
printf '   | %-48s | %8s |\n' "Phase" "ms"
printf '   |%s|%s|\n' "--------------------------------------------------" "----------"
for row in "${ROWS[@]}"; do printf '   | %-48s | %8s |\n' "${row%|*}" "${row#*|}"; done
printf '   | %-48s | %8s |\n' "Whole drill, setup to last check" "$(($(now_ms) - T_START))"

if [ "$FAILED" = 0 ]; then
  say "Drill passed: the steps the runbook relies on behaved as documented."
else
  say "Drill FAILED: at least one runbook assumption no longer holds (see FAIL above)."
fi
exit "$FAILED"
