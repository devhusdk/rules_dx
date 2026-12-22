#!/usr/bin/env bash
set -eo pipefail
evidence="${RUNNER_TEMP:?}/evidence"
log="${evidence}/evidence.log"
covered="${evidence}/build-scripts.txt"
graph="${RUNNER_TEMP}/build-scripts-graph.json"
mkdir -p "${evidence}"
: > "${log}"
read -ra patterns <<< "${DX_SCOPE:?}"
read -ra flags <<< "${DX_FLAGS-}"

say() {
  echo "build_scripts: $1" | tee -a "${log}"
}

show_log_when_failed() {
  local status=$?
  if ((status != 0)); then
    cat "${log}"
  fi
}
trap show_log_when_failed EXIT

for pattern in "${patterns[@]}"; do
  if [[ ${pattern} == -* ]]; then
    say "scope cannot hold negative patterns: ${pattern}"
    exit 2
  fi
done
bazel query --noshow_progress "set(${patterns[*]}) except attr(tags, '\bmanual\b', set(${patterns[*]}))" 2>> "${log}" > "${covered}.tops"
if [[ ! -s ${covered}.tops ]]; then
  say "scope holds no targets outside manual"
  exit 2
fi
universe="set($(sed 's/.*/"&"/' "${covered}.tops" | tr '\n' ' '))"
printf 'allpaths(%s, kind("cargo_build_script", deps(%s)))\n' "${universe}" "${universe}" > "${covered}.query"
status=0
bazel cquery --keep_going --noshow_progress --collect_code_coverage "${flags[@]}" \
  --output=jsonproto --transitions=lite --proto:output_rule_attrs= --noproto:locations --noproto:rule_inputs_and_outputs \
  --query_file="${covered}.query" 2>> "${log}" > "${graph}" || status=$?
if ((status != 0 && status != 3)); then
  exit "${status}"
fi
jq -r '
  def id($checksum): "\(.) (\(($checksum // "null")[:7]))";
  def id_set: reduce .[] as $id ({}; .[$id] = true);
  (reduce .configurations[]? as $configuration ({};
    .[$configuration.checksum] = any($configuration.fragmentOptions[]?.options[]?;
      .name == "collect_code_coverage" and .value == "true"))) as $covered
  | [.results[]?
      | .configuration.checksum as $checksum
      | .target
      | {
          id: ((.rule // .generatedFile // .sourceFile).name | id($checksum)),
          deps: [
            (.rule.configuredRuleInput[]? | .configurationChecksum as $dep | .label | id($dep)),
            (.generatedFile.generatingRule // empty | id($checksum))
          ],
          wanted: ($covered[$checksum] and (.rule.ruleClass // "" | test("cargo_build_script")))
        }] as $nodes
  | ($nodes | map(.id) | id_set) as $known
  | (reduce $nodes[] as $node ({}; .[$node.id] = [$node.deps[] | select($known[.])])) as $deps
  | ([$deps[][]] | id_set) as $reached
  | {parent: {}, front: [$deps | keys[] | select($reached[.] | not)]}
  | until(.front == [];
      .front as $front
      | .front = []
      | reduce ($front[] as $from | $deps[$from][] | [$from, .]) as [$from, $to] (.;
          if .parent[$to] then . else .parent[$to] = $from | .front[.front | length] = $to end))
  | .parent as $parent
  | [$nodes[] | select(.wanted).id] | unique[]
  | "== \(.)", ([recurse($parent[.] // empty)] | reverse[])
' "${graph}" 2>> "${log}" > "${covered}"
count="$(grep -c '^== ' "${covered}" || true)"
if ((status == 3)); then
  {
    echo "INCOMPLETE: targets in scope failed analysis; this list omits their deps"
    cat "${covered}"
  } > "${covered}.tmp"
  mv "${covered}.tmp" "${covered}"
  say "INCOMPLETE, analysis failed for some targets; ${count} cargo_build_script instances configured with coverage on among the rest"
  cat "${covered}"
  exit 3
fi
say "${count} cargo_build_script instances configured with coverage on"
cat "${covered}"
