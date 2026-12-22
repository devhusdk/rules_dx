#!/usr/bin/env bash
set -euo pipefail
marker='<!-- blocked-on-missing -->'
name='[A-Za-z0-9_.-]+'
url="https://github\.com/(${name}/${name})/(pull|issues)/([0-9]+)"
short="(${name}/${name})#([0-9]+)"
bare='#([0-9]+)'
release_word='(^|[^[:alnum:]_])release([^[:alnum:]_]|$)'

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

parse_refs() {
  local rest=$1 pattern repo before
  refs=()
  release=false
  for pattern in "${url}" "${short}" "${bare}"; do
    before=
    while [[ ${rest} =~ ${pattern} ]]; do
      repo="${BASH_REMATCH[1]}"
      if [[ ${repo} != */* ]]; then
        repo="${GH_REPO:?}"
      fi
      refs+=("${repo} ${BASH_REMATCH[-1]} ${BASH_REMATCH[0]}")
      before+="${rest%%"${BASH_REMATCH[0]}"*}"
      rest="${rest#*"${BASH_REMATCH[0]}"}"
    done
    rest="${before}${rest}"
  done
  if [[ ${rest,,} =~ ${release_word} ]]; then
    release=true
  fi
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
  parse_refs "${line}"
  if [[ ${#refs[@]} == 0 ]]; then
    continue
  fi
  all_settled=true
  written=
  for entry in "${refs[@]}"; do
    read -r repo number ref <<< "${entry}"
    settled=false
    how=
    if [[ ${release} == true && ${repo,,} != "${GH_REPO,,}" ]]; then
      check_release "${issue}" "${repo}" "${number}"
    else
      check_closed "${repo}" "${number}"
    fi
    written+="${written:+, }${ref} ${how}"
    if [[ ${settled} != true ]]; then
      all_settled=false
    fi
  done
  if [[ ${all_settled} == true ]]; then
    gh issue comment "${issue}" --body "Unblocked: ${written}"
    gh issue edit "${issue}" --remove-label blocked
  fi
done 3<<< "${issues}"
