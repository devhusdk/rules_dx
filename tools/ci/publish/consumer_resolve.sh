#!/usr/bin/env bash
set -euo pipefail
tag="${TAG:?}"
version="${tag#v}"
repo="${GITHUB_REPOSITORY:?}"
temp="${RUNNER_TEMP:?}"
name="rules_dx-${version}"
mkdir "${temp}/consumer"
cd "${temp}/consumer"
gh release download "${tag}" --repo "${repo}" \
  --pattern source.json \
  --pattern "${name}.tar.gz" \
  --pattern "${name}.tar.gz.intoto.jsonl"
gh release download "${tag}" --repo "${repo}_prebuilts" \
  --pattern dx-sha256sums.txt.sigstore.json \
  --pattern "${ARCHIVE:?}"
prefix="$(jq -r 'if (.strip_prefix // "") == "" then "" else .strip_prefix + "/" end' source.json)"
tar -xzOf "${name}.tar.gz" "${prefix}.bazelversion" >.bazelversion
test -s .bazelversion
echo "common --repo_env=DO_NOT_TRACK=1" >.bazelrc
echo "bazel_dep(name = \"rules_dx\", version = \"${version}\")" >MODULE.bazel
published="$(curl -sSL -o /dev/null -w '%{http_code}' "https://bcr.bazel.build/modules/rules_dx/${version}/source.json")"
if [[ ${published} == 200 ]]; then
  registry=bcr
elif [[ ${published} != 404 ]]; then
  echo "bcr.bazel.build answered ${published} for rules_dx ${version}, so whether it is published is unknown." >&2
  exit 1
else
  module="${temp}/registry/modules/rules_dx"
  mkdir -p "${module}/${version}"
  jq -n --arg repo "${repo}" --arg version "${version}" '{
    homepage: ("https://github.com/" + $repo),
    maintainers: [{github: "devhusdk", name: "devhusdk"}],
    repository: ["github:" + $repo],
    versions: [$version],
    yanked_versions: {}
  }' >"${module}/metadata.json"
  cp source.json "${module}/${version}/source.json"
  tar -xzOf "${name}.tar.gz" "${prefix}MODULE.bazel" >"${module}/${version}/MODULE.bazel"
  test -s "${module}/${version}/MODULE.bazel"
  registry="file://${temp}/registry"
  if [[ ${KEY:?} == windows_* ]]; then
    root="$(cygpath -m "${temp}/registry")"
    registry="file:///${root}"
  fi
  {
    echo "common --registry=${registry}"
    echo "common --registry=https://bcr.bazel.build/"
  } >>.bazelrc
fi
echo "REGISTRY=${registry}" >>"${GITHUB_ENV:?}"
