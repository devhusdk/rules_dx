#!/usr/bin/env bash
set -euo pipefail
bundle="${RUNNER_TEMP:?}/bundle"
scratch="${RUNNER_TEMP}/scratch"
mkdir -p "${scratch}"
chmod +x "${bundle}"/bin/*
export PATH="${bundle}/bin:${PATH}"
outside_repos_bin --list "${bundle}/repos.json" --dx "${bundle}/bin/dx" --rules-dx "${RUNNER_TEMP}/rules_dx" --out "${RUNNER_TEMP}/out" --scratch "${scratch}" --only "${REPO:?}"
