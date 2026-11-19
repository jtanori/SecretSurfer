#!/usr/bin/env bash
# SW-09 action-pin lint (plan §6).
#
# Every external `uses:` in .github/workflows/*.yml must be pinned to a full
# 40-hex commit SHA (the version is kept as a trailing comment). Tags,
# branches, short hashes and unpinned refs fail. Local `uses: ./...`
# references are allowed — they cannot be SHA-pinned and reference this
# repository's own files. The ref validated is the part after the FINAL `@`.
#
# Usage: bash scripts/check-action-pins.sh [root]   (default: repository root)
set -euo pipefail

ROOT="${1:-.}"
WF_DIR="$ROOT/.github/workflows"
FAIL=0
say() { printf '%s\n' "$*"; }

[ -d "$WF_DIR" ] || { say "FAIL  no workflow directory at $WF_DIR"; exit 1; }

while IFS= read -r hit; do
  [ -n "$hit" ] || continue
  file="${hit%%:*}"
  rest="${hit#*:}"
  line_no="${rest%%:*}"
  content="${rest#*:}"
  # strip everything before `uses:`, then trailing comment and whitespace
  value="${content#*uses:}"
  value="${value%% #*}"
  value="$(printf '%s' "$value" | tr -d ' "' )"
  if [ -z "$value" ]; then
    say "FAIL  $file:$line_no  empty uses: value"
    FAIL=1
    continue
  fi
  case "$value" in
    ./*)
      # local reference — allowed (cannot be SHA-pinned)
      continue
      ;;
  esac
  case "$value" in
    *@*)
      ref="${value##*@}"
      ;;
    *)
      say "FAIL  $file:$line_no  unpinned external ref (no @): $value"
      FAIL=1
      continue
      ;;
  esac
  if printf '%s' "$ref" | grep -qE '^[0-9a-f]{40}$'; then
    continue
  fi
  say "FAIL  $file:$line_no  ref '$ref' is not a full 40-hex commit SHA: $value"
  FAIL=1
done < <(grep -rn --include='*.yml' --include='*.yaml' 'uses:' "$WF_DIR" || true)

# ── provenance (optional, network) ──────────────────────────────────────
# A 40-hex string is not a commit. `VERIFY_PINS=1` additionally resolves every
# external ref against the GitHub API so a typo'd or fabricated SHA fails
# instead of sailing through the regex (PR #116 review F10). Off by default:
# the CI lint step and the unit test stay hermetic; the supply-chain job runs
# the verifying mode where network is available.
if [ "${VERIFY_PINS:-0}" = "1" ]; then
  command -v gh >/dev/null || { say "FAIL  VERIFY_PINS=1 but gh is unavailable"; exit 1; }
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    file="${hit%%:*}"; rest="${hit#*:}"; line_no="${rest%%:*}"
    value="$(printf '%s' "${rest#*:}" | sed 's/.*uses:[[:space:]]*//; s/[[:space:]].*//' | tr -d '\"')"
    case "$value" in ./*) continue ;; esac
    ref="${value##*@}"; repo="${value%@*}"
    case "$repo" in */*) ;; *) continue ;; esac
    if gh api "repos/$repo/commits/$ref" --jq .sha >/dev/null 2>&1; then
      say "ok    $file:$line_no  $repo@$ref resolves"
    else
      say "FAIL  $file:$line_no  $repo@$ref does NOT resolve to a commit"
      FAIL=1
    fi
    # SW-09 comment check (PR #122 review F5, round 3): the version comment
    # is the only human-readable meaning of the SHA, so every external pin
    # must carry one and it must name a ref of $repo that points at the
    # pinned SHA. `v…` tokens are checked against the tags at the ref
    # (tags-list .commit.sha is the peeled commit); any other token (e.g.
    # dtolnay's moving `stable`/`nightly` branches) is checked against the
    # branch head with equality — branch heads move, so membership is
    # meaningless and a missing comment is a failure, not a skip.
    comment="$(printf '%s' "${rest#*:}" | sed -n 's/.*# *\([^ ]*\).*/\1/p')"
    if [ -z "$comment" ]; then
      say "FAIL  $file:$line_no  external pin carries no version/ref comment"
      FAIL=1
    elif printf '%s' "$comment" | grep -qx 'v.*'; then
      at_ref="$(gh api "repos/$repo/tags" --paginate --jq ".[] | select(.commit.sha==\"$ref\") | .name" 2>/dev/null || true)"
      if printf '%s\n' "$at_ref" | grep -qx "$comment"; then
        say "ok    $file:$line_no  comment $comment is a tag at the pinned SHA"
      else
        say "FAIL  $file:$line_no  comment '$comment' is not a tag of $repo pointing at $ref"
        FAIL=1
      fi
    else
      head_sha="$(gh api "repos/$repo/branches/$comment" --jq '.commit.sha' 2>/dev/null || true)"
      if [ -n "$head_sha" ] && [ "$head_sha" = "$ref" ]; then
        say "ok    $file:$line_no  comment '$comment' is the branch head at the pinned SHA"
      else
        say "FAIL  $file:$line_no  branch '$comment' of $repo does not point at $ref (head: ${head_sha:-missing})"
        FAIL=1
      fi
    fi
  done < <(grep -rn --include='*.yml' --include='*.yaml' 'uses:' "$WF_DIR" || true)
fi

if [ "$FAIL" -eq 0 ]; then
  say "PASS: every external uses: ref is a full 40-hex commit SHA (local ./ refs allowed)"
  [ "${VERIFY_PINS:-0}" = "1" ] && say "PASS: every external uses: ref resolves to a real commit (verified)"
fi
exit "$FAIL"
