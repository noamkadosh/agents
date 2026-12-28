#!/usr/bin/env bash
# Usage: pr-state.sh [owner/repo]   (default: the repo of the current directory)
# Prints one JSON object per open PR: the raw facts plus the derived `actions` for the
# authenticated user. Needs `gh` and `jq`; uses `as-agent` when present.
set -euo pipefail

repo="${1:-$(gh repo view --json nameWithOwner -q .nameWithOwner)}"
owner="${repo%/*}"
name="${repo#*/}"
authors="$("$(dirname "${BASH_SOURCE[0]}")/my-authors.sh")"
{ read -r me; read -r app || app=""; } <<<"$authors"
# GraphQL, unlike `gh`, spells an App's login as the bare slug.
app="${app#app/}"

# Login → real name, for teammates whose GitHub profile has no name. Personal, so it lives
# outside this repo. Wins over the profile name.
names_file="${PR_OVERVIEW_NAMES:-${XDG_CONFIG_HOME:-$HOME/.config}/pr-overview/names.json}"
override_names='{}'
[[ -r "$names_file" ]] && override_names="$(jq -c . "$names_file")"

# One round trip. `gh pr list --json commits` blows GraphQL's 500k-node ceiling on a
# busy repo, so the query asks for the last commit only.
# shellcheck disable=SC2016 # GraphQL query: its $names are GraphQL variables
raw="$(gh api graphql --paginate -F owner="$owner" -F name="$name" -f query='
query($owner:String!,$name:String!,$endCursor:String){
  repository(owner:$owner,name:$name){
    defaultBranchRef{name}
    pullRequests(states:OPEN,first:50,after:$endCursor,orderBy:{field:CREATED_AT,direction:DESC}){
      pageInfo{hasNextPage endCursor}
      nodes{
        number title url isDraft mergeable mergeStateStatus reviewDecision
        autoMergeRequest{enabledAt}
        baseRefName headRefName headRefOid
        author{__typename login ... on User{name}}
        reviewRequests(first:20){nodes{requestedReviewer{
          ... on User{login name} ... on Team{slug: name} ... on Bot{login}}}}
        commits(last:1){nodes{commit{committedDate statusCheckRollup{state
          contexts(first:100){nodes{
            ... on CheckRun{name conclusion status title}
            ... on StatusContext{context state}}}}}}}
        reviews(last:100){nodes{author{__typename login ... on User{name}} state submittedAt body commit{oid} comments{totalCount}}}
        reviewThreads(first:100){nodes{isResolved isOutdated
          first:comments(first:1){nodes{author{__typename login}}}
          last:comments(last:50){totalCount nodes{author{__typename login} createdAt}}}}
      }
    }
  }
}')"

default_branch="$(jq -rs '.[0].data.repository.defaultBranchRef.name' <<<"$raw")"

# Wrong base: a stacked PR whose base branch no longer has an open PR of its own. If that
# parent merged (squash or not), GitHub still reports the child MERGEABLE, and merging it
# lands the commits on a dead branch instead of main. One aliased query covers every such
# base, whatever its age — a capped list of recent merges would miss an old one.
orphan_bases="$(jq -rs --arg d "$default_branch" '
  [.[].data.repository.pullRequests.nodes[]] as $all
  | [$all[].baseRefName | select(. != $d)] | unique[]
  | select(. as $b | any($all[]; .headRefName == $b) | not)
' <<<"$raw")"
base_state='{}'
if [[ -n "$orphan_bases" ]]; then
  q="query{repository(owner:\"$owner\",name:\"$name\"){"
  i=0
  while read -r b; do
    q+="b$i:pullRequests(headRefName:\"$b\",states:[MERGED,CLOSED],last:1){nodes{number state baseRefName}}"
    q+="r$i:ref(qualifiedName:\"refs/heads/$b\"){name}"
    i=$((i + 1))
  done <<<"$orphan_bases"
  q+="}}"
  base_state="$(gh api graphql -f query="$q" | jq -c --arg bases "$orphan_bases" '
    .data.repository as $r
    | [$bases | split("\n")[] | select(length > 0)] | to_entries
    | map({key: .value, value: (
        ($r["b\(.key)"].nodes[0]) as $pr
        | if $pr.state == "MERGED" then {kind: "merged", pr: $pr.number, into: $pr.baseRefName}
          elif $pr.state == "CLOSED" then {kind: "closed", pr: $pr.number}
          elif $r["r\(.key)"] == null then {kind: "deleted"}
          else {kind: "orphan"} end)})
    | from_entries')"
