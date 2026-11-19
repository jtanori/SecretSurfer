#!/usr/bin/env bash
# secretweaver v0.2.0 — Vercel live checks 5a–5d (issue #8, AC6 runbook).
#
# Verifies live what PR #98 pinned in tests:
#   5a  F4 push keeps an existing `sensitive` record's type; F5 a gitBranch
#       record is never retargeted; the push updates the project-wide record.
#   5b  G1 pull deletes a stale `****` line; G3/H1 a real local value for a
#       withheld key survives; the warning names KEY (vercel).
#   5c  I1/J1/J2 empty, whitespace and padded-mask values are never written;
#       each skip names its reason. H2 an all-stub source exits 1.
#   5d  L2 an empty value is written on an env_file-only stage and refused
#       on a mixed stage.
#
# Usage (run against a THROWAWAY Vercel project — the script creates and
# deletes its own records, but use a scratch project):
#   cargo build --release --locked
#   VERCEL_TOKEN=... VERCEL_PROJECT_ID=prj_... [VERCEL_TEAM_ID=...] \
#     ./vercel-live-5a-5d.sh
# Every test key is prefixed SWLIVE_{RUNID}_ (unique per run); the script
# deletes ONLY the record ids it created in this run. Pre-existing SWLIVE_
# records are reported and preserved. The output
# below prints names, types and statuses only — paste it on issue #8.
set -euo pipefail

: "${VERCEL_TOKEN:?set VERCEL_TOKEN to a token with access to the project}"
: "${VERCEL_PROJECT_ID:?set VERCEL_PROJECT_ID to the target project id}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -z "${SW:-}" ]; then
  SW="$REPO_ROOT/target/release/secretweaver"
  echo "Building secretweaver (release)..."   # always: a stale binary is worse than a slow build
  (cd "$REPO_ROOT" && cargo build --release --locked)
fi
[ -x "$SW" ] || { echo "secretweaver binary not found at $SW" >&2; exit 2; }
SW="$(cd "$(dirname "$SW")" && pwd)/$(basename "$SW")"  # absolute — the script cd's into $WORK
command -v curl >/dev/null || { echo "curl is required" >&2; exit 2; }
command -v jq   >/dev/null || { echo "jq is required"   >&2; exit 2; }

API="https://api.vercel.com"
TEAM_Q="${VERCEL_TEAM_ID:+&teamId=$VERCEL_TEAM_ID}"  # appended after an existing ?query
TEAM_P="${VERCEL_TEAM_ID:+?teamId=$VERCEL_TEAM_ID}"  # first query parameter
WORK="$(mktemp -d)"
PASS=0; FAIL=0

say()  { printf '%s\n' "$*"; }
ok()   { PASS=$((PASS+1)); say "PASS  $*"; }
bad()  { FAIL=$((FAIL+1)); say "FAIL  $*"; }
has()  { # has <file|-> <substring> <label>
  if grep -qF -- "$2" "${1:--}" 2>/dev/null; then ok "$3"; else bad "$3 (missing: $2)"; fi
}
hasnt() {
  if grep -qF -- "$2" "${1:--}" 2>/dev/null; then bad "$3 (found: $2)"; else ok "$3"; fi
}

# curl wrapper: vreq METHOD PATH [JSON-BODY] -> body on stdout, status in $CODE
vreq() {
  local m="$1" p="$2" body="${3:-}"
  local out="$WORK/resp.json"
  : > "$out"
  if [ -n "$body" ]; then
    CODE=$(curl -sS -o "$out" -w '%{http_code}' -X "$m" -H "Authorization: Bearer $VERCEL_TOKEN" \
      -H 'Content-Type: application/json' -d "$body" "$API$p")
  else
    CODE=$(curl -sS -o "$out" -w '%{http_code}' -X "$m" -H "Authorization: Bearer $VERCEL_TOKEN" "$API$p")
  fi
  if [ "$CODE" -ge 400 ] 2>/dev/null; then
    say "  (HTTP $CODE: $(jq -r '.error.message // .message // tostring' "$out" 2>/dev/null | head -c 300))" >&2
  fi
  cat "$out"
}

