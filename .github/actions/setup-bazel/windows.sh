#!/usr/bin/env bash
set -euo pipefail
mounts="${DX_WINDOWS_MOUNTS:-}"
if [[ -f "${mounts}/c/Program Files/Git/cmd/git.exe" ]]; then
  git='C:\Program Files\Git'
  system='C:\Windows'
  path="${git}\usr\bin;${git}\bin;${git}\cmd;${system};${system}\System32;${system}\System32\WindowsPowerShell\v1.0"
  echo "build:windows '--test_env=PATH=${path//\\/\\\\}'" >> user.bazelrc
fi
if [[ -d "${mounts}/d" ]]; then
  echo "startup:windows --output_user_root=D:/bz" >> user.bazelrc
else
  echo "startup:windows --output_user_root=C:/bz" >> user.bazelrc
fi
