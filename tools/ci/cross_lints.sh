#!/usr/bin/env bash
set -euo pipefail
work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
read -ra flags <<< "--lockfile_mode=error --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
undeclared=//rust/tests/conformance:lint_undeclared_cross_lint_test

analyze=(bazel build --nobuild --keep_going --config=clippy_all_hosts --noskip_incompatible_explicit_targets "${flags[@]}")

echo "${undeclared}" > "${work}/undeclared"
if "${analyze[@]}" --target_pattern_file="${work}/undeclared" 2> "${work}/log"; then
  echo "cross_lints: ${undeclared} must be refused, because a dependency of its crate excludes Windows, but Bazel accepted it" >&2
  exit 1
fi
if ! grep -qF "${undeclared} is incompatible and cannot be built" "${work}/log"; then
  cat "${work}/log" >&2
  echo "cross_lints: ${undeclared} failed for another reason than an incompatible dependency" >&2
  exit 1
fi

bazel query --lockfile_mode=error --noshow_progress "
  let tests = kind('^cross_lint_test rule', //...) in
  \$tests
  except attr(tags, '\bmanual\b', \$tests)
  except rdeps(\$tests, attr(platforms, '[a-z]', labels(targets, \$tests)), 1)
" > "${work}/tests"
if [[ ! -s ${work}/tests ]]; then
  echo "cross_lints: found no cross lint tests" >&2
  exit 1
fi
if ! "${analyze[@]}" --target_pattern_file="${work}/tests"; then
  echo "cross_lints: a crate that Bazel calls incompatible above loses its lints for every other host. Give it the target_compatible_with of the dependency at the end of its chain." >&2
  exit 1
fi
count="$(wc -l < "${work}/tests")"
echo "cross_lints: all ${count} cross lint tests can lint their crates"
