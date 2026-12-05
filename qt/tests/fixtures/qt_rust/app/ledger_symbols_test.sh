#!/bin/bash
set -eu

nm="$1"
binary="$2"
root="$(cd "$(dirname "$binary")" && pwd)"
images=("$binary")
found="${TEST_TMPDIR:-/tmp}/found.txt"
libraries="${TEST_TMPDIR:-/tmp}/libraries.txt"
find -L "${TEST_SRCDIR:-$root}" \( -name '*.dylib' -o -name '*.so' -o -name '*.so.*' \) -not -path '*/external/llvm*' >"$found" 2>/dev/null || true
sort -u "$found" >"$libraries"
while IFS= read -r library; do
	images+=("$library")
done <"$libraries"

defined="${TEST_TMPDIR:-/tmp}/defined.txt"
undefined="${TEST_TMPDIR:-/tmp}/undefined.txt"
listing="${TEST_TMPDIR:-/tmp}/listing.txt"
: >"$defined"
: >"$undefined"
for image in "${images[@]}"; do
	echo "== $image"
	"$nm" --defined-only "$image" >"$listing" || exit 1
	{ grep 'cxxbridge1\$' "$listing" || true; } | tee -a "$defined"
	"$nm" --undefined-only "$image" >"$listing" || exit 1
	{ grep 'cxxbridge1\$' "$listing" || true; } | tee -a "$undefined"
done

defined_names="${TEST_TMPDIR:-/tmp}/defined_names.txt"
undefined_raw="${TEST_TMPDIR:-/tmp}/undefined_raw.txt"
undefined_names="${TEST_TMPDIR:-/tmp}/undefined_names.txt"
awk '{print $NF}' "$defined" >"$defined_names"
awk '{print $NF}' "$undefined" >"$undefined_raw"
sort -u "$undefined_raw" >"$undefined_names"
missing=0
while read -r name; do
	[[ -n $name ]] || continue
	if ! grep -qxF -- "$name" "$defined_names"; then
		echo "undefined everywhere: $name" >&2
		missing=1
	fi
done <"$undefined_names"
exit "$missing"