fi

jq -s -c --arg me "$me" --arg app "$app" --arg d "$default_branch" --argjson bases "$base_state" --argjson override "$override_names" '
  [.[].data.repository.pullRequests.nodes[]] as $all
  | $all[]
  | . as $pr
  | ($pr.author.__typename == "Bot" and $pr.author.login == $app) as $byApp
  | ($pr.commits.nodes[0].commit) as $c
  | ($c.statusCheckRollup.contexts.nodes // []
      | map({name: (.name // .context), r: (.conclusion // .state // .status), title})) as $checks
  | [$pr.reviewRequests.nodes[].requestedReviewer | (.login // .slug)] as $requested
  # Display names keyed by login: the override file, else the GitHub profile name, else the
  # login itself — never expand a login into a guessed name.
  | ([$pr.author, ($pr.reviewRequests.nodes[].requestedReviewer | select(.login)), ($pr.reviews.nodes[].author | select(.__typename != "Bot"))]
     | map(select(.login) | {key: .login, value: ((.name // "") | if . == "" then null else . end)})
     | map(.value //= .key) | from_entries | with_entries(.value = ($override[.key] // .value))) as $names
  | [$pr.reviews.nodes[] | select(.author.__typename != "Bot" and .author.login != $pr.author.login)] as $human
  # Latest decisive state per reviewer; COMMENTED never overrides an approval or a block.
  | ($human | group_by(.author.login) | map({
      login: .[0].author.login,
      state: ((map(select(.state | IN("APPROVED","CHANGES_REQUESTED","DISMISSED"))) | last | .state) // "COMMENTED"),
      at: (map(select(.state | IN("APPROVED","CHANGES_REQUESTED","DISMISSED"))) | last | .submittedAt),
      # On the PR head itself: a commit made before the review can still be pushed after it.
      onHead: (map(select(.state | IN("APPROVED","CHANGES_REQUESTED","DISMISSED"))) | last
        | .commit.oid != null and .commit.oid == $pr.headRefOid),
      lastAt: (last | .submittedAt),
      # Findings in the latest decisive review: line comments plus "- **P1 —" style bullets
      # in the body (reviewers here often put every finding in the body, none inline).
      findings: (map(select(.state | IN("APPROVED","CHANGES_REQUESTED","DISMISSED"))) | last
        | if . == null then 0 else .comments.totalCount + ([.body | scan("(?m)^\\s*[-*] \\*\\*P[0-9]")] | length) end)
    })) as $reviewers
  # Not among the reviewers, who are people, yet a bot block still counts on GitHub.
  | ([$pr.reviews.nodes[] | select(.author.__typename == "Bot" and (.state | IN("APPROVED","CHANGES_REQUESTED","DISMISSED")))]
      | group_by(.author.login) | map(last | select(.state == "CHANGES_REQUESTED")
        | {login: .author.login, at: .submittedAt,
           onHead: (.commit.oid != null and .commit.oid == $pr.headRefOid)})) as $botBlocks
  | [$pr.reviewThreads.nodes[] | select(.isResolved | not)
      | {by: .first.nodes[0].author.login, last: .last.nodes[-1].author.login,
         lastAt: .last.nodes[-1].createdAt, outdated: .isOutdated,
         # A thread longer than what was fetched may hold a person, so it does not count.
         botsOnly: ((.last.totalCount == (.last.nodes | length))
           and (.last.nodes | all(.author.__typename == "Bot")))}] as $threads
  | {
      number, title, url, draft: .isDraft, names: $names,
      author: .author.login, mine: (.author.login == $me or $byApp),
      base: .baseRefName, head: .headRefName,
      wrongBase: $bases[.baseRefName],
      mergeable, mergeState: .mergeStateStatus, reviewDecision,
      autoMerge: (.autoMergeRequest != null),
      ci: ($c.statusCheckRollup.state // "NONE"),
      # agent-review is the verdict of a review, not CI.
      ciFailing: [$checks[] | select(.r | IN("FAILURE","ERROR","TIMED_OUT","CANCELLED","ACTION_REQUIRED")) | .name
        | select(. != "agent-review")],
      reviewFailed: ($checks | any(.name == "agent-review" and .r == "FAILURE")),
      reviewIncomplete: ($checks | any(.name == "agent-review" and .r == "FAILURE" and .title == "Incomplete review")),
      ciPending: [$checks[] | select(.r | IN("PENDING","QUEUED","IN_PROGRESS","EXPECTED","WAITING")) | .name],
      lastCommitAt: $c.committedDate,
      requested: $requested,
      reviewers: $reviewers,
      unresolved: $threads,
      stackedOn: ([$all[] | select(.headRefName == $pr.baseRefName) | .number] | first),
      stackedUnder: [$all[] | select(.baseRefName == $pr.headRefName) | .number]
    }
  # An ancestor in the stack with a wrong base puts this PR at risk too: it will merge into
  # that ancestor, which will merge into a dead branch.
  | .stackRisk = (. as $x | [$x.stackedOn | recurse(
        . as $n | $all[] | select(.number == $n) | .baseRefName as $bb
        | [$all[] | select(.headRefName == $bb) | .number] | first // empty)]
      | map(select(. as $n | $all[] | select(.number == $n) | $bases[.baseRefName] != null))
      | first)
  | . as $p
  | ($p.reviewers | map(select(.state == "CHANGES_REQUESTED"))) as $blocks
  | ($p.reviewers | map(select(.login == $me)) | first) as $myReview
  # Who speaks for the PR in a thread. On an author App PR the user is a reviewer like any other.
  | (if $byApp then [$app] else [$me, $app] end) as $answers
  | ($p.requested | index($me) != null) as $asked
  # An approval says nothing about commits pushed after it, whatever reviewDecision says. Where
  # GitHub gives none, as no rule asks for a review, only the approval by the user decides, unless
  # another person still blocks.
  | (if $byApp then
       if $p.reviewDecision == "APPROVED" then $p.reviewers | map(select(.state == "APPROVED" and .onHead))
       elif $p.reviewDecision == null and ($blocks | length) == 0
         then $p.reviewers | map(select(.login == $me and .state == "APPROVED" and .onHead))
       else [] end
     else [] end) as $approvals
  # A bot block newer than the approval by the user, or by anyone when they gave none. Approving
  # after it overrules it. A block and an approval both pushed to since leave a commit nobody
  # has judged, so that PR is up for review instead.
  | ($p.reviewers | map(select(.state == "APPROVED"))) as $approved
  | (($approved | map(select(.login == $me)) | first) // ($approved | max_by(.at))) as $approval
  | ($byApp and $approval != null
     and ($botBlocks | any(.at > $approval.at and (.onHead or $approval.onHead)))) as $botBlocked
  | ([$p.reviewers[] | select(.state != "COMMENTED")] | length == 0) as $unreviewed
  | (($approvals | length) > 0 or ($byApp | not) and $p.reviewDecision == "APPROVED") as $cleared
  # One status word and whose move it is, first matching rule wins. `ball` is a list of
  # logins; "ci" means nobody yet.
  | (if $p.mine then
       if $p.wrongBase != null then {status: (if $p.wrongBase.kind == "orphan" then "Orphaned" else "Retarget" end), ball: [$me]}
       elif $p.draft then {status: "Draft", ball: [$me]}
       elif $p.mergeState == "DIRTY" then {status: "Conflicts", ball: [$me]}
       elif ($blocks | any(.at > $p.lastCommitAt)) then {status: "Feedback", ball: [$me]}
       elif ($blocks | any(.login as $l | $l != $me and ($p.requested | index($l) == null))) then {status: "Re-request", ball: [$me]}
       elif ($p.ciFailing | length) > 0 then {status: "Failing", ball: [$me]}
       elif $p.mergeState == "BEHIND" then {status: "Behind", ball: [$me]}
       elif ($p.unresolved | any((.last | IN($answers[]) | not) and ($byApp and .botsOnly | not))) then {status: "Replies", ball: [$me]}
       elif $botBlocked or $p.reviewFailed then {status: "Feedback", ball: [$me]}
       elif $cleared then
         # With auto-merge on, GitHub merges it: nobody is to. A blocked agent PR cannot be merged
         # either way. Held with nothing running, it waits for a check nobody has posted.
         (if ($p.autoMerge or $byApp) and $p.mergeState == "BLOCKED" then
            (if ($p.ciPending | length) == 0
               then {status: "Review", ball: [$me], held: true} else {status: "Running", ball: ["ci"]} end)
          elif $p.autoMerge then {status: "Running", ball: ["ci"]}
          elif $p.stackedOn then {status: "Stacked", ball: [$me]} else {status: "Mergeable", ball: [$me]} end)
       elif ($blocks | length) > 0 then {status: "Re-review", ball: [$blocks[].login]}
       elif ($p.ciPending | length) > 0 and ($p.requested | length) == 0 then {status: "Running", ball: ["ci"]}
       elif $byApp and ($p.requested | length) == 0 then {status: "Review", ball: [$me]}
       elif ($p.requested | length) == 0 and $unreviewed then {status: "Unrequested", ball: [$me]}
       else {status: "Review", ball: $p.requested} end
     else
       if $p.wrongBase != null then {status: (if $p.wrongBase.kind == "orphan" then "Orphaned" else "Retarget" end), ball: [$p.author]}
       elif $p.draft then {status: "Draft", ball: [$p.author]}
       # The user reviews every teammate PR, requested or not. An approval stands through later
       # pushes and re-requests; only a dismissal (state DISMISSED) or a later block revokes it.
       elif $myReview.state == "APPROVED" then {status: "Approved", ball: [$p.author]}
       elif $myReview.state == "CHANGES_REQUESTED" then
         (if $asked or $p.lastCommitAt > $myReview.at
                 or ($p.unresolved | any(.by == $me and .last == $p.author))
            then {status: "Re-review", ball: [$me]}
            else {status: "Feedback", ball: [$p.author]} end)
       else {status: (if $myReview == null then "Review" else "Re-review" end), ball: [$me]} end
     end) as $s
  | .status = $s.status
  | .ball = $s.ball
  | .yourMove = ($s.ball | index($me) != null)
  # A wrong base loses work whoever owns the PR, so it always needs a look from the user.
  | .needsAttention = (.yourMove or $p.wrongBase != null or $p.stackRisk != null)
  # Everything that is wrong, not just the headline — the report details line draws on it.
  | .notes = [
      ($p.wrongBase // empty | "WRONG BASE: \($p.base) " + (
          if .kind == "merged" then "was merged (#\(.pr) into \(.into)) — merging this now strands its commits; retarget to \(.into)"
          elif .kind == "closed" then "belongs to #\(.pr), closed unmerged — retarget before merging"
          elif .kind == "deleted" then "no longer exists — retarget before merging"
          else "has no PR of its own — confirm where it is meant to land" end)),
      (if $p.stackRisk then "STACK AT RISK: ancestor #\($p.stackRisk) targets a wrong base" else empty end),
      (if $p.mergeState == "DIRTY" then "conflicts with \($p.base)" else empty end),
      (if $p.mergeState == "BEHIND" then "behind \($p.base)" else empty end),
      (if ($p.ciFailing | length) > 0 then "CI failing: \($p.ciFailing | join(", "))" else empty end),
      (if $p.reviewIncomplete then "agent-review failed: the review was incomplete, review the head again"
       elif $p.reviewFailed then "agent-review failed: review findings are open" else empty end),
      (if $s.held then "held by the base branch rules: a required check may be missing" else empty end),
      (if $p.autoMerge | not then empty
       elif $cleared | not then "auto-merge on: GitHub merges it once approved and its checks pass"
       elif $s.status | IN("Running", "Approved") then "auto-merge on: GitHub merges it"
       else "auto-merge on" end),
      (if ($p.ciPending | length) > 0 then "CI running (\($p.ciPending | length) checks)" else empty end),
      ($blocks[] | "\(.login) requested changes, \(.findings) finding(s), \(.at)"
         + (if .at > $p.lastCommitAt then ", no push since" else ", pushed since" end)
         + (.login as $l | if $p.requested | index($l) then ", re-requested" else "" end)),
      ($p.reviewers[] | select(.state == "APPROVED") | "approved by \(.login) \(.at)"
         + (if .onHead then "" else ", pushed since" end)),
      ($botBlocks[] | "\(.login) (a bot) requested changes, \(.at)"),
      (if ($p.unresolved | length) > 0
         then "\($p.unresolved | length) unresolved thread(s), last word: \($p.unresolved | map(.last) | unique | join(", "))"
         else empty end),
      (if $p.stackedOn then "stacked on #\($p.stackedOn)" else empty end),
      (if ($p.stackedUnder | length) > 0 then "#\($p.stackedUnder | join(", #")) stacked on this" else empty end),
      (if ($p.requested | length) > 0 then "requested: \($p.requested | join(", "))" elif $unreviewed then "no reviewer requested" else empty end)
    ]
' <<<"$raw"
