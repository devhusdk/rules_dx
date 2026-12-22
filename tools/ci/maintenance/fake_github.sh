#!/usr/bin/env bash
set -euo pipefail
shopt -s inherit_errexit
github="${FAKE_GITHUB:?}"
origin="${github}/origin.git"
export GIT_AUTHOR_NAME=github GIT_AUTHOR_EMAIL=github@example.com
export GIT_COMMITTER_NAME=github GIT_COMMITTER_EMAIL=github@example.com
filter="."
declare -A given=()
words=()

fail() {
  echo "$1" >&2
  exit 1
}

join() {
  local tree
  if ! tree="$(git -C "${origin}" merge-tree --write-tree "$1" "$2")"; then
    fail "Merge conflict"
  fi
  git -C "${origin}" commit-tree "${tree%%$'\n'*}" -m "${message}" "${parents[@]}"
}

change() {
  TEXT="${3-}" BODY="${4-}" jq "$2" "${github}/$1.json" > "${github}/changed"
  mv "${github}/changed" "${github}/$1.json"
}

push_late() {
  local branch sha
  if [[ -e ${github}/late-$1 ]]; then
    read -r branch sha < "${github}/late-$1"
    rm "${github}/late-$1"
    git -C "${origin}" update-ref "refs/heads/${branch}" "${sha}"
  fi
}

while (($# > 0)); do
  case "$1" in
    --jq | --head | --base | --comment | --body | --match-head-commit)
      if [[ $1 == --jq ]]; then filter="$2"; else given[${1#--}]="$2"; fi
      shift 2
      ;;
    --json | --state | -X) shift 2 ;;
    -f)
      given[${2%%=*}]="${2#*=}"
      shift 2
      ;;
    -F)
      given[${2%%=*}]="$(< "${2#*=@}")"
      shift 2
      ;;
    --*) shift ;;
    *)
      words+=("$1")
      shift
      ;;
  esac
done

target="${words[2]-}"
case "${words[*]}" in
  "auth setup-git") ;;
  "pr list")
    shopt -s nullglob
    pulls=("${github}"/[0-9]*.json)
    if ((${#pulls[@]} == 0)); then pulls=(/dev/null); fi
    jq -s --arg head "${given[head]}" --arg base "${given[base]}" \
      'map(select(.state == "OPEN" and .headRefName == $head and .baseRefName == $base))' "${pulls[@]}" | jq -r "${filter}"
    ;;
  "pr view "*)
    branch="$(jq -r .headRefName "${github}/${target}.json")"
    oid="$(git -C "${origin}" rev-parse "refs/heads/${branch}")"
    jq -r --arg oid "${oid}" ". + {headRefOid: \$oid} | ${filter}" "${github}/${target}.json"
    ;;
  "pr close "*)
    branch="$(jq -r .headRefName "${github}/${target}.json")"
    git -C "${origin}" update-ref -d "refs/heads/${branch}"
    change "${target}" '.state = "CLOSED" | .comments += [env.TEXT]' "${given[comment]}"
    ;;
  "pr comment "*)
    change "${target}" '.comments += [env.TEXT]' "${given[body]}"
    ;;
  "pr merge "*)
    push_late merge
    branch="$(jq -r .headRefName "${github}/${target}.json")"
    head="$(git -C "${origin}" rev-parse "refs/heads/${branch}")"
    if [[ ${given[match-head-commit]-${head}} != "${head}" ]]; then
      fail "Head branch was modified. Review and try the merge again."
    fi
    message="$(jq -r .title "${github}/${target}.json")"
    parents=(-p refs/heads/main)
    commit="$(join refs/heads/main "${head}")"
    git -C "${origin}" update-ref refs/heads/main "${commit}"
    change "${target}" '.state = "MERGED"'
    ;;
  "api repos/owner/repo/commits/"*)
    sha="$(git -C "${origin}" rev-parse "refs/heads/${words[1]##*/}")"
    jq -nr --arg sha "${sha}" "{sha: \$sha} | ${filter}"
    ;;
  "api repos/owner/repo/merges")
    push_late merges
    branch="refs/heads/${given[base]}"
    if git -C "${origin}" merge-base --is-ancestor "${given[head]}" "${branch}"; then exit 0; fi
    message="${given[commit_message]}"
    parents=(-p "${branch}" -p "${given[head]}")
    sha="$(join "${branch}" "${given[head]}")"
    git -C "${origin}" update-ref "${branch}" "${sha}"
    git -C "${origin}" log -1 --format='%H %P' "${sha}" | jq -Rr "split(\" \") | {sha: .[0], parents: .[1:] | map({sha: .})} | ${filter}"
    ;;
  "api repos/owner/repo/pulls")
    number=1
    while [[ -e ${github}/${number}.json ]]; do number=$((number + 1)); done
    jq -n --argjson number "${number}" --arg head "${given[head]}" --arg base "${given[base]}" --arg title "${given[title]}" --arg body "${given[body]}" \
      '{number: $number, state: "OPEN", headRefName: $head, baseRefName: $base, title: $title, body: $body, isCrossRepository: false, comments: []}' > "${github}/${number}.json"
    jq -r "${filter}" "${github}/${number}.json"
    ;;
  "api repos/owner/repo/pulls/"*)
    number="${words[1]##*/}"
    change "${number}" '.title = env.TEXT | .body = env.BODY' "${given[title]}" "${given[body]}"
    jq -r "${filter}" "${github}/${number}.json"
    ;;
  *) fail "fake_github.sh does not know: ${words[*]}" ;;
esac
