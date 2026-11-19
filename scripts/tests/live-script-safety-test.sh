#!/usr/bin/env bash
# SW-08 live-script run-safety regression test (plan §6 round-3 amendment).
#
# PATH-prefixed `gh`/`curl` fakes (seeded with one pre-existing matching
# record each) run scripts/live-push.sh and scripts/vercel-live-5a-5d.sh
# against a stub secretweaver binary and prove that the scripts:
#   - never write or delete a record they did not create (the pre-existing
#     GHA_LIVE_* secret and SWLIVE_* record are reported and preserved), and
#   - delete exactly the records their own run created.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
FAIL=0
say() { printf '%s\n' "$*"; }
ok()  { say "ok    $*"; }
bad() { say "FAIL  $*"; FAIL=1; }

# ── stub secretweaver binary (the scripts build/run SW) ──────────────────
STUB_SW="$TMP/stub-sw"
cat > "$STUB_SW" <<'EOF'
#!/usr/bin/env bash
echo "stub secretweaver: $*"
# Simulate a successful push into the gh fake's store: record the schema's
# secret names so the script's verify/cleanup steps can run.
if [ -n "${SHIM_GH_STATE:-}" ] && printf '%s' "$*" | grep -q 'push'; then
  cfg=""; prev=""
  for a in "$@"; do [ "$prev" = "-c" ] && cfg="$a"; prev="$a"; done
  if [ -n "$cfg" ] && [ -f "$cfg" ]; then
    sed -n '/^secrets:/,$p' "$cfg" | sed -n 's/^  \([A-Za-z0-9_]*\):$/\1/p' | while read -r n; do
      printf '%s\n' "$n" >> "$SHIM_GH_STATE/secrets-repo"
      printf '%s\n' "$n" >> "$SHIM_GH_STATE/secrets-env"
    done
  fi
fi
exit 0
EOF
chmod +x "$STUB_SW"

# ════════════════════════════════════════════════════════════════════════
# 1. live-push.sh — fake `gh`, pre-existing secret GHA_LIVE_LEFTOVER
# ════════════════════════════════════════════════════════════════════════
GH_DIR="$TMP/gh-shim"; mkdir -p "$GH_DIR"
GH_STATE="$TMP/gh-state"; mkdir -p "$GH_STATE"
printf 'GHA_LIVE_LEFTOVER\n' > "$GH_STATE/secrets-repo"
printf 'GHA_LIVE_LEFTOVER\n' > "$GH_STATE/secrets-env"

cat > "$GH_DIR/gh" <<'EOF'
#!/usr/bin/env bash
STATE="${SHIM_GH_STATE:?}"
LOG="$STATE/gh-calls.log"
echo "gh $*" >> "$LOG"
args=("$@")
# api routes
if [ "${1:-}" = "auth" ] && [ "${2:-}" = "token" ]; then echo "fake-token"; exit 0; fi
if [ "${1:-}" = "repo" ] && [ "${2:-}" = "view" ]; then exit 1; fi
if [ "${1:-}" = "repo" ] && [ "${2:-}" = "create" ]; then echo "created $3"; exit 0; fi
if [ "${1:-}" != "api" ]; then exit 0; fi
method=GET; i=1
if [ "${2:-}" = "-X" ]; then method="$3"; i=3; fi
route="${args[$i]}"
case "$method $route" in
  "GET user") echo "testowner"; exit 0 ;;
  PUT\ *environments*) echo "sw-live-test"; exit 0 ;;
  "GET "*"actions/secrets") sed 's/^/  /;s/$//' "$STATE/secrets-repo" >/dev/null; cat "$STATE/secrets-repo"; exit 0 ;;
  "GET "*"environments/sw-live-test/secrets") cat "$STATE/secrets-env"; exit 0 ;;
  "DELETE "*"actions/secrets/"*)
    name="${route##*/}"; echo "$name" >> "$STATE/deleted-repo"
    grep -v -x "$name" "$STATE/secrets-repo" > "$STATE/secrets-repo.tmp" || true
    mv "$STATE/secrets-repo.tmp" "$STATE/secrets-repo"; exit 0 ;;
  "DELETE "*"secrets/"*)
    name="${route##*/}"; echo "$name" >> "$STATE/deleted-env"
    grep -v -x "$name" "$STATE/secrets-env" > "$STATE/secrets-env.tmp" || true
    mv "$STATE/secrets-env.tmp" "$STATE/secrets-env"; exit 0 ;;
  "GET "*"secrets/"*)
    name="${route##*/}"
    if grep -q -x "$name" "$STATE/secrets-repo" 2>/dev/null || grep -q -x "$name" "$STATE/secrets-env" 2>/dev/null; then
      echo "$name"; exit 0
    fi
    exit 42 ;;
  PUT\ *"secrets/"*) name="${route##*/}"; echo "$name" >> "$STATE/written"; exit 0 ;;
