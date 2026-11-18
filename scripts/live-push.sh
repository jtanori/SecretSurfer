#!/usr/bin/env bash
# secretweaver — maintainer-run live push (issue #8, AC6).
#
# Creates a throwaway private repository and environment, pushes one
# repository-scoped and one environment-scoped GitHub Actions secret
# (each key reaches its scope exactly once), verifies both by name,
# and removes the test secrets again. The repository is kept as
# evidence; delete it with:  gh repo delete jtanori/<LIVE_REPO> --yes
#
# Run from a checkout of main (>= 1462c876):
#   bash scripts/live-push.sh
#
# Requires: gh logged in as a USER with repository creation AND Actions
# secrets administration (a PAT with the `repo` scope — an integration
# token returns 403 on both). The push token is taken from `gh auth
# token` into GITHUB_TOKEN (the schema references token_env_var:
# GITHUB_TOKEN — the token never appears in any file).
#
# The values written are disposable test strings. When recording the
# result on issue #8, paste names only, never values.
#
# The Vercel half of the live runbook (the F1–L2 family) lives in
# scripts/vercel-live-5a-5d.sh.
set -euo pipefail

LIVE_REPO="${LIVE_REPO:-secretweaver-gha-live-test}"
OWNER="$(gh api user --jq .login)"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -z "${SW:-}" ]; then
  SW="$REPO_ROOT/target/release/secretweaver"
  echo "Building secretweaver (release)..."   # always: a stale binary is worse than a slow build
  (cd "$REPO_ROOT" && cargo build --release --locked)
fi
[ -x "$SW" ] || { echo "secretweaver binary not found at $SW" >&2; exit 2; }
SW="$(cd "$(dirname "$SW")" && pwd)/$(basename "$SW")"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "── 1. throwaway repo + environment ──"
gh repo view "$OWNER/$LIVE_REPO" --json name >/dev/null 2>&1 \
  || gh repo create "$LIVE_REPO" --private --add-readme
gh api -X PUT "repos/$OWNER/$LIVE_REPO/environments/sw-live-test" --jq .name

echo "── 2. schema + source (both GitHub scopes, once per key) ──"
cat > "$WORK/secretweaver.yaml" <<YAML
version: "1"
project:
  name: "gha-live-test"
stages:
  production:
    providers:
      - type: github_actions
        repository: "$OWNER/$LIVE_REPO"
        environment: "sw-live-test"
        token_env_var: "GITHUB_TOKEN"
secrets:
  GHA_LIVE_REPO_TEST:
    required: [production]
    provider_options:
      github_actions:
        scope: repository
  GHA_LIVE_ENV_TEST:
    required: [production]
    provider_options:
      github_actions:
        scope: environment
YAML
printf 'GHA_LIVE_REPO_TEST=live-test-value-repo\nGHA_LIVE_ENV_TEST=live-test-value-env\n' > "$WORK/live.env"

echo "── 3. dry-run plan, then push ──"
export GITHUB_TOKEN="$(gh auth token)"
"$SW" -c "$WORK/secretweaver.yaml" push --stage production --from "$WORK/live.env" --dry-run
"$SW" -c "$WORK/secretweaver.yaml" push --stage production --from "$WORK/live.env"

echo "── 4. verify: each scope reached exactly once (names only) ──"
gh api "repos/$OWNER/$LIVE_REPO/actions/secrets/GHA_LIVE_REPO_TEST" --jq .name
gh api "repos/$OWNER/$LIVE_REPO/environments/sw-live-test/secrets/GHA_LIVE_ENV_TEST" --jq .name

echo "── 5. cleanup: delete the two test secrets (repo kept as evidence) ──"
gh api -X DELETE "repos/$OWNER/$LIVE_REPO/actions/secrets/GHA_LIVE_REPO_TEST"
gh api -X DELETE "repos/$OWNER/$LIVE_REPO/environments/sw-live-test/secrets/GHA_LIVE_ENV_TEST"

echo ""
echo "Done. Record the step-3/step-4 output on issue #8 (names only), then close #8."
echo "The throwaway repo can stay or go: gh repo delete $OWNER/$LIVE_REPO --yes"
