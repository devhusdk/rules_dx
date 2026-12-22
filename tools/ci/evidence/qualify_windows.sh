#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence"
mkdir -p "${out}"
"C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe" -latest -format json > "${out}/msvc-vswhere.json"
bazel="$(command -v bazel)"
bazel="$(cygpath -w "${bazel}")"
failed=0
for compiler in llvm msvc; do
  json="$(cygpath -w "${out}/qualify-${compiler}.json")"
  if ! bazel run --noshow_progress //cc/private/tools/context:qualify -- --target //cc/tests/fixtures/compilation_db:probe_plain --compiler "${compiler}" --bazel "${bazel}" --output "${json}" 2>&1 | tee "${out}/qualify-${compiler}.log"; then
    failed=1
  fi
done
exit "${failed}"
