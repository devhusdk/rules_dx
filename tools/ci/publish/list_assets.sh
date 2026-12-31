#!/usr/bin/env bash
set -euo pipefail
version="${RELEASE_TAG:?}"
version="${version#v}"
source="rules_dx-${version}.tar.gz"
docs="rules_dx-${version}.docs.tar.gz"
list() {
  local out=$1 file
  local paths=()
  shift
  for file in "$@"; do
    case "${file}" in
    *.sigstore.json | *.intoto.jsonl)
      if [[ ${DRY_RUN:?} == true ]]; then
        continue
      fi
      ;;
    *) ;;
    esac
    if [[ ! -s out/${file} ]]; then
      echo "want a non-empty out/${file}" >&2
      exit 1
    fi
    paths+=("${PWD}/out/${file}")
  done
  printf '%s\n' "${paths[@]}" >"${out}"
}
mapfile -t binaries <out/files.list
list "${RUNNER_TEMP:?}/binaries.txt" "${binaries[@]}"
list "${RUNNER_TEMP}/paths.txt" "${source}" "${source}.sha256" "${source}.intoto.jsonl" "${docs}" "${docs}.intoto.jsonl" source.json