list_envs() { vreq GET "/v9/projects/$VERCEL_PROJECT_ID/env?decrypt=true$TEAM_Q" >/dev/null || true; cat "$WORK/resp.json"; }

rec_id()   { list_envs | jq -r --arg k "$1" --arg g "${2:-}" \
  '[.envs[] | select(.key==$k) | select((.gitBranch // "") == $g)] | .[0].id // empty'; }
rec_field(){ list_envs | jq -r --arg id "$1" --arg f "$2" \
  '[.envs[] | select(.id==$id)][0][$f] // empty'; }
rec_id_target() { list_envs | jq -r --arg k "$1" --argjson tg "$2" \
  '[.envs[] | select(.key==$k) | select((.gitBranch // "") == "") | select((.target|sort) == ($tg|sort))] | .[0].id // empty'; }
decrypt_val() { # per-record decrypting read — what the PROVIDER sees (the list may withhold)
  vreq GET "/v9/projects/$VERCEL_PROJECT_ID/env/$1?decrypt=true$TEAM_P" >/dev/null || true
  jq -r '.value // empty' "$WORK/resp.json" 2>/dev/null
}

create_env() { # create_env <key> <value> <type> <target-json> [gitBranch] [soft]
  local body
  say "  seeding $1 (type $3, target $4${5:+, gitBranch $5})"
  body=$(jq -n --arg k "$1" --arg v "$2" --arg t "$3" --argjson tg "$4" --arg g "${5:-}" \
    '{key:$k, value:$v, type:$t, target:$tg} + (if $g=="" then {} else {gitBranch:$g} end)')
  vreq POST "/v10/projects/$VERCEL_PROJECT_ID/env$TEAM_P" "$body" >/dev/null
  if [ "$CODE" = 200 ] || [ "$CODE" = 201 ]; then
    # Track the record id so cleanup deletes only what this run created.
    _id=$(jq -r '(.created[0].id // .id // empty)' "$WORK/resp.json" 2>/dev/null || true)
    if [ -n "$_id" ]; then CREATED_IDS+=("$_id"); fi
  elif [ "${6:-}" = "soft" ]; then
    # A rejection the runbook EXPECTS (e.g. a gitBranch record needs a
    # connected Git repository) informs the fallback — it is not a failure.
    say "  create $1 not accepted (HTTP $CODE) — expected in some projects"
  else
    bad "create $1 (HTTP $CODE)"
  fi
}

cleanup() {
  say ""
  say "── cleanup: deleting only the records this run created ──"
  for id in ${CREATED_IDS[@]+"${CREATED_IDS[@]}"}; do
    vreq DELETE "/v9/projects/$VERCEL_PROJECT_ID/env/$id$TEAM_P" >/dev/null || true
    say "  deleted record $id"
  done
  rm -rf "$WORK"
}
trap cleanup EXIT

# ── run-safety: unique per-run key prefix; delete only what we create ──
RUNID="${SWLIVE_RUNID:-$(date +%Y%m%d%H%M%S)-$$}"
P="SWLIVE_${RUNID}_"
declare -a CREATED_IDS=()

# ── run-safety: report (and never touch) pre-existing SWLIVE_ records ──
PRE_EXISTING="$(list_envs | jq -r '.envs[] | select(.key|startswith("SWLIVE_")) | "\(.key) \(.id)"' 2>/dev/null || true)"
if [ -n "$PRE_EXISTING" ]; then
  say "pre-existing SWLIVE_ records (preserved, never deleted):"
  printf '%s\n' "$PRE_EXISTING" | sed 's/^/  /'
fi
say "this run's key prefix: $P"

