#!/usr/bin/env bash
set -uo pipefail
version="${CELLS_VERSION?}"
sha="${CELLS_SHA?}"
workspace="${GITHUB_WORKSPACE:?}"
release=//deploy/private/release
stage="${RUNNER_TEMP:?}/publish-dry-run"
cells="${RUNNER_TEMP}/release-cells"
failed=()
found=

run() {
  local name=$1
  shift
  "$@" || {
    echo "::error::${name} failed"
    failed+=("${name}")
  }
}

find_output() {
  found="$(bazel cquery --output=files "$2")" || failed+=("$1")
}

rm -rf "${stage}"
mkdir -p "${stage}" "${cells}"
if ! tar -xzf "${cells}/dx-linux-x86_64.tar.gz" -C "${stage}" dx; then
  find_output fetch_dx //cli/cli:dx
  run fetch_dx cp "${found}" "${stage}/dx"
fi
find_output matrix "${release}:release_matrix"
every_cell="${workspace}/${found}"
run build_release_matrix bazel build "${release}:release_matrix" --noshow_progress
matrix="${stage}/release_matrix.json"
run release_cells_of bash "$(dirname "$0")/release_cells_of.sh" "${every_cell}" >"${matrix}"
run build_release_artifacts bazel build "${release}:release_artifacts" --noshow_progress
find_output release_artifacts_list "${release}:release_artifacts"
echo "${found}" >"${stage}/release-artifacts.txt"
find_output spdx "${release}:sbom_demo_spdx"
run copy_spdx cp "${found}" "${stage}/sbom_demo.spdx.json"
find_output provenance "${release}:sbom_demo_provenance"
run copy_provenance cp "${found}" "${stage}/sbom_demo.provenance.json"
find_output notice "${release}:notice_demo_notice"
run copy_notice cp "${found}" "${stage}/notice_demo.NOTICE"
find_output demo_archive //deploy/private:release_demo_archive
demo_archive="${workspace}/${found}"
find_output notice_manifest "${release}:notice_demo_inventory.txt"
notice_manifest="${workspace}/${found}"
find_output notice_a "${release}:notice_demo_a.txt"
notice_a="${workspace}/${found}"
find_output notice_b "${release}:notice_demo_b.txt"
notice_b="${workspace}/${found}"
run draft_dry_run bazel run //cli/cli:github_draft -- "${stage}/draft" >"${stage}/draft-dry-run.log" 2>&1
run release_tests bazel test "${release}:all" --noshow_progress >"${stage}/release-tests.log" 2>&1
run signing_demo env RELEASE_SIGN_DRY_RUN=1 bazel run "${release}:signing_demo" >"${stage}/signing-dry-run.log" 2>&1
run bcr_demo env BCR_DRY_RUN=1 bazel run "${release}:bcr_demo" >"${stage}/bcr-dry-run.log" 2>&1
run release_driver bazel run "${release}:release_driver" -- v0.0.0-dryrun >"${stage}/human-run-dry-run.log" 2>&1
echo "install verifier refusal proof (no network, publishes nothing):"
run verify_help bazel run //deploy/private/install:dx_verify -- --help >"${stage}/verify-help.txt"
if bazel run //deploy/private/install:dx_verify -- --binary "${stage}/dx" --sha256 deadbeef >"${stage}/verify-refusal.log" 2>&1; then
  echo "::error::expected checksum-only refusal failed"
  failed+=(verify_refusal)
fi
status=0
bazel run "${release}:publish_dry_run_check" -- \
  --matrix "${matrix}" \
  --records "${cells}" \
  --archives "${cells}" \
  --sha "${sha}" \
  --version "${version}" \
  --workflow-ref "${WORKFLOW_REF?}" \
  --sbom-artifact "${demo_archive}" \
  --spdx "${stage}/sbom_demo.spdx.json" \
  --provenance "${stage}/sbom_demo.provenance.json" \
  --notice "${stage}/notice_demo.NOTICE" \
  --notice-manifest "${notice_manifest}" \
  --notice-texts "${notice_a}:${notice_b}" \
  --release-artifacts "${stage}/release-artifacts.txt" \
  --draft-log "${stage}/draft-dry-run.log" \
  --signing-log "${stage}/signing-dry-run.log" \
  --bcr-log "${stage}/bcr-dry-run.log" \
  --human-run-log "${stage}/human-run-dry-run.log" \
  --release-tests-log "${stage}/release-tests.log" \
  --module-bazel "${workspace}/MODULE.bazel" \
  --verify-refusal-log "${stage}/verify-refusal.log" \
  --report "${stage}/dry-run-report.json" | tee "${stage}/verification.txt" || status=$?
{
  echo "## Publish dry-run report"
  echo ""
  echo "- published: **no** (dry run never publishes)"
  echo "- release cells (\`release-cells.yml\`, version \`${version}\`, commit \`${sha}\`):"
  echo '```'
  cat "${stage}/verification.txt"
  cat <<'EOF'
```
- operations (all `not-authorized`, none executed):
```
EOF
  jq -r '.operations[] | "\(.operation) \(.subject): \(.state)"' "${stage}/dry-run-report.json"
  echo '```'
  echo "- failed steps: \`${failed[*]:-none}\`"
} >>"${GITHUB_STEP_SUMMARY:?}"
if ((${#failed[@]} > 0)); then
  exit 1
fi
exit "${status}"
