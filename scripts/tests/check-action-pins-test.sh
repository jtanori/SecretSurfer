#!/usr/bin/env bash
# SW-09 fixture test for scripts/check-action-pins.sh (plan §6: fixtures).
#
# A valid SHA beginning with a digit and one beginning with a letter pass;
# `@v4`, `@main`, a short hash and an unpinned external ref fail; `./...` passes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
LINT="$ROOT/scripts/check-action-pins.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/.github/workflows"
WF="$TMP/.github/workflows/fixture.yml"
FAIL=0

check() { # <expect: pass|fail> <label> <uses-line>
  printf 'on: push\njobs:\n  x:\n    runs-on: ubuntu-24.04\n    steps:\n      %s\n' "$3" > "$WF"
  if bash "$LINT" "$TMP" >/dev/null 2>&1; then got=pass; else got=fail; fi
  if [ "$got" = "$1" ]; then
    printf 'ok    %s (%s)\n' "$2" "$3"
  else
    printf 'FAIL  %s: expected %s, got %s (%s)\n' "$2" "$1" "$got" "$3"
    FAIL=1
  fi
}

check pass "SHA beginning with a digit"      '- uses: some/action@0123456789abcdef0123456789abcdef01234567 # v1'
check pass "SHA beginning with a letter"    '- uses: some/action@abcdef0123456789abcdef0123456789abcdef01 # v2'
check pass "local ./ reference"             '- uses: ./.github/workflows/reusable.yml'
check fail "tag ref @v4"                    '- uses: actions/checkout@v4'
check fail "branch ref @main"               '- uses: some/action@main'
check fail "short hash"                     '- uses: some/action@0123456789abcdef'
check fail "unpinned external ref"          '- uses: some/action'

# ── Review #122 F5: the version comment must name a tag at the pinned SHA ──
# VERIFY_PINS=1 compares the `# v…` comment against the set of tags that
# point at the pinned ref. A stub `gh` supplies the tag sets, so the fixture
# stays hermetic.

mkdir -p "$TMP/bin"
cat > "$TMP/bin/gh" <<'STUB'
#!/usr/bin/env bash
# Stub for `gh api <path> …`: answers the three queries the lint makes.
case "$2" in
  *'/commits/'*)
    sha="${2##*commits/}"
    [ "$sha" = "$STUB_OK_SHA" ] || exit 1
    printf '%s\n' "$sha"
    ;;
  *'/tags')
    cat "$STUB_TAGS_FILE"
    ;;
  *'/branches/'*)
    printf '%s\n' "${STUB_BRANCH_SHA:-}"
    ;;
  *) exit 1 ;;
esac
STUB
chmod +x "$TMP/bin/gh"

SHA40="0123456789abcdef0123456789abcdef01234567"

check_v() { # <expect: pass|fail> <label> <uses-line> <tags-at-ref...>
  local expect="$1" label="$2" line="$3"
  printf 'on: push\njobs:\n  x:\n    runs-on: ubuntu-24.04\n    steps:\n      %s\n' "$line" > "$WF"
  shift 3
  printf '%s\n' "$@" > "$TMP/tags"
  if STUB_OK_SHA="$SHA40" STUB_TAGS_FILE="$TMP/tags" STUB_BRANCH_SHA="${STUB_BRANCH_SHA:-}" \
      PATH="$TMP/bin:$PATH" \
      VERIFY_PINS=1 bash "$LINT" "$TMP" >/dev/null 2>&1; then got=pass; else got=fail; fi
  if [ "$got" = "$expect" ]; then
    printf 'ok    %s (%s)\n' "$label" "$line"
  else
    printf 'FAIL  %s: expected %s, got %s (%s)\n' "$label" "$expect" "$got" "$line"
    FAIL=1
  fi
}

check_v pass "verified: comment names a tag at the pinned SHA" \
  "- uses: some/action@$SHA40 # v7.0.2" "v7.0.2"
check_v fail "verified: comment is a tag of the repo but NOT at the pinned SHA" \
  "- uses: some/action@$SHA40 # v4" "v7.0.2"
check_v fail "verified: comment names no tag at the pinned SHA" \
  "- uses: some/action@$SHA40 # v7.0.2" ""
check_v fail "verified: a missing comment fails (the comment carries the meaning)" \
  "- uses: some/action@$SHA40"
STUB_BRANCH_SHA="$SHA40"
check_v pass "verified: branch comment matches the branch head" \
  "- uses: some/action@$SHA40 # stable"
STUB_BRANCH_SHA="fedcba9876543210fedcba9876543210fedcba98"
check_v fail "verified: branch comment names a branch at a different commit" \
  "- uses: some/action@$SHA40 # stable"
STUB_BRANCH_SHA=""

[ "$FAIL" -eq 0 ] && printf 'PASS: action-pin fixtures (incl. comment verification)\n' || printf 'FAIL: action-pin fixtures\n'
exit "$FAIL"
