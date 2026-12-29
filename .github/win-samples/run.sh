#!/usr/bin/env bash
set -uo pipefail
work="${RUNNER_TEMP:?}/sample"
rules="${GITHUB_WORKSPACE:?}"
if command -v cygpath >/dev/null; then
  work="$(cygpath -u "${RUNNER_TEMP}")/sample"
  rules="$(cygpath -m "${GITHUB_WORKSPACE}")"
fi
if [[ ${SAMPLE:?} == petclinic ]]; then
  git clone -q https://github.com/spring-projects/spring-petclinic "${work}"
  git -C "${work}" checkout -q 3be767b
else
  cp -r ".github/win-samples/${SAMPLE}" "${work}"
  git -C "${work}" init -q
  git -C "${work}" add -A
  git -C "${work}" -c user.name=ci -c user.email=ci@example.invalid commit -q -m init
fi
cp .bazelversion "${work}/.bazelversion"
cd "${work}" || exit 1
license=visual-studio-build-tools
dx init --apply --no-generate --accept-license "${license}" --output=json || exit 1
printf '\nlocal_path_override(\n    module_name = "rules_dx",\n    path = "%s",\n)\n' "${rules}" >>MODULE.bazel
dx init --apply --accept-license "${license}" --output=json || exit 1
dx generate --apply --output=json || exit 1
find . -name BUILD.bazel -path './src*' -exec sed -i '/^java_[a-z_]*($/a\    warnings_as_errors = False,' {} +
MSYS_NO_PATHCONV=1 dx test //...
status=$?
grep -r . bazel-testlogs/*/test.log 2>/dev/null | tail -100
cat MODULE.bazel
find . -name BUILD.bazel -path './src*' -exec tail -n +1 {} +
exit "${status}"
