#!/usr/bin/env bash
set -euo pipefail
bins="$RUNNER_TEMP/bins"
mkdir -p "$bins"
mv bazel "$RUNNER_TEMP/bazel-src"
cd "$RUNNER_TEMP/bazel-src"
for arm in fix base; do
  if [[ $arm == base ]]; then git checkout -q HEAD~2; fi
  git log --oneline -1
  bazel build --noshow_progress -c opt --stamp --embed_label=9.4.0-dx42 //src:bazel 2>&1 | tail -n 5
  cp bazel-bin/src/bazel "$bins/$arm"
  chmod u+w "$bins/$arm"
done
bazel shutdown
shasum -a 256 "$bins"/*
