#!/usr/bin/env bash
set -eo pipefail
evidence="${RUNNER_TEMP:?}/evidence"
log="${evidence}/evidence.log"
covered="${evidence}/build-scripts.txt"
mkdir -p "${evidence}"
: > "${log}"
read -ra patterns <<< "${DX_SCOPE:?}"
read -ra flags <<< "${DX_FLAGS-}"

say() {
  echo "build_scripts: $1" | tee -a "${log}"
}

show_log_when_failed() {
  local status=$?
  if ((status != 0)); then
    cat "${log}"
  fi
}
trap show_log_when_failed EXIT

for pattern in "${patterns[@]}"; do
  if [[ ${pattern} == -* ]]; then
    say "scope cannot hold negative patterns: ${pattern}"
    exit 2
  fi
done
bazel query --noshow_progress "set(${patterns[*]}) except attr(tags, '\bmanual\b', set(${patterns[*]}))" 2>> "${log}" > "${covered}.tops"
if [[ ! -s ${covered}.tops ]]; then
  say "scope holds no targets outside manual"
  exit 2
fi
labels="$(sed 's/.*/"&"/' "${covered}.tops" | tr '\n' ' ')"
universe="set(${labels})"
scope="$(paste -sd, "${covered}.tops")"
printf 'kind("cargo_build_script", deps(%s))\n' "${universe}" > "${covered}.query"
status=0
bazel cquery --keep_going --noshow_progress --collect_code_coverage "${flags[@]}" --query_file="${covered}.query" 2>> "${log}" > "${covered}.raw" || status=$?
if ((status != 0 && status != 3)); then
  exit "${status}"
fi
sort -u "${covered}.raw" | sed -n 's/^\([^ ]*\) (\([0-9a-f]*\))$/\1 \2/p' > "${covered}.instances"
: > "${covered}.labels"
: > "${covered}"
while read -r label hash; do
  on="$(bazel cquery --noshow_progress --collect_code_coverage "--universe_scope=${scope}" "${flags[@]}" "config('${label}', ${hash})" --output=starlark --starlark:expr='str(build_options(target)["//command_line_option:collect_code_coverage"])' 2>> "${log}" < /dev/null)"
  if [[ ${on} != True ]]; then
    continue
  fi
  echo "${label} ${hash}" >> "${covered}.labels"
  echo "== ${label} (${hash})" >> "${covered}"
  printf "somepath(%s, config('%s', %s))\n" "${universe}" "${label}" "${hash}" > "${covered}.path"
  bazel cquery --noshow_progress --collect_code_coverage "--universe_scope=${scope}" "${flags[@]}" --query_file="${covered}.path" 2>> "${log}" >> "${covered}" < /dev/null
done < "${covered}.instances"
count="$(wc -l < "${covered}.labels")"
if ((status == 3)); then
  {
    echo "INCOMPLETE: targets in scope failed analysis; this list omits their deps"
    cat "${covered}"
  } > "${covered}.tmp"
  mv "${covered}.tmp" "${covered}"
  say "INCOMPLETE, analysis failed for some targets; ${count} cargo_build_script instances configured with coverage on among the rest"
  cat "${covered}"
  exit 3
fi
say "${count} cargo_build_script instances configured with coverage on"
cat "${covered}"
