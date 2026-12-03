#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use dx_testing::{env_text, read_runfiles, runfiles_root};
use input_validation::{MATRIX_CHECKS, hosts};
use serde_json::Value;

const FIXTURE_DIR: &str = "tools/ci/input_validation_fixtures";
const CI_WORKFLOW: &str = ".github/workflows/ci.yml";
const HOSTS_WORKFLOW: &str = ".github/workflows/hosts.yml";
const CONSUMER_WORKFLOW: &str = ".github/workflows/reusable-consumer.yml";
/// Workflows that fan out over the hosts through the `hosts` job.
const HOST_WORKFLOWS: [&str; 4] = [
    ".github/workflows/evidence.yml",
    ".github/workflows/release-cells.yml",
    ".github/workflows/release-consumer.yml",
    ".github/workflows/release.yml",
];
const ACTIONLINT_CONFIG: &str = ".github/actionlint.yaml";
const DOCS: &str = "docs/github-ci.md";
const INPUTS: [&str; 4] = [
    "DX_PLATFORMS",
    "DX_INVOCATION_ID",
    "DX_FUZZ_TIME",
    "DX_BENCH_MAX_REGRESSION",
];
const PLAIN_OUTPUTS: [&str; 3] = ["artifact_suffix", "check_lines", "checks_timeout"];

struct Expect {
    inputs: Vec<(String, String)>,
    status: Option<i32>,
    says: Vec<String>,
    outputs: BTreeMap<String, String>,
}

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

fn expectation(case: &str) -> Expect {
    let text = read_runfiles(&format!("{FIXTURE_DIR}/{case}/expect.txt"));
    let mut expect = Expect {
        inputs: Vec::new(),
        status: None,
        says: Vec::new(),
        outputs: BTreeMap::new(),
    };
    for line in text.lines() {
        if let Some(json) = line.strip_prefix("input ") {
            let parsed: Value = serde_json::from_str(json).expect("fixture input JSON");
            expect.inputs = parsed
                .as_object()
                .expect("fixture input object")
                .iter()
                .map(|(key, value)| (key.clone(), plain(value)))
                .collect();
        } else if let Some(status) = line.strip_prefix("exit ") {
            expect.status = status.parse().ok();
        } else if let Some(says) = line.strip_prefix("says ") {
            expect.says.push(says.to_string());
        } else if let Some(out) = line.strip_prefix("out ") {
            let (key, value) = out.split_once(' ').expect("fixture output value");
            let parsed: Value = serde_json::from_str(value).expect("fixture output JSON");
            let value = if PLAIN_OUTPUTS.contains(&key) {
                plain(&parsed)
            } else {
                value.to_string()
            };
            expect.outputs.insert(key.to_string(), value);
        }
    }
    expect
}

fn cases() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(runfiles_root().join(FIXTURE_DIR))
        .expect("fixture directory")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn run(
    scratch: &std::path::Path,
    case: &str,
    expect: &Expect,
) -> (i32, String, BTreeMap<String, String>) {
    let output = scratch.join(format!("{case}.outputs"));
    let bin =
        runfiles_root().join(std::env::var("DX_INPUT_VALIDATION").expect("DX_INPUT_VALIDATION"));
    let mut command = Command::new(bin);
    for name in INPUTS {
        command.env_remove(name);
    }
    for (key, value) in &expect.inputs {
        command.env(key, value);
    }
    let done = command
        .env("GITHUB_OUTPUT", &output)
        .output()
        .expect("run input_validation_bin");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
    let mut written = BTreeMap::new();
    let mut lines = std::fs::read_to_string(&output)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect::<Vec<_>>()
        .into_iter();
    while let Some(line) = lines.next() {
        if let Some((key, _)) = line.split_once("<<DX_EOF") {
            let body: Vec<String> = lines.by_ref().take_while(|l| l != "DX_EOF").collect();
            written.insert(key.to_string(), body.join("\n"));
        } else if let Some((key, value)) = line.split_once('=') {
            written.insert(key.to_string(), value.to_string());
        }
    }
    (done.status.code().unwrap_or(-1), text, written)
}

