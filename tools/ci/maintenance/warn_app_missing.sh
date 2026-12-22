#!/usr/bin/env bash
set -euo pipefail
message="DX_UPDATE_APP_ID and DX_UPDATE_APP_PRIVATE_KEY are not set, so CI will not run on the pull requests of this job."
echo "::warning::${message}"
echo "${message}" >> "${GITHUB_STEP_SUMMARY:?}"
