#!/usr/bin/env bash
set -euo pipefail
base="refs/remotes/origin/${GITHUB_BASE_REF:?}"
git update-ref "${base}" 'HEAD^1'
git symbolic-ref refs/remotes/origin/HEAD "${base}"