#[test]
fn every_fixture_states_one_expected_outcome() {
    let names = cases();
    assert!(!names.is_empty(), "{FIXTURE_DIR} holds no fixture");
    for case in names {
        let expect = expectation(&case);
        assert!(
            matches!(expect.status, Some(0 | 1)),
            "{case} declares no exit status"
        );
        assert!(!expect.says.is_empty(), "{case} expects no validator text");
        assert_eq!(
            expect.status == Some(0),
            !expect.outputs.is_empty(),
            "{case} pairs its status with its outputs"
        );
        for (name, _) in &expect.inputs {
            assert!(
                INPUTS.contains(&name.as_str()),
                "{case} passes unread input {name}"
            );
        }
    }
}

#[test]
fn fixtures_report_the_expected_diagnostic_and_write_the_validated_outputs() {
    let scratch = dx_test_scratch::scratch("input-validation").unwrap();
    for case in cases() {
        let expect = expectation(&case);
        let (code, text, written) = run(scratch.path(), &case, &expect);
        assert_eq!(Some(code), expect.status, "{case} exited {code}: {text}");
        for says in &expect.says {
            assert!(
                text.contains(says.as_str()),
                "{case} never reported [{says}]: {text}"
            );
        }
        if expect.status == Some(0) {
            assert_eq!(
                written, expect.outputs,
                "{case} wrote other outputs: {text}"
            );
        } else {
            assert!(
                written.is_empty(),
                "{case} wrote {written:?} beside its rejection"
            );
        }
    }
}

#[test]
fn every_input_has_a_rejected_case() {
    let mut rejected = Vec::new();
    for case in cases() {
        let expect = expectation(&case);
        if expect.status == Some(1) {
            rejected.extend(expect.inputs.into_iter().map(|(name, _)| name));
        }
    }
    let missing: Vec<&str> = INPUTS
        .into_iter()
        .filter(|name| !rejected.iter().any(|seen| seen == name))
        .collect();
    assert!(missing.is_empty(), "no fixture rejects {missing:?}");
}

#[test]
fn matrix_checks_are_unique_ids() {
    let ids: Vec<&str> = MATRIX_CHECKS.iter().map(|row| row.id).collect();
    for (index, id) in ids.iter().enumerate() {
        assert!(!ids[..index].contains(id), "MATRIX_CHECKS repeats {id}");
        assert!(
            !["security-audit", "coverage"].contains(id),
            "{id} is not a matrix check"
        );
    }
    for row in &MATRIX_CHECKS {
        assert!(
            !row.args.is_empty() && row.args.iter().all(|arg| !arg.contains(' ')),
            "{}",
            row.id
        );
        assert!(row.timeout > 0, "{} has no timeout", row.id);
        for token in row.reports {
            let (kind, file) = token.split_once('=').expect("report kind=file");
            let word = |text: &str, extra: &str| {
                !text.is_empty()
                    && text
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
            };
            assert!(
                kind.chars().all(|c| c.is_ascii_lowercase()) && word(file, "_.-"),
                "{} has report {token}",
                row.id
            );
        }
    }
}

#[test]
fn one_check_line_runs_the_quality_phases_in_one_dx_check() {
    let verbs: Vec<&str> = MATRIX_CHECKS
        .iter()
        .filter_map(|check| check.args.first().copied())
        .collect();
    assert_eq!(
        verbs.iter().filter(|verb| **verb == "check").count(),
        1,
        "{verbs:?}"
    );
    for phase in ["generate", "format", "lint", "typecheck"] {
        assert!(
            !verbs.contains(&phase),
            "dx check already runs {phase}: {verbs:?}"
        );
    }
    let check = MATRIX_CHECKS
        .iter()
        .find(|check| check.id == "check")
        .expect("check row");
    assert_eq!(check.args, ["check"]);
    assert_eq!(check.reports, ["sarif=check.sarif"]);
    assert!(check.passthrough);
}

