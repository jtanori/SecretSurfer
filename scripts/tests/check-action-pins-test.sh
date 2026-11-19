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

[ "$FAIL" -eq 0 ] && printf 'PASS: action-pin fixtures\n' || printf 'FAIL: action-pin fixtures\n'
exit "$FAIL"
