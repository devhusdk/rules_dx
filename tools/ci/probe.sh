#!/usr/bin/env bash
set -uxo pipefail
here="$PWD"
if [[ ${RUNNER_OS} == Linux ]]; then
  mkdir -p "$HOME/probe/bin"
  cp "$(realpath "$(command -v dx)")" "$HOME/probe/bin/dx"
  cp "$(realpath "$(command -v bazel)")" "$HOME/probe/bin/bazel"
  cp tools/ci/probe_inner.sh "$HOME/probe/inner.sh"
  exec docker run --rm --network host -v "$here:/rules_dx:ro" -v "$HOME/probe:/probe" ubuntu:22.04 bash /probe/inner.sh
fi
read -ra options <<<"${BAZEL_CONFIG-}"
out="$(cygpath -u "$(bazel info output_path 2>/dev/null)")"
show() {
  find "$out" -maxdepth 9 -path '*jvm_host*' -name '*.exe' -not -path '*.runfiles*' -printf '%M %s %T+ %l %p\n' 2>/dev/null
  tasklist | grep -i jvm_host
}
fixture=java/tests/fixtures/hello
dx lint --output=json "//$fixture/..." | tail -3 | cut -c1-600
show
find "$out" -maxdepth 7 -type d -name '*_hosted'
file="$(find "$fixture" -name '*.java' | head -1)"
printf '\n' >>"$file"
echo "== changed source, worker kept"
dx lint --output=json "//$fixture/..." | tail -5 | cut -c1-1500
show
echo "== hosted jars deleted, worker kept"
bazel build "${options[@]}" --noremote_accept_cached //java/private/quality/tools:pmd_hosted 2>&1 | tail -15 | cut -c1-600
show
find "$out" -maxdepth 7 -type d -name 'pmd_hosted' -exec chmod -R u+w {} + -exec rm -rf {} +
bazel build "${options[@]}" --noremote_accept_cached //java/private/quality/tools:pmd_hosted 2>&1 | tail -15 | cut -c1-600
show
cp "$(cygpath -u "$(bazel info server_log 2>/dev/null)")" /tmp/server.log
grep -n "Permission denied\|AccessDenied\|plantSymlink" /tmp/server.log | cut -c1-300 | head -20