/// The single-quoted JSON literals of a `${{ fromJSON(...) }}` expression.
fn quoted_json(expression: &str) -> Vec<Value> {
    expression
        .split('\'')
        .skip(1)
        .step_by(2)
        .filter_map(|literal| serde_json::from_str(literal).ok())
        .collect()
}

fn runner_table_matches(literal: &Value) -> bool {
    let Some(map) = literal.as_object() else {
        return false;
    };
    let table = hosts();
    map.len() == table.len()
        && table
            .iter()
            .all(|(platform, runner)| map.get(*platform).and_then(Value::as_str) == Some(*runner))
}

fn lists_every_host(literal: &Value) -> bool {
    let listed: Vec<&str> = literal
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let table = hosts();
    listed.len() == table.len() && table.iter().all(|(name, _)| listed.contains(name))
}

/// Why a workflow does not take its hosts from `hosts.txt`, one line per job that copies them.
fn host_copies(path: &str, text: &str) -> Vec<String> {
    let document = ci_workflow::parse(path, text).unwrap();
    let mut problems = Vec::new();
    for (id, job) in document["jobs"].as_object().into_iter().flatten() {
        let matrix = &job["strategy"]["matrix"];
        if matrix["platform"].is_array() {
            problems.push(format!("{path} job {id} lists its platforms"));
        }
        let include = matrix["include"].as_array().into_iter().flatten();
        if include.clone().any(|entry| !entry["runner"].is_null()) {
            problems.push(format!("{path} job {id} copies runner labels"));
        }
        let runs_on = job["runs-on"].as_str().unwrap_or_default();
        if runs_on.contains("matrix.platform")
            && !runs_on.contains(".outputs.runners)[matrix.platform]")
            && !quoted_json(runs_on).iter().any(runner_table_matches)
        {
            problems.push(format!("{path} job {id} maps platforms to runners itself"));
        }
        let quoted = quoted_json(matrix["platform"].as_str().unwrap_or_default());
        if !quoted.is_empty() && !quoted.iter().any(lists_every_host) {
            problems.push(format!(
                "{path} job {id} lists platforms but not every host"
            ));
        }
    }
    problems
}

fn host_drift(workflows: &[(&str, String)], consumer: &str, actionlint: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (path, text) in workflows {
        let document = ci_workflow::parse(path, text).unwrap();
        if document["jobs"]["hosts"]["uses"].as_str()
            != Some(format!("./{HOSTS_WORKFLOW}").as_str())
        {
            problems.push(format!("{path} has no hosts job calling {HOSTS_WORKFLOW}"));
        }
        problems.extend(host_copies(path, text));
    }
    problems.extend(host_copies(CONSUMER_WORKFLOW, consumer));
    let labels: Vec<&str> = actionlint
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- "))
        .collect();
    if !hosts().iter().all(|(_, runner)| labels.contains(runner)) {
        problems.push(format!("{ACTIONLINT_CONFIG} labels miss a runner"));
    }
    problems
}

