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
language="${name%_api_runfiles_only}"
copy="$(mktemp -d "${PWD}/runfiles_only.XXXXXX")"
trap 'chmod -R u+w "${copy}"; rm -rf "${copy}"' EXIT
cp -RL "${RUNFILES_DIR}/." "${copy}"
unset RUNFILES_MANIFEST_FILE
RUNFILES_DIR="${copy}" "${copy}/_main/tools/docs/dotnet/${language}/${language}_api_upstream/net10.0/${language}_api_upstream.dll.sh" "$@"
