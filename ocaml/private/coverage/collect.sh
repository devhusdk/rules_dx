#!/usr/bin/env bash
set -uo pipefail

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
runfiles_export_envvars
lib=$(rlocation rules_dx/tools/coverage/lib/runfile.sh)
[[ -n ${lib} ]] || {
  echo >&2 "ERROR: cannot find runfile.sh"
  exit 1
}
# shellcheck source=/dev/null
source "${lib}"

: "${DX_BISECT_UPSTREAM:?}"
upstream=$(runfile "${DX_BISECT_UPSTREAM}")
dx_coverage_passthrough "${upstream}" "$@"

work=${TEST_TMPDIR:-$(mktemp -d)}/dx_bisect
mkdir -p "${work}/data"
BISECT_FILE="${work}/data/bisect" BISECT_SILENT=ERR "${upstream}" "$@"
status=$?

if ! compgen -G "${work}/data/*.coverage" >/dev/null; then
  exit "${status}"
fi
: "${DX_BISECT_SOURCES:?}" "${DX_BISECT_REPORT:?}" "${DX_BISECT_WORKSPACE:?}" "${DX_TO_LCOV:?}" "${COVERAGE_DIR:?}"
sources=$(runfile "${DX_BISECT_SOURCES}")
if [[ -f ${sources} && ! -s ${sources} ]]; then
  exit "${status}"
fi
workspace=$(runfile "${DX_BISECT_WORKSPACE}")
if ! "$(runfile "${DX_BISECT_REPORT}")" cobertura --ignore-missing-files \
  --source-path "${workspace}" \
  --coverage-path "${work}/data" "${work}/cobertura.xml"; then
  echo "dx: bisect-ppx-report failed" >&2
  exit 1
fi
if ! DX_RUNTIME_TOOL=to_lcov "$(runfile "${DX_TO_LCOV}")" --from cobertura --sources "${sources}" "${work}/cobertura.xml" "${COVERAGE_DIR}/bisect.dat"; then
  exit 1
fi
exit "${status}"
