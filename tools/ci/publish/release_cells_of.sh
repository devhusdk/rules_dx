#!/usr/bin/env bash
set -euo pipefail
jq --argjson platforms "${PLATFORMS:?}" '
  ($platforms | map("dx-" + sub("_"; "-"))) as $names
  | .cells |= map(select(.name as $name | $names | index($name) != null))
' "${1:?usage: release_cells_of.sh <release matrix>}"
