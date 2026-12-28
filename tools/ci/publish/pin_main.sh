#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
base="${DEFAULT_BRANCH:?}"
pins=cli/prebuilt/pins.bzl
current="$(sed -n 's/^DX_VERSION = "\(.*\)"$/\1/p' "${pins}")"
if [[ ${current} != "${tag#v}" ]]; then
  echo "::notice::${base} is at ${current}, not ${tag#v}, so its pins stay as they are."
  exit 0
fi
bazel run //tools/ci/fill_pins:fill_pins_bin -- "${tag}" --repo "${GITHUB_REPOSITORY:?}"
if git diff --quiet -- "${pins}"; then
  echo "${base} already pins ${tag}."
  exit 0
fi
branch="release/pins-${tag}"
gh auth setup-git
found=0
git ls-remote --exit-code origin "refs/heads/${branch}" >/dev/null || found=$?
if [[ ${found} != 0 && ${found} != 2 ]]; then
  exit "${found}"
fi
if [[ ${found} == 2 ]]; then
  git config user.name "github-actions[bot]"
  git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
  git switch -c "${branch}"
  git commit -m "prebuilt: pin ${base} to the ${tag} release assets" -- "${pins}"
  git push origin "HEAD:refs/heads/${branch}"
fi
open="$(gh pr list --head "${branch}" --state open --json number --jq '.[].number')"
if [[ -n ${open} ]]; then
  exit 0
fi
body="Fills ${pins} from the attested manifests of ${tag}, so consumers of ${base} download its prebuilts."
if [[ ${HAS_APP:?} == true ]]; then
  gh pr create --base "${base}" --head "${branch}" --title "prebuilt: pin ${base} to ${tag}" --body "${body}"
else
  echo "::warning::Without the DX_UPDATE_APP_ID App, CI runs only on a pull request a person opens. Open it with: gh pr create --base ${base} --head ${branch} --fill"
  echo "- pins: pushed \`${branch}\`; open its pull request with \`gh pr create --base ${base} --head ${branch} --fill\`" >>"${GITHUB_STEP_SUMMARY:?}"
fi
