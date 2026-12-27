#!/usr/bin/env bash
set -eo pipefail
evidence="${RUNNER_TEMP:?}/evidence"
bep="${RUNNER_TEMP}/bep"
relocated_base="${RUNNER_TEMP}/relocated-base"
other_home="${RUNNER_TEMP}/other-home"
other_root="${RUNNER_TEMP}/other-root"
other_temp="${RUNNER_TEMP}/other-temp"
mkdir -p "${evidence}" "${bep}"
if [[ ${RUNNER_OS-} == macOS ]]; then
  sample() {
    set +o pipefail
    date -u
    sysctl -n vm.loadavg
    top -l 2 -s 5 -n 25 -o cpu -stats pid,command,cpu,th,state,mem | awk '/^Processes:/ { block++ } block == 2'
    ps -A -o comm= | sort | uniq -c | sort -nr | head -15
  }
  for _ in 1 2 3 4; do
    sample
    sleep 30
  done >"${evidence}/processes.txt"
  while sleep 30; do
    sample
  done >>"${evidence}/processes.txt" &
  sampler=$!
  trap 'kill "${sampler}"; cat "${evidence}/processes.txt"' EXIT
fi
read -ra patterns <<<"${DX_SCOPE:?}"
read -ra flags <<<"${DX_FLAGS-}"
startup=()
other_drives=()
profile=("--profile=${evidence}/profile.gz" --noslim_profile --experimental_profile_include_target_label --experimental_profile_include_primary_output)
common=(--noshow_progress --skip_incompatible_explicit_targets)
downloads=(--remote_download_outputs=minimal "--remote_download_regex=.*/testlogs/.*")
stateless=(--notrack_incremental_state --nokeep_state_after_build)

build_or_test() {
  local name=$1 exec_log=$2
  local tests=()
  if [[ ${DX_TASK:?} == test ]]; then
    tests=(--keep_going "--build_event_binary_file=${bep}/${name}.bin" --nobuild_event_binary_file_path_conversion --nozip_undeclared_test_outputs "--test_timeout=${DX_TEST_TIMEOUT:?}")
  fi
  bazel "${startup[@]}" "${DX_TASK}" "${common[@]}" "${tests[@]}" "${profile[@]}" "${downloads[@]}" "${stateless[@]}" ${exec_log:+"--execution_log_compact_file=${evidence}/${exec_log}"} "${patterns[@]}" "${flags[@]}" 2>&1 | tee "${evidence}/${name}.log"
}

remove_other_paths() {
  local drive
  rm -f "${other_root}" || echo "::warning::The link ${other_root} was not removed."
  for drive in "${other_drives[@]}"; do
    MSYS2_ARG_CONV_EXCL='*' "${subst}" "${drive}" /D || echo "::warning::The drive ${drive} was not removed."
  done
}

reach_host_tools_by_other_paths() {
  trap remove_other_paths EXIT
  if [[ ${RUNNER_OS-} != Windows ]]; then
    ln -sfn / "${other_root}"
    export PATH="${other_root}${PATH//:/:${other_root}}"
    return
  fi
  local tools pair from to
  subst="$(cygpath -S)/subst.exe"
  tools="$(cygpath -m -p "${PATH}")"
  for pair in C:P D:Q E:R; do
    from="${pair%:*}:" to="${pair#*:}:"
    if [[ ${tools} == *"${from}/"* ]]; then
      MSYS2_ARG_CONV_EXCL='*' "${subst}" "${to}" "${from}\\"
      other_drives+=("${to}")
      tools="${tools//${from}\//${to}/}"
    fi
  done
  PATH="$(cygpath -u -p "${tools}")"
  export PATH
}

case "${DX_TASK:?}" in
build_scripts)
  exec bash "${BASH_SOURCE[0]%/*}/build_scripts.sh"
  ;;
check)
  export BAZEL_CONFIG="${BAZEL_CONFIG-} ${flags[*]}"
  export DX_PROFILE_DIR="${evidence}/dx-profiles"
  export DX_RESULTS_DIR="${evidence}/test-results"
  export SCOPE="--output=json ${patterns[*]}"
  tools/ci/disk_watch.sh tools/ci/check.sh 2>&1 | tee "${evidence}/evidence.log"
  ;;
check_list)
  unfinished="${RUNNER_TEMP}/check-list/check-list.txt"
  mkdir -p "${unfinished%/*}"
  directories=()
  for pattern in "${patterns[@]}"; do
    if [[ ${pattern} != //... ]]; then
      directory="${pattern#//}"
      directories+=("${directory%/...}")
    fi
  done
  bazel run --noshow_progress //tools/quality/check_coverage -- --record "${unfinished}" ${directories[@]:+"${directories[@]}"} 2>&1 | tee "${evidence}/evidence.log"
  mv "${unfinished}" "${evidence}/check-list.txt"
  ;;
check_scale_*)
  measured="${DX_TASK#check_scale_}"
  case "${measured}" in
  go | mixed | mixed_files) size=(200 "${measured}" 8192) ;;
  *) size=("${measured}" go 8192 -- --nobuild) ;;
  esac
  unfinished="${RUNNER_TEMP}/check-scale/check-scale.json"
  mkdir -p "${unfinished%/*}"
  bazel run --noshow_progress //tools/quality/check_scale -- --record "${unfinished}" "${size[@]}" 2>&1 | tee "${evidence}/evidence.log"
  mv "${unfinished}" "${evidence}/check-scale.json"
  ;;
coverage)
  export DX_PROFILE_DIR="${evidence}/dx-profiles"
  bazel run --noshow_progress "${profile[@]}" //cli/cli:dx -- coverage "${patterns[@]}" ${flags[@]:+-- "${flags[@]}"} 2>&1 | tee "${evidence}/evidence.log"
  ;;
*)
  if [[ ${DX_RELOCATE-} != true ]]; then
    build_or_test evidence ""
    exit 0
  fi
  build_or_test evidence first.exec.log
  if [[ ${DX_TASK} == build ]]; then
    bazel shutdown
    bazel test --noshow_progress //tools/testing:action_replay_tests 2>&1 | tee "${evidence}/replay.log"
  fi
  install_base="$(bazel info install_base)"
  rm -rf "${relocated_base}" "${other_temp}"
  mkdir -p "${other_home}" "${other_temp}"
  startup=("--output_user_root=${install_base%/install/*}" "--output_base=${relocated_base}" --noexperimental_remote_repo_contents_cache --nohome_rc "--bazelrc=${USERPROFILE:-${HOME:?}}/.bazelrc")
  common+=("--sandbox_writable_path=${other_temp}")
  profile=()
  stateless=()
  (
    export USER=dx-other LOGNAME=dx-other USERNAME=dx-other
    export TMPDIR="${other_temp}" TMP="${other_temp}" TEMP="${other_temp}"
    export HOME="${other_home}" USERPROFILE="${other_home}"
    export LANG=POSIX TZ=DXT-5:45 JAVA_HOME=/dx-other-java
    flags+=("--repo_env=JAVA_HOME=${JAVA_HOME}" --repo_contents_cache=)
    reach_host_tools_by_other_paths
    build_or_test relocated relocated.exec.log
    bazel "${startup[@]}" shutdown
  )
  bazel run --noshow_progress //tools/testing:determinism_check -- relocated "${evidence}/first.exec.log" "${evidence}/relocated.exec.log" 2>&1 | tee "${evidence}/relocation.txt"
  ;;
esac
