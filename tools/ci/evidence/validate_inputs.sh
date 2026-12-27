#!/usr/bin/env bash
set -euf -o pipefail
export LC_ALL=C
hosts=tools/ci/input_validation/hosts.txt
chars='A-Za-z0-9_.+@,/-'
target="^//[=${chars}]*(:(\*|[=${chars}]+))?$"
flag="^--(config=[=${chars}]+|//[:${chars}]+=[=${chars}]+)$"
json_names='^ *\[ *"[a-z0-9_]+"( *, *"[a-z0-9_]+")* *\] *$'

reject() {
  echo "evidence input rejected: $1" >&2
  exit 1
}

one_of() {
  local name="$1" value="$2" accepted
  shift 2
  for accepted in "$@"; do
    [[ ${value} != "${accepted}" ]] || return 0
  done
  reject "${name} must be one of: $*; got '${value}'"
}

task="${DX_TASK-}"
one_of task "${task}" test build coverage build_scripts check check_list check_scale_10000 check_scale_50000 check_scale_go check_scale_mixed check_scale_mixed_files

scope=
if [[ ${task} == check && ${DX_SCOPE-} == "--coverage --no-coverage-min //..." ]]; then
  scope="--coverage --no-coverage-min"
  DX_SCOPE=//...
fi
for pattern in ${DX_SCOPE-}; do
  [[ ${pattern} =~ ${target} ]] ||
    reject "scope holds '${pattern}', which is not a target pattern; write patterns such as //pkg/... or //pkg:target"
  scope="${scope:+${scope} }${pattern}"
done
[[ -n ${scope} ]] || reject "scope must name at least one target pattern"

if [[ ${task} == check_list ]]; then
  for pattern in ${scope}; do
    [[ ${pattern} == //*/... && ${pattern} != *:* || ${scope} == //... ]] ||
      reject "check_list records whole directories, not '${pattern}'; write patterns such as //pkg/..., or //... alone"
  done
fi
if [[ ${task} == check_scale_* ]]; then
  [[ ${scope} == //... ]] || reject "${task} measures a generated workspace, so scope must be //..., got '${scope}'"
fi
if [[ ${task} == check_list || ${task} == check_scale_* ]]; then
  [[ -z ${DX_FLAGS-} ]] || reject "${task} takes no flags, got '${DX_FLAGS}'"
fi

[[ ${DX_PLATFORMS-} =~ ${json_names} ]] ||
  reject "platforms must be a non-empty JSON array of platform names, got '${DX_PLATFORMS-}'"
known=
while read -r name _; do
  known="${known}${known:+ }${name}"
done <"${hosts}"
platforms=
for platform in ${DX_PLATFORMS//[^a-z0-9_]/ }; do
  [[ " ${known} " == *" ${platform} "* ]] || reject "unknown platform '${platform}'; accepted: ${known}"
  [[ " ${platforms} " != *" ${platform} "* ]] || reject "platforms lists '${platform}' twice; list each platform once"
  platforms="${platforms:+${platforms} }${platform}"
done
[[ ${task} != check_scale_* || ${platforms} == linux_x86_64 ]] ||
  reject "${task} runs on linux_x86_64 only, got '${platforms}'"

timeout="${DX_TEST_TIMEOUT-}"
[[ ${timeout} =~ ^[0-9]+$ ]] || reject "test_timeout must be whole seconds, got '${timeout}'"

flags=
simulator=false
simulator_runtime=
[[ ${task} != test && ${task} != coverage ]] || simulator=true
for word in ${DX_FLAGS-}; do
  [[ ${word} =~ ${flag} ]] || reject "flags holds '${word}'; only --//label=value and --config=name are accepted"
  flags="${flags:+${flags} }${word}"
  if [[ ${word} == --//apple:simulator_runtime=* ]]; then
    simulator=true
    simulator_runtime="${word#*=}"
  fi
done

relocate="${DX_RELOCATE:-false}"
one_of relocate "${relocate}" true false
[[ ${relocate} == false || ${task} == test || ${task} == build ]] ||
  reject "relocate supports test and build"

[[ -z ${DX_WINDOWS_SYMLINKS-} ]] || one_of windows_symlinks "${DX_WINDOWS_SYMLINKS}" on off

{
  echo "scope=${scope}"
  echo "task=${task}"
  echo "test_timeout=${timeout}"
  echo "flags=${flags}"
  echo "relocate=${relocate}"
  echo "simulator=${simulator}"
  echo "simulator_runtime=${simulator_runtime}"
} >>"${GITHUB_OUTPUT:?}"
echo "evidence inputs accepted: ${task} ${scope} on ${platforms}"