esac
exit 0
EOF
chmod +x "$GH_DIR/gh"

LIVE_LOG="$TMP/live-push.out"
SHIM_GH_STATE="$GH_STATE" PATH="$GH_DIR:$PATH" SW="$STUB_SW" GHA_LIVE_RUNID=testrun \
  bash "$ROOT/scripts/live-push.sh" > "$LIVE_LOG" 2>&1 || true

grep -q 'GHA_LIVE_LEFTOVER' "$LIVE_LOG" && grep -q 'preserved' "$LIVE_LOG" \
  && ok "live-push: pre-existing GHA_LIVE_LEFTOVER reported and preserved" \
  || bad "live-push: pre-existing GHA_LIVE_LEFTOVER not reported as preserved"
if grep -q -x 'GHA_LIVE_LEFTOVER' "$GH_STATE/deleted-repo" 2>/dev/null \
   || grep -q -x 'GHA_LIVE_LEFTOVER' "$GH_STATE/deleted-env" 2>/dev/null; then
  bad "live-push: the pre-existing secret was DELETED"
else
  ok "live-push: the pre-existing secret was never deleted"
fi
deleted="$(cat "$GH_STATE/deleted-repo" "$GH_STATE/deleted-env" 2>/dev/null | sort | tr '\n' ' ')"
expected="GHA_LIVE_testrun_ENV GHA_LIVE_testrun_REPO "
[ "$deleted" = "$expected" ] \
  && ok "live-push: deleted exactly its own two secrets ($deleted)" \
  || bad "live-push: deleted [$deleted], expected [$expected]"
if grep -q -x 'GHA_LIVE_LEFTOVER' "$GH_STATE/written" 2>/dev/null; then
  bad "live-push: wrote over the pre-existing secret name"
else
  ok "live-push: never wrote the pre-existing secret name"
fi

# ════════════════════════════════════════════════════════════════════════
# 2. vercel-live-5a-5d.sh — fake `curl`, pre-existing record SWLIVE_PREEXISTING
# ════════════════════════════════════════════════════════════════════════
CURL_DIR="$TMP/curl-shim"; mkdir -p "$CURL_DIR"
V_STATE="$TMP/vercel-state"; mkdir -p "$V_STATE"
printf 'rec-pre-1\tSWLIVE_PREEXISTING\tpreserved-value\n' > "$V_STATE/records"

cat > "$CURL_DIR/curl" <<'EOF'
#!/usr/bin/env bash
STATE="${SHIM_VERCEL_STATE:?}"
LOG="$STATE/calls.log"
out=""; method=GET; body=""; url=""
args=("$@")
for ((i=0; i<${#args[@]}; i++)); do
  case "${args[$i]}" in
    -o) out="${args[$((i+1))]}"; i=$((i+1)) ;;
    -X) method="${args[$((i+1))]}"; i=$((i+1)) ;;
    -d) body="${args[$((i+1))]}"; i=$((i+1)) ;;
    -*) ;;
    *) url="${args[$i]}" ;;
  esac