# ── schema: 5a–5c run on `production` (vercel only); 5d on envonly/mixed ──
TEAM_LINE=""
[ -n "${VERCEL_TEAM_ID:-}" ] && TEAM_LINE="        team_id: \"$VERCEL_TEAM_ID\""
cat > "$WORK/secretweaver.yaml" <<YAML
version: "1"
project:
  name: "sw-vel-live"
stages:
  production:
    providers:
      - type: vercel
        project_id: "$VERCEL_PROJECT_ID"
$TEAM_LINE
        target: ["production"]
        token_env_var: "VERCEL_TOKEN"
  envonly:
    providers:
      - type: env_file
        path: "target.env"
  mixed:
    providers:
      - type: env_file
        path: "target-mixed.env"
      - type: vercel
        project_id: "$VERCEL_PROJECT_ID"
$TEAM_LINE
        target: ["production"]
        token_env_var: "VERCEL_TOKEN"
secrets:
  ${P}KEY:      { required: [] }
  ${P}G1:       { required: [] }
  ${P}H1:       { required: [] }
  ${P}R:        { required: [] }
  ${P}REAL:     { required: [] }
  ${P}MREAL:    { required: [] }
  ${P}EMPTY:    { required: [] }
  ${P}W1:       { required: [] }
  ${P}MASK:     { required: [] }
  ${P}EMPTY_OK: { required: [] }
YAML

cd "$WORK"
say "── secretweaver Vercel live checks 5a–5d (project $VERCEL_PROJECT_ID) ──"

# ══ 5a — F4 type preserved on update; F5 gitBranch record never retargeted ══
say ""
say "── 5a: push over a sensitive record + a gitBranch twin ──"
create_env ${P}KEY "seed-5a-old" sensitive '["production"]'
BRANCH_MODE="gitBranch"
create_env ${P}KEY "seed-branch" encrypted '["preview"]' "sw-live-test" soft
if [ -z "$(rec_id ${P}KEY sw-live-test)" ]; then
  say "  gitBranch twin rejected (reason above; likely no Git repository connected)"
  say "  falling back to a different-target twin — the branch-specific F5 rule stays unit-pinned"
  BRANCH_MODE="target"
  create_env ${P}KEY "seed-twin" encrypted '["preview"]'
fi
SENS_ID=$(rec_id_target ${P}KEY '["production"]')
if [ "$BRANCH_MODE" = "gitBranch" ]; then
  BR_ID=$(rec_id ${P}KEY "sw-live-test")
else
  BR_ID=$(rec_id_target ${P}KEY '["preview"]')
fi
if [ -z "$SENS_ID" ] || [ -z "$BR_ID" ]; then
  bad "5a seed records created (see the HTTP reason above)"
  SKIP5AB=1
fi
if [ -z "${SKIP5AB:-}" ]; then
BEFORE_UPD=$(rec_field "$SENS_ID" updatedAt)
BR_BEFORE=$(list_envs | jq -c --arg id "$BR_ID" '[.envs[]|select(.id==$id)][0] | {value,type,target,gitBranch}')

printf "${P}KEY=live-test-value-5a\n" > live5a.env
"$SW" -c secretweaver.yaml push --stage production --from live5a.env | tee out5a.txt
has out5a.txt "${P}KEY" "5a push reports ${P}KEY"
has out5a.txt "updated"    "5a push updated the existing record (not created)"

A_TYPE=$(rec_field "$SENS_ID" type)
[ "$A_TYPE" = "sensitive" ] && ok "5a/F4 record type preserved as sensitive" \
  || bad "5a/F4 record type is '$A_TYPE', expected sensitive"
