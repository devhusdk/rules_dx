#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence/testlogs"
listing="${RUNNER_TEMP}/test_logs.list"
mkdir -p "${out}"
[[ -e bazel-testlogs ]] || exit 0
cd bazel-testlogs/
files=()
failed=0
directories=(.)
for ((next = 0; next < ${#directories[@]}; next++)); do
  find "${directories[next]}/" \( -type f -o -type l \) -print0 > "${listing}" || failed=1
  while IFS= read -r -d '' path; do
    if [[ -L ${path} && -d ${path} ]]; then
      above="${path%/*}"
      while [[ ${above} == */* && ! ${path} -ef ${above} ]]; do
        above="${above%/*}"
      done
      if [[ ${path} -ef ${above} ]]; then
        echo "skipped, a link to a directory it is in: ${path}" >&2
      else
        directories+=("${path}")
      fi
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
      echo "cannot read: ${path}" >&2
      failed=1
    fi
  done < "${listing}"
done
rm "${listing}"
if ((${#files[@]})); then
  printf '%s\0' "${files[@]}" | tar -chf - --null -T - | (cd "${out}" && tar -xf -)
fi
exit "${failed}"
