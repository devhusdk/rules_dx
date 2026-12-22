#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
check() {
  if [[ $2 != "${tag#v}" ]]; then
    echo "$1 says $2 but the tag is ${tag}; land the version bump first." >&2
    exit 1
  fi
}
prebuilt="$(sed -n 's/^DX_VERSION = "\(.*\)"$/\1/p' cli/prebuilt/pins.bzl)"
module="$(sed -n '/^module(/,/^)/s/^    version = "\(.*\)",$/\1/p' MODULE.bazel)"
dx="$(sed -n 's/^pub const DX_VERSION: &str = "\(.*\)";$/\1/p' cli/adopt/src/version.rs)"
adopted="$(sed -n 's/^pub const MODULE_VERSION: &str = "\(.*\)";$/\1/p' cli/adopt/src/version.rs)"
check "cli/prebuilt/pins.bzl DX_VERSION" "${prebuilt}"
check "MODULE.bazel module version" "${module}"
check "cli/adopt/src/version.rs DX_VERSION" "${dx}"
check "cli/adopt/src/version.rs MODULE_VERSION" "${adopted}"
