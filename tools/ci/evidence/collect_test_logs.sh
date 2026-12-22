#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence/testlogs"
mkdir -p "${out}"
[[ -e bazel-testlogs ]] || exit 0
logs="$(find -L bazel-testlogs/ -name test.outputs -prune -o -name test.log -print)"
while read -r log; do
  [[ -n ${log} ]] || continue
  dir="${log%/test.log}"
  copy="${out}/${dir#bazel-testlogs/}"
  mkdir -p "${copy}"
  for name in test.log test.xml coverage.dat test.outputs; do
    if [[ -e ${dir}/${name} ]]; then
      cp -RL "${dir}/${name}" "${copy}/" || true
    fi
  done
done <<< "${logs}"
