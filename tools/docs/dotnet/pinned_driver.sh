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
DX_DOTNET_LAUNCHER="tools/docs/dotnet/${language}/${language}_api_upstream/net10.0/${language}_api_upstream.dll.sh"
launcher="$(rlocation "_main/${DX_DOTNET_LAUNCHER}" 2>/dev/null || true)"
if [[ -z ${launcher} || ! -e ${launcher} ]]; then
  launcher="$(rlocation "rules_dx+/${DX_DOTNET_LAUNCHER}")"
fi
DX_DRIVER_CWD="${PWD}"
export DX_DRIVER_CWD
cd "${launcher%/"${DX_DOTNET_LAUNCHER}"}/.."
exec "${launcher}" "$@"
