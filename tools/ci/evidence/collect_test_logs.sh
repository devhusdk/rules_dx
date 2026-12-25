#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence/testlogs"
mkdir -p "${out}"
[[ -e bazel-testlogs ]] || exit 0
cd bazel-testlogs/
logs="$(find -L . -name test.outputs -prune -o -name test.log -print)"
[[ -n ${logs} ]] || exit 0
while read -r log; do
  for name in test.log test.xml coverage.dat test.outputs; do
    file="${log%/*}/${name}"
    if [[ -e ${file} ]]; then
      printf '%s\0' "${file}"
    fi
  done
done <<< "${logs}" | { tar -chf - --null -T - || true; } | (cd "${out}" && tar -xf -)
