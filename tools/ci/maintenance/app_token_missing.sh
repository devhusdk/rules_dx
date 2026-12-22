#!/usr/bin/env bash
set -euo pipefail
if [[ ${HAS_SECRETS:?} == true ]]; then
  reason="GitHub gave the update App no token; the step above has its answer. Install the App on this repository, and accept its permissions Contents: read and write and Pull requests: read and write"
else
  reason="The secrets DX_UPDATE_APP_ID and DX_UPDATE_APP_PRIVATE_KEY are not both set in this repository"
fi
echo "::error title=No token for the update App::${reason}. Without the token CI opens and merges no update."
exit 1
