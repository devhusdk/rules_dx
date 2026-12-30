#!/usr/bin/env bash
set -euo pipefail
set +e
f=bazel_tools/tools/bash/runfiles/runfiles.bash
# shellcheck source=/dev/null
source "${RUNFILES_DIR:-/dev/null}/${f}" 2>/dev/null ||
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
language="${name%_api_runfiles_only}"
copy="$(mktemp -d "${PWD}/runfiles_only.XXXXXX")"
trap 'chmod -R u+w "${copy}"; rm -rf "${copy}"' EXIT
cp -RL "${RUNFILES_DIR}/." "${copy}"
rm -f "${copy}/MANIFEST"
unset RUNFILES_MANIFEST_FILE
framework="$(<"${copy}/_main/dotnet/target_framework")"
for launcher in "${copy}/_main/tools/docs/dotnet/${language}/${language}_api_upstream/${framework}/${language}_api_upstream.dll."{sh,bat}; do
  [[ -e ${launcher} ]] && break
done
RUNFILES_DIR="${copy}" "${launcher}" "$@"
