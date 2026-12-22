#!/usr/bin/env bash
set -euo pipefail
table=tools/ci/input_validation/hosts.txt
platforms="$(jq -Rnc '[inputs | select(length > 0) | split(" ")[0]]' "${table}")"
runners="$(jq -Rnc '[inputs | select(length > 0) | split(" ") | {(.[0]): .[1]}] | add' "${table}")"
echo "hosts: ${platforms} on ${runners}"
{
  echo "platforms=${platforms}"
  echo "runners=${runners}"
} >> "${GITHUB_OUTPUT:?}"
