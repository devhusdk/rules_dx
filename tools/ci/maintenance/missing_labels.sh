#!/usr/bin/env bash
set -euo pipefail
documented=(bug enhancement needs-host tracking dogfood P0 P1 P2 P3)
templates="$(awk '
  FNR == 1 { fences = 0; listing = 0 }
  /^---$/ { fences++; next }
  fences != 1 { next }
  /^labels:/ { sub(/^labels:/, ""); print; listing = 1; next }
  listing && /^[[:space:]]*-/ { sub(/^[[:space:]]*-/, ""); print; next }
  { listing = 0 }
' .github/ISSUE_TEMPLATE/*.md | tr ',' '\n' | tr -d "[]\"' ")"
present="$(gh label list --limit 500 --json name --jq '.[].name')"
wanted="$(printf '%s\n' "${documented[@]}" "${templates}" | sort -u)"
while read -r name; do
  if [[ -n ${name} && $'\n'"${present}"$'\n' != *$'\n'"${name}"$'\n'* ]]; then
    echo "::warning title=Missing label::label ${name} is documented or used by an issue template but does not exist"
  fi
done <<< "${wanted}"
