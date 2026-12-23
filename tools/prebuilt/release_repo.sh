#!/usr/bin/env bash
set -euo pipefail
owner="${1:?}"
pins=cli/prebuilt/prebuilt.json
prebuilts="$(sed -nE "s#^.*\"https://github\.com/${owner}/([A-Za-z0-9._-]+)/releases/download/.*\$#\1#p" "$pins")"
if [[ ! "$prebuilts" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "::error::${pins} does not name exactly one release URL of a ${owner} repository" >&2
  exit 1
fi
echo "prebuilts=$prebuilts"
