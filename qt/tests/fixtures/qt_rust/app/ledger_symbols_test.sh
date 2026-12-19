#!/bin/bash
set -eu

nm="$1"
binary="$2"
binary_dir="$(dirname "${binary}")"
root="$(cd "${binary_dir}" && pwd)"
images=("${binary}")
found="${TEST_TMPDIR:-/tmp}/images.txt"
find -L "${TEST_SRCDIR:-${root}}" \( -name '*.dylib' -o -name '*.so' -o -name '*.so.*' \) -not -path '*/external/llvm*' 2>/dev/null >"${found}" || true
sort -u -o "${found}" "${found}"
while IFS= read -r library; do
  images+=("${library}")
done <"${found}"

defined="${TEST_TMPDIR:-/tmp}/defined.txt"
undefined="${TEST_TMPDIR:-/tmp}/undefined.txt"
listing="${TEST_TMPDIR:-/tmp}/listing.txt"
"${nm}" --defined-only "${images[@]}" >"${listing}"
{ grep 'cxxbridge1\$' "${listing}" || true; } | tee "${defined}"
"${nm}" --undefined-only "${images[@]}" >"${listing}"
{ grep 'cxxbridge1\$' "${listing}" || true; } | tee "${undefined}"

defined_names="${TEST_TMPDIR:-/tmp}/defined_names.txt"
undefined_names="${TEST_TMPDIR:-/tmp}/undefined_names.txt"
awk '{print $NF}' "${defined}" >"${defined_names}"
awk '{print $NF}' "${undefined}" >"${undefined_names}"
sort -u -o "${undefined_names}" "${undefined_names}"

missing=0
while read -r name; do
  [[ -n ${name} ]] || continue
  if ! grep -qxF -- "${name}" "${defined_names}"; then
    echo "undefined everywhere: ${name}" >&2
    missing=1
  fi
done <"${undefined_names}"
exit "${missing}"
