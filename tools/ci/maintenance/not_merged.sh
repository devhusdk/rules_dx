#!/usr/bin/env bash
set -euo pipefail
pr="${1:?}"
reason="${2:?}"
echo "::warning title=Update not merged::#${pr}: ${reason//$'\n'/%0A}"
gh pr comment "${pr}" --edit-last --create-if-none --body "Not merged: ${reason}"$'\n\n'"${RUN_URL:?}"
exit 1
