#!/usr/bin/env bash
# SW-08 release-workflow gate test (plan §6, round-6 named acceptance test).
#
# Asserts that .github/workflows/release.yml is a build-and-upload-only
# workflow: it performs `gh release upload` and NOTHING that creates,
# publishes or undrafts a release, and the upload is bracketed by fail-closed
# isDraft guards. The committed release.yml must be exactly a fresh
# `cargo dist generate-ci` output with release-workflow-gate.patch applied.
#
# Modes:
#   - Always: the upload-only / guard / ordering assertions run against the
#     committed release.yml and against the patch file (red-first proof: on
#     the pre-patch tree these fail — the undraft command is present).
#   - With cargo-dist available (PATH `cargo-dist`, `cargo dist`, or $DIST_BIN):
#     regenerate into a scratch checkout, apply the patch (failure = test
#     failure), assert upload-only on the result, and require it byte-identical
#     to the committed release.yml. Set REQUIRE_DIST=1 to fail when the tool
#     is unavailable (CI does; local runs may skip).
#
# Regeneration procedure (documented): cargo dist generate-ci && git apply release-workflow-gate.patch
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RELEASE_YML="$ROOT/.github/workflows/release.yml"
PATCH="$ROOT/release-workflow-gate.patch"
FAIL=0
say()  { printf '%s\n' "$*"; }
ok()   { say "ok    $*"; }
bad()  { say "FAIL  $*"; FAIL=1; }

[ -f "$RELEASE_YML" ] || { bad "missing $RELEASE_YML"; exit 1; }
[ -f "$PATCH" ]       || { bad "missing $PATCH"; exit 1; }

# ---- upload-only + guard assertions -------------------------------------
check_upload_only() { # <file> <label>
  local f="$1" label="$2"
  grep -q 'gh release upload' "$f" \
    && ok "$label: gh release upload present" \
    || bad "$label: gh release upload missing"
  if grep -qE 'gh release (create|edit|publish)' "$f"; then
    bad "$label: release create/edit/publish command present"
  else
    ok "$label: no release create/edit/publish command"
  fi
  if grep -q -- '--draft=false' "$f"; then
    bad "$label: --draft=false (undraft) present"
  else
    ok "$label: no --draft=false undraft"
  fi
  local guards first second up
  guards=$(grep -c 'json isDraft' "$f")
  [ "$guards" -ge 2 ] \
    && ok "$label: both isDraft guards present ($guards)" \
    || bad "$label: need both isDraft guards (found $guards)"
  first=$(grep -n 'json isDraft' "$f" | head -1 | cut -d: -f1)
  second=$(grep -n 'json isDraft' "$f" | tail -1 | cut -d: -f1)
  up=$(grep -n 'gh release upload' "$f" | head -1 | cut -d: -f1)
  if [ -n "$first" ] && [ -n "$second" ] && [ -n "$up" ] \
     && [ "$first" -lt "$up" ] && [ "$up" -lt "$second" ]; then
    ok "$label: isDraft guards bracket the upload"
  else
    bad "$label: isDraft guards must bracket the upload (before=$first upload=$up after=$second)"
  fi
}

say "== committed release.yml =="
check_upload_only "$RELEASE_YML" "committed"

say "== release-workflow-gate.patch =="
grep -q 'gh release edit' "$PATCH" \
  && ok "patch records the struck undraft command" \
  || bad "patch no longer records the struck undraft command"
grep -q 'json isDraft' "$PATCH" \
  && ok "patch adds the isDraft guards" \
  || bad "patch does not add the isDraft guards"

# ---- regeneration + byte-identity (needs cargo-dist) --------------------
DIST_BIN="${DIST_BIN:-}"
if [ -z "$DIST_BIN" ]; then
  if command -v cargo-dist >/dev/null 2>&1; then
    DIST_BIN=cargo-dist
  elif command -v cargo >/dev/null 2>&1 && cargo dist --version >/dev/null 2>&1; then
    DIST_BIN="cargo dist"
  fi
fi

if [ -n "$DIST_BIN" ]; then
  say "== regenerate with: $DIST_BIN =="
  SCRATCH="$(mktemp -d)"
  trap 'rm -rf "$SCRATCH"' EXIT
  git -C "$ROOT" archive HEAD | tar -x -C "$SCRATCH"
  if (cd "$SCRATCH" && $DIST_BIN generate-ci >/dev/null 2>&1); then
    ok "cargo dist generate-ci produced output"
    if (cd "$SCRATCH" && git apply "$PATCH" 2>/dev/null) || (cd "$SCRATCH" && patch -p1 --silent < "$PATCH"); then
      ok "release-workflow-gate.patch applies to fresh output"
    else
      bad "release-workflow-gate.patch FAILS to apply to fresh generate-ci output"
    fi
    check_upload_only "$SCRATCH/.github/workflows/release.yml" "regenerated+patched"
    if cmp -s "$SCRATCH/.github/workflows/release.yml" "$RELEASE_YML"; then
      ok "committed release.yml is byte-identical to patched generate-ci output"
    else
      bad "committed release.yml DIFFERS from patched generate-ci output (regenerate: cargo dist generate-ci && git apply release-workflow-gate.patch)"
    fi
  else
    bad "cargo dist generate-ci failed"
  fi
else
  if [ "${REQUIRE_DIST:-0}" = "1" ]; then
    bad "cargo-dist unavailable and REQUIRE_DIST=1 (set DIST_BIN or install cargo-dist 0.22.0)"
  else
    say "skip  regeneration/byte-identity checks (cargo-dist unavailable; set REQUIRE_DIST=1 to enforce)"
  fi
fi

[ "$FAIL" -eq 0 ] && say "PASS: release-workflow gate" || say "FAIL: release-workflow gate ($FAIL)"
exit "$FAIL"
