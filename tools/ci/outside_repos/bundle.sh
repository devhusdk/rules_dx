#!/usr/bin/env bash
set -euo pipefail
bundle="${RUNNER_TEMP:?}/bundle"
source="${RUNNER_TEMP}/source"
mkdir -p "${bundle}/bin"
printed="$(dx --version)"
version="${printed#dx }"
bazel run //deploy/private/release:source_archive -- "v${version}" "${GITHUB_SHA:?}" "${source}"
cp "${source}/rules_dx-${version}.tar.gz" "${bundle}/rules_dx.tar.gz"
bazel build //tools/ci/outside_repos:outside_repos_bin
dx_path="$(command -v dx)"
bazel_path="$(command -v bazel)"
cp -L bazel-bin/tools/ci/outside_repos/outside_repos_bin "${dx_path}" "${bazel_path}" "${bundle}/bin/"
cp tools/ci/outside_repos/repos.json "${bundle}/"
repos="$(jq -c --arg only "${ONLY?}" '[.[].url | split("/") | last] as $all
	| ($only | split(" ") | map(select(. != ""))) as $named
	| if $named - $all != [] then error("repos.json has no project named \($named - $all | join(", "))")
	elif $named == [] then $all else $named end' tools/ci/outside_repos/repos.json)"
echo "repos=${repos}" >>"${GITHUB_OUTPUT:?}"
