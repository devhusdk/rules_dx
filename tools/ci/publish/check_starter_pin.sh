#!/usr/bin/env bash
set -euo pipefail
pin="$(sed -n 's/^pub const CONSUMER_WORKFLOW_PIN: &str = "\(.*\)";$/\1/p' cli/adopt/src/scaffold/workflow.rs)"
git fetch --depth=1 origin "${pin}"
bazel run //deploy/private/release:bump_version -- --check