A_UPD=$(rec_field "$SENS_ID" updatedAt)
A_RAW=""; vreq GET "/v9/projects/$VERCEL_PROJECT_ID/env/$SENS_ID?decrypt=true$TEAM_P" >/dev/null || true
A_RAW=$(cat "$WORK/resp.json" 2>/dev/null || echo '{}')
A_SHAPE=$(printf '%s' "$A_RAW" | jq -r 'if (.value|type)=="null" then "no value (null)"
  elif .value=="" then "empty string (the stored form — the list carries this)"
  elif (.value=="****" or .value=="***") then "mask text"
  elif (.value|tostring|test("^eyJ2")) then "undecrypted envelope (the stored form, len \(.value|tostring|length))"
  else "real value (len \(.value|tostring|length))" end' 2>/dev/null || echo "unreadable response")
say "  probe: per-record decrypt returned $A_SHAPE"
A_VAL=$(printf '%s' "$A_RAW" | jq -r '.value // empty' 2>/dev/null)
if [ "$A_VAL" = "live-test-value-5a" ]; then
  ok "5a value landed (per-record decrypt reveals the sensitive value to this token)"
elif [ "$A_UPD" != "$BEFORE_UPD" ]; then
  ok "5a value landed (updatedAt changed; per-record decrypt withheld the value)"
else
  bad "5a value did not land (updatedAt unchanged, value not revealed)"
fi
BR_AFTER=$(list_envs | jq -c --arg id "$BR_ID" '[.envs[]|select(.id==$id)][0] | {value,type,target,gitBranch}')
[ "$BR_BEFORE" = "$BR_AFTER" ] && ok "5a/F5 twin record ($BRANCH_MODE) untouched (never retargeted)" \
  || bad "5a/F5 twin record ($BRANCH_MODE) changed: $BR_BEFORE -> $BR_AFTER"

# ══ 5b — G1 stale **** deleted; G3/H1 real local kept; warning names (vercel) ══
say ""
say "── 5b: pull into a seeded output file ──"
# Vercel's create API accepts only system/encrypted/plain/sensitive —
# `sensitive` is the withheld one (its value never comes back decrypted:
# the list carries `""`, the decrypting read answers null); `secret` does
# not exist in the API's enum.
create_env ${P}G1 "withheld-g1" sensitive '["production","preview","development"]'
create_env ${P}H1 "withheld-h1" sensitive '["production","preview","development"]'
create_env ${P}R  "readable-5b" encrypted '["production","preview","development"]'
printf "${P}G1=****\n${P}H1=real-local-value-keep\n" > out5b.env
if [ -z "$(rec_id ${P}G1 "")" ] || [ -z "$(rec_id ${P}H1 "")" ]; then
  say "  sensitive seeds not accepted (reason above); skipping 5b's asserts"
  SKIP5B=1
fi
if [ -z "${SKIP5B:-}" ]; then
"$SW" -c secretweaver.yaml pull --stage production --output out5b.env | tee out5b.txt
say "  observed out5b.env (values redacted to shape):"
awk -F= 'index($0,"=")==0 { next }
  { v=substr($0, index($0,"=")+1); gsub(/^"|"$/, "", v);
  if (v=="****" || v=="***") print "    " $1 "=<MASK>";
  else if (v=="") print "    " $1 "=<value len 0 (empty)>";
  else if (substr(v,1,4)=="eyJ2") print "    " $1 "=<undecrypted envelope (len " length(v) ")>";
  else print "    " $1 "=<value len " length(v) ">" }' out5b.env
has out5b.txt "not pulled"          "5b pull warns about withheld keys"
has out5b.txt "${P}G1 (vercel)"  "5b warning names ${P}G1 (vercel)"
has out5b.txt "${P}H1 (vercel)"  "5b warning names ${P}H1 (vercel)"
hasnt out5b.env "${P}G1"             "5b/G1 the stale **** line was deleted"
has out5b.env "real-local-value-keep"   "5b/G3/H1 real local value survived"
# Frozen invariant, in either API behavior: mask text is never a value.
if grep -qE '=(\*\*\*\*|\*\*\*)"?[[:space:]]*$' out5b.env; then
  bad "5b frozen invariant: mask text written as a value"
else
  ok "5b frozen invariant: no mask text written as a value"
fi
# R is either readable (the API decrypted it for this token) or withheld
# (stored form / no decrypt scope): both are correct — what must never
# happen is a stored form written as a value.
if grep -qF "readable-5b" out5b.env; then
  ok "5b/R readable value written (the API returned it)"
elif grep -qF "${P}R (vercel)" out5b.txt; then
  ok "5b/R withheld by the API — reported, never written"
elif grep -qE "^${P}R=" out5b.env; then
  bad "5b/R value written but did not round-trip (expected readable-5b) — see the shape dump above"
else
  bad "5b/R neither written nor reported"
fi
fi

else
  say "5a/5b skipped — seed creation failed (HTTP reason above); 5c/5d continue."
fi

# ══ 5c — I1/J1/J2 stubs never written, each skip names its reason; H2 exit 1 ══
say ""
say "── 5c: write guards (empty / whitespace / padded mask) ──"
printf "${P}REAL=real-secret-5c\n${P}EMPTY=\n${P}W1=\"   \"\n${P}MASK=\" **** \"\n" > guards.env
"$SW" -c secretweaver.yaml push --stage production --from guards.env | tee out5c.txt
has out5c.txt "3 secret(s) skipped — the value is not a real secret" "5c skip line counts three stubs"
has out5c.txt "${P}EMPTY (empty)"      "5c/I1 empty value skipped, reason named"
has out5c.txt "${P}W1 (empty)"         "5c/J1 whitespace value skipped, reason named"
has out5c.txt "${P}MASK (placeholder)" "5c/J2 padded mask skipped, reason named"
has out5c.txt "${P}REAL"               "5c real value pushed"
has out5c.txt "created"                   "5c real value created"
for k in ${P}EMPTY ${P}W1 ${P}MASK; do
  if [ -z "$(rec_id "$k" "")" ]; then ok "5c $k was never written (no record exists)"; else bad "5c $k exists in the project"; fi
done

printf "${P}EMPTY=\n${P}W1=\"   \"\n${P}MASK=\" **** \"\n" > allstub.env
set +e
"$SW" -c secretweaver.yaml push --stage production --from allstub.env > out5c-allstub.txt 2>&1
RC=$?
set -e
[ "$RC" -eq 1 ] && ok "5c/H2 all-stub source exits 1" || bad "5c/H2 all-stub source exited $RC"
has out5c-allstub.txt "every value in"       "5c/H2 frozen error wording (part 1)"
has out5c-allstub.txt "is not a real secret" "5c/H2 frozen error wording (part 2)"
has out5c-allstub.txt "${P}MASK (placeholder)" "5c/H2 frozen error names reasons"

# ══ 5d — L2 empty written on env_file-only; refused on mixed ══
say ""
say "── 5d: L2 empty-value policy (env_file-only vs mixed) ──"
printf "${P}EMPTY_OK=\n" > empty.env
"$SW" -c secretweaver.yaml push --stage envonly --from empty.env | tee out5d.txt
has out5d.txt "Pushing"                "5d env_file-only stage accepts the empty value"
has target.env "${P}EMPTY_OK="      "5d/L2 empty value written on env_file-only stage"

printf "${P}EMPTY_OK=\n${P}MREAL=real-secret-5d\n" > mixed.env
"$SW" -c secretweaver.yaml push --stage mixed --from mixed.env | tee out5d-mixed.txt
has out5d-mixed.txt "${P}EMPTY_OK (empty)" "5d/L2 empty value refused on the mixed stage"
has out5d-mixed.txt "${P}MREAL"            "5d real value pushed on the mixed stage"
if [ -z "$(rec_id ${P}EMPTY_OK "")" ]; then ok "5d ${P}EMPTY_OK never reached Vercel"; else bad "5d ${P}EMPTY_OK exists in the project"; fi

# ── summary ──
say ""
say "══════ summary (paste on issue #8 — names only) ══════"
say "PASS: $PASS   FAIL: $FAIL"
[ "$FAIL" -eq 0 ] && say "5a–5d all green." || say "SOME CHECKS FAILED — see FAIL lines above."
exit "$FAIL"
