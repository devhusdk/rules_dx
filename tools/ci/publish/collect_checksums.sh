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
platform_list="$(jq -r '.[]' <<<"${PLATFORMS:?}")"
mapfile -t platforms <<<"${platform_list}"
scripts="$(realpath "$0")"
scripts="${scripts%/*}"
release_assets=//cli/prebuilt:release_assets
bazel build "${release_assets}" --noshow_progress
execution_root="$(bazel info execution_root)"
built="$(bazel cquery --output=files "${release_assets}")"
mapfile -t shipped <"${execution_root}/${built}"
cd out
sums="$(mktemp)"
trap 'rm -f "${sums}"' EXIT
gazelle_sums=dx-gazelle-sha256sums.txt
jar_sums=dx-jar-sha256sums.txt
haskell_sums=dx-haskell-sha256sums.txt
tool_sums=dx-tool-sha256sums.txt
: >"${gazelle_sums}"
: >"${jar_sums}"
: >"${haskell_sums}"
: >"${tool_sums}"
declare -A manifests=(
  [cell]="${sums}"
  [gazelle]="${gazelle_sums}"
  [go]="${sums}"
  [haskell]="${haskell_sums}"
  [jars]="${jar_sums}"
  [python]="${tool_sums}"
)
declare -A binaries=() cells=() notices=() shims=()
once=()
for line in "${shipped[@]}"; do
  read -r job kind platform asset _ <<<"${line}"
  if [[ -z ${manifests[${job}]:-} ]]; then
    echo "no checksum manifest for the release job of: ${line}" >&2
    exit 1
  fi
  case "${kind}" in
  dx) cells[${platform}]="${asset}" ;;
  shim) shims[${platform}]="${asset}" ;;
  binary) binaries[${platform}]+="${job} ${asset}"$'\n' ;;
  notice) notices[${platform}]+="${job} ${asset}"$'\n' ;;
  file | license)
    if [[ ${platform} == any || " ${platforms[*]} " == *" ${platform} "* ]]; then
      once+=("${job} ${asset}")
    fi
    ;;
  *)
    echo "unknown kind of release asset: ${line}" >&2
    exit 1
    ;;
  esac
done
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
  sha256sum "${file}" >>"${manifest}"
  files+=("${file}")
}

add_with_sum() {
  local file=$1
  need "${file}"
  sha256sum "${file}" >"${file}.sha256"
  files+=("${file}" "${file}.sha256")
}

add_archive() {
  local archive=$1
  need "${archive}" "${archive}.sha256" "${archive}.spdx.json"
  cat "${archive}.sha256" >>"${sums}"
  files+=("${archive}" "${archive}.sha256")
  add_listed "${sums}" "${archive}.spdx.json"
}

for platform in "${platforms[@]}"; do
  asset="${cells[${platform}]:?no release asset of dx for ${platform}}"
  shim="${shims[${platform}]:?no release asset of the shim for ${platform}}"
  case "${platform}" in
  windows_*)
    archive="${asset}.zip"
    need "${archive}"
    unzip -p "${archive}" dx.exe >"${asset}"
    add_archive "${asset}-pdb.zip"
    ;;
  *)
    archive="${asset}.tar.gz"
    need "${archive}"
    tar -xzOf "${archive}" dx >"${asset}"
    ;;
  esac
  need "${asset}"
  hashed="$(sha256sum "${asset}")"
  echo "${hashed}" >>"${sums}"
  add_archive "${archive}"
  need "${shim}"
  read -r hash _ <<<"${hashed}"
  if ! grep -qaF "${hash}" "${shim}"; then
    echo "out/${shim} does not hold the sha256 of out/${asset}" >&2
    exit 1
  fi
  add_with_sum "${shim}"
  cat "${shim}.sha256" >>"${sums}"
  while read -r job binary; do
    add_with_sum "${binary}"
    cat "${binary}.sha256" >>"${manifests[${job}]}"
  done <<<"${binaries[${platform}]%$'\n'}"
  while read -r job notice; do
    add_listed "${manifests[${job}]}" "${notice}"
  done <<<"${notices[${platform}]%$'\n'}"
done
for line in "${once[@]}"; do
  read -r job asset <<<"${line}"
  add_listed "${manifests[${job}]}" "${asset}"
done
files+=("${jar_sums}" "${haskell_sums}" "${tool_sums}")
printf '%s\n' "${files[@]}" >files.list
LC_ALL=C sort -k2 "${sums}" >dx-sha256sums.txt
bash "${scripts}/check_sums.sh" .
