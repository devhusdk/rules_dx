#!/usr/bin/env bash
set -euo pipefail
: "${GITHUB_ENV:?}"
mounts="${DX_WINDOWS_MOUNTS:-}"
if [ -z "${BAZEL_SH:-}" ] && [ -x /usr/bin/bash.exe ]; then
  echo "BAZEL_SH=$(cygpath -m /usr/bin/bash.exe)" >> "$GITHUB_ENV"
fi
for dir in c/bz c/_bazel d/bz d/_bazel; do
  dir="$mounts/$dir"
  [ -d "$mounts/${dir:${#mounts}+1:1}" ] || continue
  if [ -e "$dir" ] && [ ! -d "$dir" ]; then
    rm -f "$dir" || { echo "::error::$dir exists and is not a directory"; exit 1; }
  elif [ -L "$dir" ] && [ ! -e "$dir" ]; then
    rm -f "$dir"
  fi
  [ -d "$dir" ] || mkdir -p "$dir" || { echo "::error::cannot create $dir"; exit 1; }
done
bin="$(cygpath -w "$(dirname "${BAZEL_SH:-/usr/bin/bash.exe}")")"
root="${bin%\\usr\\bin}"
if [ "$root" != "$bin" ] && [ -f "$(cygpath -u "$root\\cmd\\git.exe")" ]; then
  system="$(cygpath -w "${SYSTEMROOT:-C:\\Windows}")"
  path="$bin;$root\\bin;$root\\cmd;$system;$system\\System32;$system\\System32\\WindowsPowerShell\\v1.0"
  echo "test:windows '--test_env=PATH=${path//\\/\\\\}'" >> user.bazelrc
fi
if [ -d "$mounts/d" ]; then
  echo "startup:windows --output_user_root=D:/bz" >> user.bazelrc
else
  echo "startup:windows --output_user_root=C:/bz" >> user.bazelrc
fi
