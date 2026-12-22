#!/usr/bin/env bash
set -euo pipefail
marker='<!-- blocked-on-missing -->'

ask_for_blocker() {
  local issue=$1 comments
  echo "::warning title=Blocked without blocker::#${issue} has the blocked label but no 'Blocked on:' line"
  comments="$(gh issue view "${issue}" --json comments --jq '.comments[].body')"
  if [[ ${comments} != *"${marker}"* ]]; then
    gh issue comment "${issue}" --body "${marker}
This issue has the \`blocked\` label but no \`Blocked on:\` line in its body. Add one naming the blocking issue (\`#N\`), a pull request URL, or the owner action. See CONTRIBUTING.md."
  fi
}

check_release() {
  local issue=$1 repo=$2 number=$3 sha tag status
  sha="$(gh api "repos/${repo}/pulls/${number}" --jq 'select(.merged_at != null) | .merge_commit_sha' 2> /dev/null)" || sha=
  if [[ -z ${sha} ]]; then
    return
  fi
  tag="$(gh api "repos/${repo}/releases/latest" --jq .tag_name 2> /dev/null)" || tag=
  if [[ -z ${tag} ]]; then
    echo "::warning title=No release to check::#${issue}: ${repo} has no latest GitHub release"
    return
  fi
  status="$(gh api "repos/${repo}/compare/${tag}...${sha}" --jq .status 2> /dev/null)" || status=
  if [[ ${status} == behind || ${status} == identical ]]; then
    settled=true
    how="released in ${tag}"
  fi
}

check_closed() {
  local repo=$1 number=$2
  settled="$(gh api "repos/${repo}/issues/${number}" --jq 'if .pull_request then (.pull_request.merged_at != null) else (.state == "closed") end' 2> /dev/null)" || settled=unknown
  how=closed
}

issues="$(gh issue list --label blocked --state open --limit 1000 --json number,body \
  --jq '.[] | "\(.number)\t\(.body | gsub("\r"; "") | split("\n") | map(select(test("^Blocked on:"; "i"))) | first // "")"')"
while IFS=$'\t' read -r issue line <&3; do
  if [[ -z ${issue} ]]; then
    continue
  fi
  if [[ -z ${line} ]]; then
    ask_for_blocker "${issue}"
    continue
  fi
  refs="$("${BLOCKER_REFS:?}" "${GH_REPO:?}" <<< "${line}")"
  if [[ -z ${refs} ]]; then
    continue
  fi
  all_settled=true
  written=
  while read -r repo number ref kind <&4; do
    settled=false
    how=
    if [[ ${kind} == release ]]; then
      check_release "${issue}" "${repo}" "${number}"
    else
      check_closed "${repo}" "${number}"
    fi
    written+="${written:+, }${ref} ${how}"
    if [[ ${settled} != true ]]; then
      all_settled=false
    fi
  done 4<<< "${refs}"
  if [[ ${all_settled} == true ]]; then
    gh issue comment "${issue}" --body "Unblocked: ${written}"
    gh issue edit "${issue}" --remove-label blocked
  fi
done 3<<< "${issues}"
