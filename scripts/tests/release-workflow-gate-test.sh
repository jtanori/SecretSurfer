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
#   - With cargo-dist available (PATH `cargo-dist`, `cargo dist`, or $DIST_BIN
#     pointing to the cargo-dist executable): regenerate into a scratch
#     checkout, apply the patch (failure = test
#     failure), assert upload-only on the result, and require it byte-identical
#     to the committed release.yml. Set REQUIRE_DIST=1 to fail when the tool
#     is unavailable (CI does; local runs may skip).
#
# Regeneration: in an isolated checkout, temporarily set allow-dirty = [] in
# dist-workspace.toml, run cargo dist generate-ci, then apply the patch. This
# script does that in its scratch tree; it never rewrites the real config.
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
  # Publishing through the REST API never spells `gh release edit`; catch it.
  if grep -qE 'gh api.*releases.*(draft=false|-F draft|--field draft|-f draft)' "$f"; then
    bad "$label: REST release edit (gh api ... draft=false) present"
  else
    ok "$label: no REST release edit (gh api ... draft=false)"
  fi
  # Only *executable* lines count: a guard that is commented out is not a
  # guard. Without this filter, commenting out the post-upload guard kept the
  # test green (PR #116 review F3). `code` = file minus full-line comments.
  local code live_guards guards first second up
  code=$(grep -vE '^[[:space:]]*#' "$f")
  live_guards=$(printf '%s\n' "$code" | grep -c 'json isDraft' || true)
  guards=$(grep -c 'json isDraft' "$f")
  [ "$live_guards" -ge 2 ] \
    && ok "$label: both isDraft guards present, executable ($live_guards)" \
    || bad "$label: need both isDraft guards as executable lines (found $live_guards live of $guards)"
  first=$(printf '%s\n' "$code" | grep -n 'json isDraft' | head -1 | cut -d: -f1)
  second=$(printf '%s\n' "$code" | grep -n 'json isDraft' | tail -1 | cut -d: -f1)
  up=$(printf '%s\n' "$code" | grep -n 'gh release upload' | tail -1 | cut -d: -f1)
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

# ---- PR #122 review F6: digest verification stays fail-closed -----------
# download-artifact >= v8 verifies artifact digests (`digest-mismatch`
# defaults to `error`) and still extracts archives (`skip-decompress`
# defaults to false). Neither may be relaxed silently — a digest failure is
# an infrastructure fault to investigate, not a retry-exhaustion to work
# around (see dist-workspace.toml provenance block).
if grep -nE 'skip-decompress:[[:space:]]*true' "$RELEASE_YML" >/dev/null 2>&1; then
  bad "release.yml sets skip-decompress: true (archive extraction disabled)"
else
  ok "release.yml never sets skip-decompress: true"
fi
if grep -nE 'digest-mismatch:' "$RELEASE_YML" \
    | grep -vE 'digest-mismatch:[[:space:]]*['\''"]?error['\''"]?[[:space:]]*$' >/dev/null 2>&1; then
  bad "release.yml relaxes digest-mismatch (must stay 'error' or unset)"
else
  ok "release.yml keeps digest-mismatch fail-closed (error or unset)"
fi

# ---- regeneration + byte-identity (needs cargo-dist) --------------------
DIST_COMMAND=()
DIST_AVAILABLE=0
if [ -n "${DIST_BIN:-}" ]; then
  # A Cargo subcommand binary expects `dist` as its first argument.
  # Keep the executable as one array element, even if its path has spaces.
  if [ "$DIST_BIN" = "cargo dist" ]; then
    DIST_COMMAND=(cargo dist) # backwards-compatible explicit command
  else
    DIST_COMMAND=("$DIST_BIN" dist)
  fi
  DIST_AVAILABLE=1
elif command -v cargo-dist >/dev/null 2>&1; then
  DIST_COMMAND=(cargo-dist dist)
  DIST_AVAILABLE=1
elif command -v cargo >/dev/null 2>&1 && cargo dist --version >/dev/null 2>&1; then
  DIST_COMMAND=(cargo dist)
  DIST_AVAILABLE=1
fi

if [ "$DIST_AVAILABLE" -eq 1 ]; then
  say "== regenerate with: ${DIST_COMMAND[*]} =="
  SCRATCH="$(mktemp -d)"
  trap 'rm -rf "$SCRATCH"' EXIT
  # cargo-dist resolves the GitHub repo from git (WorkspaceGraph::find_from_git
  # -> LocalRepo); `git archive` produces a tree with no .git, so generate-ci
  # would fail there. Give the scratch tree its own repository.
  if ! git -C "$ROOT" archive HEAD | tar -x -C "$SCRATCH"; then
    bad "could not archive HEAD for regeneration"
    exit "$FAIL"
  fi
  if ! git -C "$SCRATCH" init -q || ! git -C "$SCRATCH" add -A || \
     ! git -C "$SCRATCH" -c user.email=ci@example.invalid -c user.name=ci commit -qm scratch; then
    bad "could not prepare scratch checkout"
    exit "$FAIL"
  fi
  # The real config exempts CI from cargo-dist's unpatched-workflow check.
  # Temporarily remove only that exemption in the scratch copy, so this gate
  # actually regenerates CI and can verify the separately maintained patch.
  if ! python3 - "$SCRATCH/dist-workspace.toml" <<'PY'
import pathlib, sys
path = pathlib.Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
line = 'allow-dirty = ["ci"]\n'
if text.count(line) != 1:
    sys.exit("expected exactly one CI-only allow-dirty setting in the archived config")
path.write_text(text.replace(line, 'allow-dirty = []\n', 1), encoding="utf-8")
PY
  then
    bad "could not enable scratch CI regeneration"
    exit "$FAIL"
  fi
  if generate_output=$(cd "$SCRATCH" && "${DIST_COMMAND[@]}" generate-ci 2>&1); then
    ok "cargo dist generate-ci produced output"
    if (cd "$SCRATCH" && git apply --whitespace=nowarn "$PATCH"); then
      ok "release-workflow-gate.patch applies to fresh output"
    else
      bad "release-workflow-gate.patch FAILS to apply to fresh generate-ci output"
    fi
    check_upload_only "$SCRATCH/.github/workflows/release.yml" "regenerated+patched"
    if cmp -s "$SCRATCH/.github/workflows/release.yml" "$RELEASE_YML"; then
      ok "committed release.yml is byte-identical to patched generate-ci output"
    else
      bad "committed release.yml DIFFERS from patched generate-ci output (inspect the scratch-generation diff)"
      say "== committed vs regenerated+patched workflow =="
      diff -u "$RELEASE_YML" "$SCRATCH/.github/workflows/release.yml" || true
    fi
  else
    say "cargo dist generate-ci diagnostic:"
    printf '%s\n' "$generate_output"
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
