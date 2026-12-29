#!/usr/bin/env bash
set -euo pipefail
workflow_ref="${WORKFLOW_REF:?job.workflow_ref is empty}"
sha="${SHA:?}"
cells=release-cells
targets=(//cli/cli:dx //deploy/private/release:release_cell //deploy/private/release:release_matrix)
bazel build --config=dx_build_release "${targets[@]}"
root="$(bazel info --config=dx_build_release execution_root)"
built=()
for target in "${targets[@]}"; do
  file="$(bazel cquery --config=dx_build_release --output=files "${target}")"
  built+=("${root}/${file}")
done
dx="${built[0]}"
tool="${built[1]}"
matrix="${RUNNER_TEMP:?}/release_matrix.json"
bash "$(dirname "$0")/../publish/release_cells_of.sh" "${built[2]}" >"${matrix}"
mkdir -p "${cells}"
version="$("${tool}" version --exe "${dx}")"
{
  echo "version=${version}"
  echo "sha=${sha}"
  echo "workflow_ref=${workflow_ref}"
} >>"${GITHUB_OUTPUT:?}"
status=0
"${tool}" verify \
  --matrix "${matrix}" \
  --records "${cells}" \
  --archives "${cells}" \
  --sha "${sha}" \
  --version "${version}" \
  --workflow-ref "${workflow_ref}" >"${cells}/verification.txt" || status=$?
cat "${cells}/verification.txt"
{
  echo "## Release cells"
  echo ""
  echo "version \`${version}\`, commit \`${sha}\`"
  echo ""
  echo '```'
  cat "${cells}/verification.txt"
  echo '```'
} >>"${GITHUB_STEP_SUMMARY:?}"
exit "${status}"
