#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
out="$(cygpath -u "${RUNNER_TEMP:?}")/evidence/rmeta"
log_dir="$(cygpath -m "${out}")"
table="${out}/table.txt"
mkdir -p "${out}"
: > "${table}"
target=//rust/tests:adapter_rmeta_probe
# no-cache makes every round run Clippy here, and keeps the results out of the shared remote cache.
flags=(--noshow_progress --check_visibility=false "--modify_execution_info=Clippy=+no-cache" --noremote_upload_local_results)
startup=()
execroot=

build() {
  bazel ${startup[@]+"${startup[@]}"} build "${flags[@]}" "--execution_log_compact_file=${log_dir}/$1.execlog.zst" "${target}" > "${out}/$1.log" 2>&1 || {
    tail -n 60 "${out}/$1.log"
    exit 1
  }
}

find_rmeta() {
  local found
  mapfile -t found < <(find "${execroot}"/bazel-out/*/bin/core/quality/adapter/quality_adapter_upstream.dx_clippy -name 'libquality_adapter*.rmeta')
  [[ ${#found[@]} -eq 1 ]] || {
    echo "expected one adapter rmeta, found ${#found[@]}: ${found[*]-}" >&2
    exit 1
  }
  echo "${found[0]}"
}

# Runs the adapter's Clippy $2 times in the same execroot, as the rounds $1-1, $1-2 and so on.
rounds() {
  local mode=$1 count=$2 round rmeta sum
  for ((round = 1; round <= count; round++)); do
    if ((round > 1)); then
      rm -f "$(find_rmeta)"
    fi
    build "${mode}-${round}"
    rmeta="$(find_rmeta)"
    sum="$(sha256sum < "${rmeta}" | cut -d' ' -f1)"
    [[ -f "${out}/${sum}.rmeta" ]] || cp "${rmeta}" "${out}/${sum}.rmeta"
    echo "${mode}-${round} ${sum} $(stat -c %s "${rmeta}")" | tee -a "${table}"
  done
}

list_execroot() {
  {
    ls -la "${execroot}/bazel-out"/*/bin/core/quality/adapter/src/
    (cd "${execroot}" && find bazel-out/ \( -name '*.rlib' -o -name '*.rmeta' \) -printf '%p %s %l\n' | sort)
  } > "${out}/$1.files.txt"
}

execroot="$(cygpath -u "$(bazel info execution_root)")"
echo "execroot ${execroot}"

rounds symlinks_on 6
list_execroot symlinks_on

burners=()
for ((i = 0; i < 2 * $(nproc); i++)); do
  (while :; do :; done) &
  burners+=("$!")
done
rm -f "$(find_rmeta)"
rounds symlinks_on_loaded 3
kill "${burners[@]}"
wait "${burners[@]}" 2> /dev/null || true

# Same output base, so every absolute path stays the same.
bazel clean
bazel shutdown
startup=(--nowindows_enable_symlinks)
rounds symlinks_off 6
list_execroot symlinks_off

{
  echo "== rounds per rmeta"
  cut -d' ' -f2 "${table}" | sort | uniq -c
  echo "== the two rmetas of ci.yml run 50948408906"
  for known in 1b51cf61239840886ce8d7d5b5895b60564fb0360a7f10e0296cc0f83ba90615 6d5140522400837c1663ffc4ffda21f301a33329d095d197a345950d0489586f; do
    echo "${known} $(grep -c "${known}" "${table}" || true) rounds"
  done
  modes="$(for mode in symlinks_on symlinks_on_loaded symlinks_off; do
    echo "${mode} $(grep "^${mode}-[0-9]" "${table}" | cut -d' ' -f2 | sort -u | wc -l)"
  done)"
  echo "== different rmetas in each mode"
  echo "${modes}"
  first=
  for file in "${out}"/*.rmeta; do
    if [[ -z "${first}" ]]; then
      first="${file}"
      continue
    fi
    echo "== $(basename "${first}") and $(basename "${file}"): $(cmp -l "${first}" "${file}" | wc -l) bytes differ, at"
    { cmp -l "${first}" "${file}" || true; } | awk '{ at = $1 - 1; if (n == 0 || at > last + 8) { if (n++ < 60) print at } last = at }'
  done
  echo "== verdict"
  if awk '$2 > 1 { found = 1 } END { exit !found }' <<< "${modes}"; then
    echo "NONDETERMINISTIC: one mode wrote different rmetas in one execroot"
  elif [[ "$(cut -d' ' -f2 "${table}" | sort -u | wc -l)" -gt 1 ]]; then
    echo "MODE: every mode repeats its own rmeta, and the modes differ"
  else
    echo "SAME: all rounds wrote one rmeta"
  fi
} 2>&1 | tee "${out}/summary.txt"