done
echo "$method $url" >> "$LOG"
path="${url#*api.vercel.com}"
json() { if [ -n "$out" ]; then printf '%s' "$1" > "$out"; else printf '%s' "$1"; fi; }
record_json() { # id key value
  printf '{"id":"%s","key":"%s","value":"%s","type":"encrypted","target":["production"],"gitBranch":null}' "$1" "$2" "$3"
}
case "$method" in
  GET)
    case "$path" in
      */env\?decrypt=true*|*/env\?*)
        envs=""
        while IFS=$'\t' read -r id key val; do
          [ -n "$id" ] || continue
          envs="$envs$(record_json "$id" "$key" "$val"),"
        done < "$STATE/records"
        json "{\"envs\":[${envs%,}]}"
        ;;
      */env/*)
        id="${path#*/env/}"; id="${id%%\?*}"
        while IFS=$'\t' read -r rid key val; do
          if [ "$rid" = "$id" ]; then json "$(record_json "$rid" "$key" "$val")"; exit 0; fi
        done < "$STATE/records"
        json '{"error":{"message":"not found"}}'; exit 404
        ;;
    esac
    printf '200' ;;
  POST)
    key=$(printf '%s' "$body" | jq -r '.key')
    echo "POST-BODY-KEY $key" >> "$LOG"
    n=$(wc -l < "$STATE/records")
    id="rec-run-$n"
    val=$(printf '%s' "$body" | jq -r '.value')
    printf '%s\t%s\t%s\n' "$id" "$key" "$val" >> "$STATE/records"
    json "{\"created\":[$(record_json "$id" "$key" "$val")]}"
    printf '200' ;;
  DELETE)
    id="${path#*/env/}"; id="${id%%\?*}"
    echo "DELETE-ID $id" >> "$LOG"
    grep -v -P "^$id\t" "$STATE/records" > "$STATE/records.tmp" || true
    mv "$STATE/records.tmp" "$STATE/records"
    json '{}'
    printf '200' ;;
esac
exit 0
EOF
chmod +x "$CURL_DIR/curl"

V_LOG="$TMP/vercel-live.out"
SHIM_VERCEL_STATE="$V_STATE" PATH="$CURL_DIR:$PATH" SW="$STUB_SW" SWLIVE_RUNID=testrun \
  VERCEL_TOKEN=fake-token VERCEL_PROJECT_ID=prj_fake \
  bash "$ROOT/scripts/vercel-live-5a-5d.sh" > "$V_LOG" 2>&1 || true

grep -q 'SWLIVE_PREEXISTING' "$V_LOG" && grep -q 'preserved' "$V_LOG" \
  && ok "vercel-live: pre-existing SWLIVE_PREEXISTING reported and preserved" \
  || bad "vercel-live: pre-existing SWLIVE_PREEXISTING not reported as preserved"
if grep -q 'DELETE-ID rec-pre-1' "$V_STATE/calls.log"; then
  bad "vercel-live: the pre-existing record was DELETED"
else
  ok "vercel-live: the pre-existing record was never deleted"
fi
if grep -q 'POST-BODY-KEY SWLIVE_PREEXISTING' "$V_STATE/calls.log"; then
  bad "vercel-live: wrote over the pre-existing record name"
else
  ok "vercel-live: never wrote the pre-existing record name"
fi
# deletes must be exactly the created ids
created_ids=$(grep -oP 'DELETE-ID \K\S+' "$V_STATE/calls.log" | sort | tr '\n' ' ')
count_del=$(grep -c 'DELETE-ID' "$V_STATE/calls.log")
count_cre=$(grep -c 'POST-BODY-KEY' "$V_STATE/calls.log")
[ "$count_del" -eq "$count_cre" ] \
  && ok "vercel-live: deleted exactly as many records as it created ($count_cre)" \
  || bad "vercel-live: created $count_cre but deleted $count_del ($created_ids)"
if grep -q 'DELETE-ID rec-pre' "$V_STATE/calls.log"; then
  bad "vercel-live: a pre-existing id appears among the deletions"
else
  ok "vercel-live: every deleted id belongs to this run"
fi
# and nothing pre-existing remains in the state minus the preserved one
leftover=$(cut -f2 "$V_STATE/records" | grep '^SWLIVE_' | grep -v '^SWLIVE_PREEXISTING$' | wc -l)
[ "$leftover" -eq 0 ] \
  && ok "vercel-live: no run-created record leaked in the final state" \
  || bad "vercel-live: $leftover run-created record(s) leaked in the final state"

[ "$FAIL" -eq 0 ] && say "PASS: live-script run-safety" || say "FAIL: live-script run-safety"
exit "$FAIL"
