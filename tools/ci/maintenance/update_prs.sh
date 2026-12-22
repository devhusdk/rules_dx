#!/usr/bin/env bash
set -euo pipefail
gh auth setup-git
exec dx update --pr --allow-major --automerge=all
