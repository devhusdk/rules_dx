#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence/testlogs"
mkdir -p "${out}"
[[ -e bazel-testlogs ]] || exit 0
cd bazel-testlogs/
files=()
unreadable=()
while IFS= read -r -d '' path; do
  if [[ -d ${path} ]]; then
    [[ -r ${path} && -x ${path} ]] || unreadable+=("${path}")
    continue
  fi
  case "${path}" in
    */test.outputs/*) test="${path%%/test.outputs/*}" ;;
    */test.log | */test.xml | */coverage.dat) test="${path%/*}" ;;
    *) continue ;;
  esac
  if [[ ! -e ${test}/test.log && ! -L ${test}/test.log ]]; then
    continue
  elif [[ ! -e ${path} ]]; then
    echo "skipped, a link to nothing: ${path}" >&2
  elif [[ -r ${path} ]]; then
    files+=("${path}")
  else
    unreadable+=("${path}")
  fi
done < <(find -L . \( -type f -o -type d -o -type l \) -print0 || true)
if ((${#files[@]})); then
  printf '%s\0' "${files[@]}" | tar -chf - --null -T - | (cd "${out}" && tar -xf -)
fi
if ((${#unreadable[@]})); then
  printf 'cannot read: %s\n' "${unreadable[@]}" >&2
  exit 1
fi
