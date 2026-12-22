#!/usr/bin/env bash
set -euo pipefail
key="${KEY:?}"
tag="${TAG:?}"
summary="${GITHUB_STEP_SUMMARY:?}"
cd "${RUNNER_TEMP:?}/consumer"

expect_download() {
  local name=$1 label=$2 want="dx_prebuilt/${key}/$3" files
  files="$(bazel cquery --output=files "${label}")"
  echo "${files}"
  if [[ ${files} != *"${want}"* ]]; then
    echo "${label} is not the ${want} download" >&2
    exit 1
  fi
  echo "- ${name}: ${files}" >> "${summary}"
}

printed="$(bazel run @rules_dx//dx/launch:dx -- --version)"
echo "${printed}"
if [[ ${printed} != *"${tag#v}"* ]]; then
  echo "dx printed '${printed}', want ${tag#v}" >&2
  exit 1
fi
{
  echo "### ${CELL:?}"
  echo "- registry: ${REGISTRY:?}"
  echo "- version: ${printed}"
} >> "${summary}"
expect_download dx @rules_dx//dx/launch:dx dx
expect_download topiary @rules_dx//rust/private/quality/tools:topiary_tool topiary
expect_download progenitor @rules_dx//rust/private/quality/tools:progenitor_tool progenitor
expect_download dx_golint @rules_dx//config:tool_golint dx_golint
bazel build @rules_dx//config:tool_modfmt
root="$(bazel info execution_root)"
modfmt="$(bazel cquery --output=files @rules_dx//config:tool_modfmt)"
"${root}/${modfmt}" -c
case "${key}" in
  linux_*)
    expect_download kcov @rules_dx//tools/coverage/kcov:kcov_or_none kcov
    expect_download to_lcov @rules_dx//tools/coverage/kcov:to_lcov_or_none runtime
    ;;
  macos_*) expect_download sancov @rules_dx//tools/coverage/sancov:launcher_or_none runtime ;;
  windows_aarch64)
    pkl=@rules_dx//java/private/quality/tools:pkl_lsp
    actions="$(bazel aquery --output=text "mnemonic(\"JarLspNatives\", ${pkl})")"
    echo "${actions}"
    for download in "dx_tree_sitter_prebuilt_${key}/file/tree-sitter.dll" "dx_tree_sitter_pkl_prebuilt_${key}/file/tree-sitter-pkl.dll"; do
      if [[ ${actions} != *"${download}"* ]]; then
        echo "${pkl} natives do not pack the ${download} download" >&2
        exit 1
      fi
    done
    if [[ ${actions} == *jvm_tree_sitter* ]]; then
      echo "${pkl} natives build tree-sitter from source" >&2
      exit 1
    fi
    bazel build --output_groups=natives "${pkl}"
    natives="$(bazel cquery --output=files --output_groups=natives "${pkl}")"
    test -s "${root}/${natives}"
    echo "- pkl_lsp natives: ${natives}" >> "${summary}"
    ;;
  *) ;;
esac
