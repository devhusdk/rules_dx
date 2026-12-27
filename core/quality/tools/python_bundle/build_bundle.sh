#!/usr/bin/env bash
set -euo pipefail
: "${PYTHON_EXEC:?}" "${PACK_BUNDLE:?}"
out_dir="$(dirname "$1")"
out_dir="$(cd "${out_dir}" && pwd)"
out="${out_dir}/${1##*/}"
uv="$(realpath "$2")"
platform="$3"
main="$4"
shift 4
modules=()
while [[ $1 != -- ]]; do
  modules+=("$1")
  shift
done
shift
work="$(mktemp -d "${out_dir}/b.XXXXXX")"
trap 'rm -rf "${work}"' EXIT
root="${work}/bundle"
site="${root}/site-packages"
mkdir -p "${site}"
export UV_CACHE_DIR="${work}/uv-cache" HOME="${work}" UV_PYTHON_DOWNLOADS=never LC_ALL=C
links="${work}/wheels"
mkdir "${links}"
requirements=()
for wheel in "$@"; do
  cp "${wheel}" "${links}/"
  name="${wheel##*/}"
  version="${name#*-}"
  requirements+=("${name%%-*}==${version%%-*}")
done
"${uv}" pip install --offline --no-index --find-links "${links}" --only-binary :all: --no-deps --python-platform "${platform}" \
  --python "${PYTHON_EXEC}" --target "${site}" "${requirements[@]}"
rm -rf "${site:?}/bin" "${site:?}"/*-stubs
rm -f "${site}"/*.dist-info/uv_cache.json
for record in "${site}"/*.dist-info/RECORD; do
  grep -vE '^(bin|[^/]+-stubs)/|^[^/]+\.dist-info/uv_cache\.json,' "${record}" >"${work}/RECORD" || true
  mv "${work}/RECORD" "${record}"
done
cp "${main}" "${modules[@]}" "${site}/"
find "${site}" -name __pycache__ -type d -prune -exec rm -rf {} +
"${PYTHON_EXEC}" -I "${PACK_BUNDLE}" "${root}" "${out}"
