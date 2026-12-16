#!/usr/bin/env bash
# Read-only CI-first summary of a pull request. Reporting errors never gate.
set +e
pr=${1:-}
if [ -z "$pr" ]; then
  pr=$(gh pr view --json number --jq .number 2>/dev/null)
fi
if [ -z "$pr" ]; then echo 'PR triage: unable to determine a pull request number.'; exit 0; fi

echo "=== PR #$pr metadata ==="
gh pr view "$pr" --json title,state,mergeable,reviewDecision 2>&1 || true
echo "=== CI checks ==="
gh pr checks "$pr" 2>&1 || true

echo "=== Unresolved review threads ==="
repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner 2>/dev/null)
owner=${repo%%/*}
name=${repo#*/}
if [ -n "$owner" ] && [ "$owner" != "$repo" ] && [ -n "$name" ]; then
  query='query($owner:String!,$repo:String!,$pr:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$pr){reviewThreads(first:50){nodes{isResolved isOutdated comments(first:1){nodes{author{login} body}}}}}}}'
  response=$(gh api graphql -F owner="$owner" -F repo="$name" -F pr="$pr" -f query="$query" 2>&1)
  if [ $? -eq 0 ]; then
    printf '%s\n' "$response" | python3 -c 'import json,sys; d=json.load(sys.stdin); threads=d.get("data",{}).get("repository",{}).get("pullRequest",{}).get("reviewThreads",{}).get("nodes",[]); unresolved=[t for t in threads if not t.get("isResolved", True)]; print(json.dumps(unresolved,indent=2)); print("Unresolved threads:",len(unresolved))' 2>&1 || echo 'Could not parse GraphQL response.'
  else
    printf '%s\n' "$response"
  fi
else
  echo 'Unable to identify repository owner/name for GraphQL query.'
fi
echo 'Reminder: CI green ≠ review approved ≠ no unresolved threads ≠ mergeable ≠ deploy-ready.'
exit 0
