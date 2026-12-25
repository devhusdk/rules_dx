#!/usr/bin/env bash
set -euo pipefail
phase=$1
task="$(printf '%s' "${DX_TASK:?}" | tr -c 'a-z0-9_' '_' | cut -c1-40)"
scope="$(printf '%s' "${DX_SCOPE:?}" | tr -c 'A-Za-z0-9_.-' '_' | cut -c1-60)"
url="${GITHUB_SERVER_URL:?}/${GITHUB_REPOSITORY:?}/actions/runs/${GITHUB_RUN_ID:?}"
read -ra platforms <<< "${DX_PLATFORMS-}"
for platform in ${platforms[@]+"${platforms[@]}"}; do
  if [[ ! ${platform} =~ ^[a-z0-9_]{1,40}$ ]]; then
    continue
  fi
  case "${phase}" in
    pending)
      state=pending
      description="$(printf '%s %s' "${task}" "${DX_SCOPE}" | tr '\n' ' ' | cut -c1-140)"
      ;;
    final)
      case " ${DX_RESULTS-} " in
        *" ${platform}=success "*) state=success description="evidence passed" ;;
        *" ${platform}=failure "*) state=failure description="evidence failed" ;;
        *) state=error description="run ended without a result" ;;
      esac
      ;;
    *)
      echo "post_status.sh: the phase is pending or final, not ${phase}" >&2
      exit 2
      ;;
  esac
  gh api "repos/${GITHUB_REPOSITORY}/statuses/${GITHUB_SHA:?}" \
    -f "state=${state}" \
    -f "context=evidence/${platform}/${task}/${scope}${DX_STATUS_SUFFIX-}" \
    -f "target_url=${url}" \
    -f "description=${description}"
done
