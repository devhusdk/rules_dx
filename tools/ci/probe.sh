#!/usr/bin/env bash
set -uxo pipefail
read -ra options <<<"${BAZEL_CONFIG-}"
out="$(cygpath -u "$(bazel info output_path 2>/dev/null)")"
base="$(cygpath -u "$(bazel info output_base 2>/dev/null)")"
export MSYS2_ARG_CONV_EXCL='*'
show() {
  set +x
  for dir in "$out"/*/bin/external/+rust+default_rust_toolchains/rustc/*/lib/rustlib/*/lib; do
    echo "== $dir"
    ls -la "$dir" | grep -E 'std-|core-' | cut -c1-300
    cmd /c "dir $(cygpath -w "$dir")" | grep -iE 'std-|core-' | cut -c1-300
  done
  for dir in "$base"/external/+rust+rust_stdlib*/lib/rustlib/*/lib "$base"/external/+rust+rust_stdlib*; do
    echo "== $dir"
    ls -la "$dir" 2>&1 | head -40 | grep -E 'std-|core-|^total|lib' | cut -c1-300
  done
  set -x
}
label=//java/tests/fixtures/hello:inferred_main_output_test
lint() {
  dx lint --output=json "$label" >lint.json 2>lint.err
  echo "rc $?"
  grep -E '^error|^ERROR|E0462' lint.err | cut -c1-300 | head -12
  tail -1 lint.json | cut -c1-900
}
show
lint
show
lint
echo "== the same with the cached results of the server gone"
bazel shutdown
lint
show
log="$(cygpath -u "$(bazel info server_log 2>/dev/null)")"
cp "$log" /tmp/server.log
grep -naiE 'std-3854|junction|rust_stdlib' /tmp/server.log | cut -c1-300 | head -30
