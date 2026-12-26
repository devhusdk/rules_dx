#!/usr/bin/env bash
set -euo pipefail
report=${1:?usage: coverage_check.sh <sources-report>}
echo "## Coverage"
echo
if [[ ! -s ${report} ]]; then
  echo "The check wrote no coverage report, so nothing shows that the minimum is met."
  exit 1
fi
if ! jq -er '
  def percent($covered; $eligible): "\($covered * 10000 / $eligible | floor / 100)% (\($covered)/\($eligible) lines)";
  if (.minimum | type) != "number" or .minimum <= 0 then error("the report has no minimum")
  elif .eligible_lines <= 0 then error("the report has no lines")
  else
    "\(percent(.covered_lines; .eligible_lines)) with minimum \(.minimum)%: \(.status), \(.errors | length) source problems",
    "",
    "| Directory | Coverage |",
    "| --- | ---: |",
    (.lines | to_entries | map(select(.value[1] > 0)) | group_by(.key | split("/")[0])[]
      | "| `\(.[0].key | split("/")[0])` | \(percent(map(.value[0]) | add; map(.value[1]) | add)) |")
  end
' "${report}"; then
  echo "The coverage report cannot be used."
  exit 1
fi
jq -e '.status == "pass"' "${report}" > /dev/null
