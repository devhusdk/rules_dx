#!/usr/bin/env bash
set -euo pipefail
version="${RELEASE_TAG:?}"
version="${version#v}"
if [[ ${CELLS_VERSION:?} != "${version}" ]]; then
  echo "want ${version}, got ${CELLS_VERSION}" >&2
  exit 1
fi
if [[ ${CELLS_SHA:?} != "${CANDIDATE_COMMIT:?}" ]]; then
  echo "want ${CANDIDATE_COMMIT}, got ${CELLS_SHA}" >&2
  exit 1
fi
platform_list="$(jq -r '.[]' <<< "${PLATFORMS:?}")"
mapfile -t platforms <<< "${platform_list}"
scripts="$(realpath "$0")"
scripts="${scripts%/*}"
bundle_assets=//cli/prebuilt:python_bundle_assets
bazel build "${bundle_assets}" --noshow_progress
execution_root="$(bazel info execution_root)"
built="$(bazel cquery --output=files "${bundle_assets}")"
mapfile -t bundles < "${execution_root}/${built}"
cd out
sums="$(mktemp)"
trap 'rm -f "${sums}"' EXIT
gazelle_sums=dx-gazelle-sha256sums.txt
jar_sums=dx-jar-sha256sums.txt
haskell_sums=dx-haskell-sha256sums.txt
tool_sums=dx-tool-sha256sums.txt
: > "${gazelle_sums}"
: > "${jar_sums}"
: > "${haskell_sums}"
: > "${tool_sums}"
files=(dx-sha256sums.txt dx-sha256sums.txt.sigstore.json "${gazelle_sums}")

need() {
  local file
  for file in "$@"; do
    if [[ ! -s ${file} ]]; then
      echo "want a non-empty out/${file}" >&2
      exit 1
    fi
  done
}

add_listed() {
  local manifest=$1 file=$2
  need "${file}"
  sha256sum "${file}" >> "${manifest}"
  files+=("${file}")
}

add_with_sum() {
  local file=$1
  need "${file}"
  sha256sum "${file}" > "${file}.sha256"
  files+=("${file}" "${file}.sha256")
}

add_archive() {
  local archive=$1
  need "${archive}" "${archive}.sha256" "${archive}.spdx.json"
  cat "${archive}.sha256" >> "${sums}"
  files+=("${archive}" "${archive}.sha256")
  add_listed "${sums}" "${archive}.spdx.json"
}

for platform in "${platforms[@]}"; do
  cell="${platform/_/-}"
  asset="dx-${cell}"
  case "${platform}" in
    windows_*)
      archive="${asset}.zip"
      shim="dx-shim-${cell}.exe"
      need "${archive}"
      unzip -p "${archive}" dx.exe > "${asset}"
      ;;
    *)
      archive="${asset}.tar.gz"
      shim="dx-shim-${cell}"
      need "${archive}"
      tar -xzOf "${archive}" dx > "${asset}"
      ;;
  esac
  add_with_sum "${asset}"
  cat "${asset}.sha256" >> "${sums}"
  add_archive "${archive}"
  add_with_sum "dx-gazelle-${cell}"
  cat "dx-gazelle-${cell}.sha256" >> "${gazelle_sums}"
  need "${shim}"
  read -r hash _ < "${asset}.sha256"
  if ! grep -qaF "${hash}" "${shim}"; then
    echo "out/${shim} does not hold the sha256 of out/${asset}" >&2
    exit 1
  fi
  add_with_sum "${shim}"
  noticed=(buf-diff quality-exec quality-markdown quality-notebook quality-xml terraform-preflight)
  natives=(launcher go ldoc-main runtime "${noticed[@]}")
  if [[ ${platform} == windows_* ]]; then
    natives+=(msvc-link)
    add_archive "${asset}-pdb.zip"
  fi
  for native in "${natives[@]}"; do
    add_with_sum "dx-${native}-${cell}"
    cat "dx-${native}-${cell}.sha256" >> "${sums}"
  done
  for native in "${noticed[@]}"; do
    add_listed "${sums}" "dx-${native}-${cell}-LICENSE"
  done
done
add_listed "${sums}" dx-ldoc-main-LICENSE
for jar in avro-union dokka-extract javac-check javadoc-extract jmh-generate jvm-host kotlinc-check scalac-check scaladoc-extract; do
  add_listed "${jar_sums}" "dx-${jar}-any.jar"
done
for asset in dx-hpc-lcov-linux-x86_64 dx-hpc-lcov-linux-arm64 dx-hpc-lcov-macos-arm64 dx-hpc-lcov-windows-x86_64 dx-haskell-gmp-LICENSE dx-haskell-gmp-source.tar.xz dx-haskell-gmp-source.patch dx-haskell-gmp-ghc-source.tar.xz; do
  add_listed "${haskell_sums}" "${asset}"
done
for bundle in "${bundles[@]}"; do
  add_listed "${tool_sums}" "${bundle}"
done
files+=("${jar_sums}" "${haskell_sums}" "${tool_sums}")
printf '%s\n' "${files[@]}" > files.list
LC_ALL=C sort -k2 "${sums}" > dx-sha256sums.txt
bash "${scripts}/check_sums.sh" .