fn copies() -> (Vec<(&'static str, String)>, String, String) {
    (
        HOST_WORKFLOWS
            .iter()
            .map(|path| (*path, read_runfiles(path)))
            .collect(),
        read_runfiles(CONSUMER_WORKFLOW),
        read_runfiles(ACTIONLINT_CONFIG),
    )
}

#[test]
fn workflows_read_the_host_table() {
    let (workflows, consumer, actionlint) = copies();
    assert_eq!(
        host_drift(&workflows, &consumer, &actionlint),
        Vec::<String>::new()
    );
    assert_eq!(
        host_copies(CI_WORKFLOW, &read_runfiles(CI_WORKFLOW)),
        Vec::<String>::new()
    );
    let reader = read_runfiles(HOSTS_WORKFLOW);
    assert!(
        reader.contains("tools/ci/input_validation/hosts.txt"),
        "{HOSTS_WORKFLOW} does not read hosts.txt"
    );
}

#[test]
fn ci_cancels_superseded_pull_request_runs_only() {
    let document = ci_workflow::parse(CI_WORKFLOW, &read_runfiles(CI_WORKFLOW)).unwrap();
    let concurrency = &document["concurrency"];
    let group = ci_workflow::text_at(&concurrency["group"], "ci concurrency group").unwrap();
    assert!(group.starts_with("ci-${{ github.workflow }}-"), "{group}");
    assert!(!group.contains("github.sha"), "{group}");
    assert!(group.contains("github.ref"), "{group}");
    let cancel =
        ci_workflow::text_at(&concurrency["cancel-in-progress"], "ci cancel-in-progress").unwrap();
    assert_eq!(cancel, "${{ github.event_name == 'pull_request' }}");
}

#[test]
fn host_drift_catches_a_copied_host_list() {
    let (workflows, consumer, actionlint) = copies();
    let catches = |workflows: &[(&str, String)], consumer: &str, actionlint: &str, what: &str| {
        let problems = host_drift(workflows, consumer, actionlint);
        assert!(
            problems.iter().any(|problem| problem.contains(what)),
            "{what}: {problems:?}"
        );
    };
    let edit = |from: &str, to: &str| -> Vec<(&'static str, String)> {
        workflows
            .iter()
            .map(|(path, text)| (*path, text.replacen(from, to, 1)))
            .collect()
    };
    let listed = edit(
        "platform: ${{ fromJSON(needs.hosts.outputs.platforms) }}",
        "platform: [linux_x86_64, macos_arm64]",
    );
    catches(&listed, &consumer, &actionlint, "lists its platforms");
    let mapped = edit(
        "runs-on: ${{ fromJSON(needs.hosts.outputs.runners)[matrix.platform] }}",
        "runs-on: ${{ fromJSON('{\"linux_x86_64\":\"ubuntu-latest\"}')[matrix.platform] }}",
    );
    catches(
        &mapped,
        &consumer,
        &actionlint,
        "maps platforms to runners itself",
    );
    let unhosted = edit(
        "uses: ./.github/workflows/hosts.yml",
        "uses: ./.github/workflows/x.yml",
    );
    catches(&unhosted, &consumer, &actionlint, "has no hosts job");
    let consumer = consumer.replacen(
        "platform: ${{ fromJSON(needs.validate.outputs.platforms) }}",
        "platform: ${{ fromJSON(needs.validate.outputs.platforms) }}\n        include:\n          - platform: linux_x86_64\n            runner: ubuntu-latest",
        1,
    );
    catches(&workflows, &consumer, &actionlint, "copies runner labels");
    let actionlint = actionlint.replace("macos-15-intel", "x");
    catches(
        &workflows,
        &read_runfiles(CONSUMER_WORKFLOW),
        &actionlint,
        ACTIONLINT_CONFIG,
    );
}

#[test]
fn docs_name_every_platform_and_check() {
    let table: BTreeSet<&str> = hosts().iter().map(|(name, _)| *name).collect();
    let text = env_text("DX_HOST_CELLS");
    let registry: BTreeSet<&str> = text.split_whitespace().collect();
    assert_eq!(table, registry);
    assert_eq!(hosts().len(), registry.len());
    let page = read_runfiles(DOCS);
    let missing: Vec<&str> = hosts()
        .iter()
        .map(|(name, _)| *name)
        .chain(MATRIX_CHECKS.iter().map(|check| check.id))
        .chain(["security-audit", "coverage"])
        .filter(|name| !page.contains(&format!("`{name}`")))
        .collect();
    assert!(missing.is_empty(), "{DOCS} never names {missing:?}");
}

#[test]
fn deployables_accept_empty_and_label_lists() {
    use input_validation::validate_deployables;
    assert_eq!(validate_deployables("").unwrap(), Vec::<String>::new());
    assert_eq!(
        validate_deployables(r#"["//pkg:npm", "@repo//pkg:github"]"#).unwrap(),
        vec!["//pkg:npm".to_string(), "@repo//pkg:github".to_string()]
    );
}

#[test]
fn deployables_reject_bad_input() {
    use input_validation::validate_deployables;
    for (text, says) in [
        ("[]", "empty array"),
        ("{}", "not an array"),
        ("//pkg:npm", "not a JSON array"),
        ("[1]", "not a label string"),
        (r#"["pkg:npm"]"#, "not a Bazel label"),
        (r#"["//pkg"]"#, "not a Bazel label"),
        (r#"["//pkg:a b"]"#, "not a Bazel label"),
        (r#"["//pkg:a","//pkg:a"]"#, "twice"),
    ] {
        let error = validate_deployables(text).unwrap_err();
        assert!(error.contains(says), "{text}: {error}");
    }
}

#[test]
fn deployables_mode_prints_labels_and_rejects_bad_lists() {
    let bin =
        runfiles_root().join(std::env::var("DX_INPUT_VALIDATION").expect("DX_INPUT_VALIDATION"));
    let run = |text: &str| {
        Command::new(&bin)
            .arg("deployables")
            .env("DX_DEPLOYABLES", text)
            .output()
            .expect("run input_validation_bin")
    };
    let good = run(r#"["//pkg:npm", "//pkg:gh"]"#);
    assert!(good.status.success());
    assert_eq!(
        String::from_utf8_lossy(&good.stdout),
        "//pkg:npm\n//pkg:gh\n"
    );
    let bad = run("[]");
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("empty array"));
}

fn ci_check_job() -> Value {
    let document = ci_workflow::parse(CI_WORKFLOW, &read_runfiles(CI_WORKFLOW)).unwrap();
    document["jobs"]["check"].clone()
}

#[test]
fn ci_check_fits_a_full_run_on_every_event() {
    let job = ci_check_job();
    assert_eq!(job["timeout-minutes"].as_u64(), Some(60));
    let setup = ci_workflow::steps_of(&job)
        .iter()
        .find(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| uses.ends_with("/setup-bazel"))
        })
        .expect("check sets up Bazel");
    assert_eq!(setup["with"]["free-disk"].as_bool(), Some(true));
}

#[test]
fn ci_check_on_push_compares_with_the_commit_before_the_push() {
    let job = ci_check_job();
    let scope = ci_workflow::text_at(&job["env"]["SCOPE"], "check SCOPE").unwrap();
    assert!(scope.contains("github.event.before"), "{scope}");
    assert!(scope.contains("--base=HEAD^1"), "{scope}");
    let zeros = "0".repeat(40);
    assert!(
        scope.contains(&format!("github.event.before == '{zeros}' && ''")),
        "{scope}"
    );
    let fetch = ci_workflow::steps_of(&job)
        .iter()
        .find(|step| {
            step["run"]
                .as_str()
                .is_some_and(|run| run.contains("git fetch"))
        })
        .expect("check fetches the commit before the push");
    assert_eq!(
        fetch["env"]["BEFORE"].as_str(),
        Some("${{ github.event.before }}")
    );
    assert!(fetch["if"].as_str().unwrap().contains(&zeros));
}

#[test]
fn ci_nightly_issue_lookup_does_not_hide_gh_failures() {
    let document = ci_workflow::parse(CI_WORKFLOW, &read_runfiles(CI_WORKFLOW)).unwrap();
    for name in ["nightly-failed", "nightly-passed"] {
        let find = ci_workflow::steps_of(&document["jobs"][name])
            .iter()
            .find(|step| step["id"].as_str() == Some("find"))
            .unwrap();
        let run = find["run"].as_str().unwrap();
        assert!(!run.contains(r#"echo "number=$(gh"#), "{name}: {run}");
        assert!(
            run.lines().any(|line| line.starts_with("number=$(gh ")),
            "{name}: {run}"
        );
        assert!(
            run.contains(r#"echo "number=$number" >> "$GITHUB_OUTPUT""#),
            "{name}: {run}"
        );
    }
}
