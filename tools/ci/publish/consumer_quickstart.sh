#!/usr/bin/env bash
set -euo pipefail
platform="${PLATFORM:?}"
tag="${TAG:?}"
repo="${GITHUB_REPOSITORY:?}"
temp="${RUNNER_TEMP:?}"
summary="${GITHUB_STEP_SUMMARY:?}"
shim="dx-shim-${platform/_/-}"
extension=
accept=()
if [[ ${platform} == windows_* ]]; then
  extension=.exe
  accept=(--accept-license visual-studio-build-tools)
fi
mkdir -p "${temp}/quickstart/bin" "${temp}/quickstart/project"
gh release download "${tag}" --repo "${repo}_prebuilts" --pattern "${shim}${extension}" --output "${temp}/quickstart/bin/dx${extension}"
chmod +x "${temp}/quickstart/bin/dx${extension}"
export PATH="${temp}/quickstart/bin:${PATH}"
cd "${temp}/quickstart/project"
started=${SECONDS}
"dx${extension}" init --apply ${accept[@]+"${accept[@]}"}
echo "- dx init --apply: $((SECONDS - started)) s" >>"${summary}"
cat >go.mod <<'MOD'
module example.com/quickstart

go 1.24
MOD
cat >greet.go <<'GO'
package greet

func Greet(name string) string {
	return "hello " + name
}
GO
cat >greet_test.go <<'GO'
package greet

import "testing"

func TestGreet(t *testing.T) {
	if got := Greet("you"); got != "hello you" {
		t.Fatal(got)
	}
}
GO
"dx${extension}" generate --apply
"dx${extension}" build //...
"dx${extension}" test //...
echo "- quickstart: init, generate, build and test passed" >>"${summary}"
