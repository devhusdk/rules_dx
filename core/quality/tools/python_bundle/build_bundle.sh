#!/usr/bin/env bash
set -euo pipefail
: "${PYTHON_EXEC:?}" "${PACK_BUNDLE:?}"
out_dir="$(dirname "$1")"
out_dir="$(cd "${out_dir}" && pwd)"
out="${out_dir}/${1##*/}"
uv="$(realpath "$2")"
platform="$3"
project="$4"
package="$5"
main="$6"
shift 6
work="$(mktemp -d "${out_dir}/b.XXXXXX")"
trap 'rm -rf "${work}"' EXIT
root="${work}/bundle"
site="${root}/site-packages"
mkdir -p "${site}"
export UV_CACHE_DIR="${work}/uv-cache" HOME="${work}" UV_PYTHON_DOWNLOADS=never LC_ALL=C
"${uv}" tree --frozen --universal --no-dedupe --project "${project}" --package "${package}" |
  sed -E 's/^[^[:alnum:]]*//; s/[][ ].*//' | sort -u >"${work}/closure.txt"
grep -qx "${package}" "${work}/closure.txt" || {
  echo "${project} locks no ${package}" >&2
  exit 1
}
"${uv}" export --frozen --no-emit-project --no-annotate --no-header --format requirements-txt --project "${project}" -o "${work}/locked.txt" >/dev/null
awk 'NR == FNR { keep[$1] = 1; next } /^[^ ]/ { name = $0; sub(/[=; ].*/, "", name); on = (name in keep) } on' \
  "${work}/closure.txt" "${work}/locked.txt" >"${work}/requirements.txt"
"${uv}" pip install --require-hashes --only-binary :all: --no-deps --python-platform "${platform}" --python-version 3.12 \
  --python "${PYTHON_EXEC}" --target "${site}" -r "${work}/requirements.txt"
rm -rf "${site:?}/bin" "${site:?}"/*-stubs
for record in "${site}"/*.dist-info/RECORD; do
  grep -vE '^(bin|[^/]+-stubs)/' "${record}" >"${work}/RECORD" || true
  mv "${work}/RECORD" "${record}"
done
cp "${main}" "$@" "${site}/"
find "${site}" -name __pycache__ -type d -prune -exec rm -rf {} +
"${PYTHON_EXEC}" -I "${PACK_BUNDLE}" "${root}" "${out}"
