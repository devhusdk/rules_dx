#!/usr/bin/env bash
set -euo pipefail
if [[ -z ${RUNFILES_DIR:-}${RUNFILES_MANIFEST_FILE:-} && -d $0.runfiles ]]; then
  RUNFILES_DIR="$(cd "$0.runfiles" && pwd)"
  export RUNFILES_DIR
fi
set +e
f=bazel_tools/tools/bash/runfiles/runfiles.bash
manifest_entry="$(grep -sm1 "^${f} " "${RUNFILES_MANIFEST_FILE:-/dev/null}" || true)"
# shellcheck source=/dev/null
source "${RUNFILES_DIR:-/dev/null}/${f}" 2>/dev/null ||
  source "${manifest_entry#* }" 2>/dev/null ||
  source "$0.runfiles/${f}" 2>/dev/null ||
  {
    echo >&2 "ERROR: cannot find ${f}"
    exit 1
  }
f=
set -e
runfiles_export_envvars
name="$(basename "$0")"
name="${name%.exe}"
language="${name%_api_pinned}"
launcher=""
for repo in _main rules_dx+; do
  framework="$(rlocation "${repo}/dotnet/target_framework" 2>/dev/null || true)"
  [[ -n ${framework} && -e ${framework} ]] || continue
  for launcher_rel in "tools/docs/dotnet/${language}/${language}_api_upstream/$(<"${framework}")/${language}_api_upstream.dll."{sh,bat}; do
    launcher="$(rlocation "${repo}/${launcher_rel}" 2>/dev/null || true)"
    [[ -n ${launcher} && -e ${launcher} ]] && break 2
  done
done
if [[ -z ${launcher} || ! -e ${launcher} ]]; then
  echo >&2 "${name}: cannot find the launcher in runfiles"
  exit 2
fi
DX_DRIVER_CWD="${PWD}"
export DX_DRIVER_CWD
cd "${launcher%/"${launcher_rel}"}/.."
exec "${launcher}" "$@"
