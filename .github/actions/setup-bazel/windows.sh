#!/usr/bin/env bash
set -euo pipefail
mounts="${DX_WINDOWS_MOUNTS:-}"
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
if [ -f "$mounts/c/Program Files/Git/cmd/git.exe" ]; then
  git='C:\Program Files\Git'
  system='C:\Windows'
  path="$git\usr\bin;$git\bin;$git\cmd;$system;$system\System32;$system\System32\WindowsPowerShell\v1.0"
  echo "build:windows '--test_env=PATH=${path//\\/\\\\}'" >> user.bazelrc
fi
if [ -d "$mounts/d" ]; then
  echo "startup:windows --output_user_root=D:/bz" >> user.bazelrc
else
  echo "startup:windows --output_user_root=C:/bz" >> user.bazelrc
fi
