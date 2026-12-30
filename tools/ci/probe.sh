#!/usr/bin/env bash
set -euo pipefail
dirs='core/quality/artifacts/tests javascript/tests/fixtures/node_app/cli javascript/tests/fixtures/node_app/registry python/tests typescript/private/playwright'
dx generate --apply $dirs 2>&1 | tail -40 || true
git status --short
git diff
