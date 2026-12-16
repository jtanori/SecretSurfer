#!/usr/bin/env bash
# Read-only PR report. GitHub/report failures are shown, never used as a gate.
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

repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner 2>/dev/null)
owner=${repo%%/*}
name=${repo#*/}
if [ -z "$owner" ] || [ "$owner" = "$repo" ] || [ -z "$name" ]; then
  echo 'Unable to identify repository owner/name; review details not fetched.'
  echo 'Reminder: CI green ≠ review approved ≠ no unresolved threads ≠ mergeable ≠ deploy-ready.'
  exit 0
fi

echo "=== Review submissions (paginated REST) ==="
gh api --paginate "repos/$owner/$name/pulls/$pr/reviews?per_page=100" \
  --jq '.[] | {user: .user.login, state, submitted_at, body}' 2>&1 || echo 'Could not retrieve all review submissions.'

echo "=== Unresolved review threads (paginated GraphQL) ==="
query='query($owner:String!,$repo:String!,$pr:Int!,$after:String){repository(owner:$owner,name:$repo){pullRequest(number:$pr){reviewThreads(first:50,after:$after){pageInfo{endCursor hasNextPage} nodes{isResolved isOutdated comments(first:1){nodes{author{login} body}}}}}}}'
after=
thread_count=0
page=1
while :; do
  args=(-F "owner=$owner" -F "repo=$name" -F "pr=$pr" -f "query=$query")
  if [ -n "$after" ]; then args+=(-F "after=$after"); fi
  response=$(gh api graphql "${args[@]}" 2>&1)
  if [ $? -ne 0 ]; then
    printf '%s\n' "$response"
    echo 'Thread result incomplete: GraphQL request failed.'
    break
  fi
  summary=$(printf '%s\n' "$response" | python3 -c 'import json,sys; d=json.load(sys.stdin); p=d.get("data",{}).get("repository",{}).get("pullRequest") or {}; t=p.get("reviewThreads",{}); nodes=t.get("nodes",[]); u=[x for x in nodes if not x.get("isResolved",True)]; print(json.dumps(u)); i=t.get("pageInfo",{}); print(len(u)); print(str(i.get("hasNextPage",False)).lower()); print(i.get("endCursor") or "")' 2>/dev/null)
  if [ $? -ne 0 ]; then
    echo 'Thread result incomplete: could not parse GraphQL response.'
    break
  fi
  unresolved=$(printf '%s\n' "$summary" | sed -n '1p')
  count=$(printf '%s\n' "$summary" | sed -n '2p')
  has_next=$(printf '%s\n' "$summary" | sed -n '3p')
  after=$(printf '%s\n' "$summary" | sed -n '4p')
  printf 'Page %s unresolved threads: %s\n' "$page" "$count"
  printf '%s\n' "$unresolved" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(json.dumps(d,indent=2))' 2>&1 || true
  thread_count=$((thread_count + count))
  [ "$has_next" = true ] || break
  if [ -z "$after" ]; then echo 'Thread result incomplete: next page has no cursor.'; break; fi
  page=$((page + 1))
done
echo "Unresolved threads across retrieved pages: $thread_count"
echo 'Reminder: CI green ≠ review approved ≠ no unresolved threads ≠ mergeable ≠ deploy-ready.'
exit 0
