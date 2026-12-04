#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use dx_testing::{env_text, read_runfiles, runfiles_root};
use input_validation::{MATRIX_CHECKS, hosts};
use serde_json::Value;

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
const INPUTS: [&str; 4] = [
    "DX_PLATFORMS",
    "DX_INVOCATION_ID",
    "DX_FUZZ_TIME",
    "DX_BENCH_MAX_REGRESSION",
];

const COMMON_OUTPUTS: [(&str, &str); 4] = [
    (
        "check_lines",
        "check|check|sarif=check.sarif|true\nlicense-audit|license||false\ntest|test --timings|junit=junit.xml failures=failures.json results=results.json|true\nbuild|build --timings|failures=failures.json|true",
    ),
    (
        "checks",
        r#"[{"id":"check","args":["check"],"reports":["sarif=check.sarif"],"passthrough":true,"timeout":120},{"id":"license-audit","args":["license"],"reports":[],"passthrough":false,"timeout":30},{"id":"test","args":["test","--timings"],"reports":["junit=junit.xml","failures=failures.json","results=results.json"],"passthrough":true,"timeout":60},{"id":"build","args":["build","--timings"],"reports":["failures=failures.json"],"passthrough":true,"timeout":60}]"#,
    ),
    ("checks_timeout", "360"),
    (
        "runners",
        r#"{"linux_x86_64":"ubuntu-latest","linux_arm64":"ubuntu-24.04-arm","macos_arm64":"macos-15","macos_x86_64":"macos-15-intel","windows_x86_64":"windows-latest","windows_arm64":"windows-11-arm"}"#,
    ),
];

const CASES: &[Case] = &[
    Case {
        name: "fail_bench_max_regression_above_range",
        input: &[("DX_BENCH_MAX_REGRESSION", "101")],
        says: &[
            "dx-ci: DX_BENCH_MAX_REGRESSION='101' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_bench_max_regression_below_range",
        input: &[("DX_BENCH_MAX_REGRESSION", "-1")],
        says: &["dx-ci: DX_BENCH_MAX_REGRESSION='-1' is not a whole percent from 0 to 100."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_bench_max_regression_decimal",
        input: &[("DX_BENCH_MAX_REGRESSION", "80.5")],
        says: &["dx-ci: DX_BENCH_MAX_REGRESSION='80.5' is not a whole percent from 0 to 100."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_bench_max_regression_percent_sign",
        input: &[("DX_BENCH_MAX_REGRESSION", "80%")],
        says: &["dx-ci: DX_BENCH_MAX_REGRESSION='80%' is not a whole percent from 0 to 100."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_bench_max_regression_whitespace",
        input: &[("DX_BENCH_MAX_REGRESSION", " 80")],
        says: &["dx-ci: DX_BENCH_MAX_REGRESSION=' 80' is not a whole percent from 0 to 100."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_bench_max_regression_word",
        input: &[("DX_BENCH_MAX_REGRESSION", "eighty")],
        says: &["dx-ci: DX_BENCH_MAX_REGRESSION='eighty' is not a whole percent from 0 to 100."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_every_input",
        input: &[
            ("DX_BENCH_MAX_REGRESSION", "101"),
            ("DX_FUZZ_TIME", "soon"),
            ("DX_INVOCATION_ID", "a/b"),
            ("DX_PLATFORMS", r#"["plan9_x86_64"]"#),
        ],
        says: &[
            "dx-ci: DX_PLATFORMS names unknown platform 'plan9_x86_64'.",
            "dx-ci: DX_INVOCATION_ID='a/b' is not 1 to 40 letters, digits, underscores or hyphens.",
            "dx-ci: DX_FUZZ_TIME='soon' is not a duration such as 90s, 5m or 1h.",
            "dx-ci: DX_BENCH_MAX_REGRESSION='101' is not a whole percent from 0 to 100.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_fuzz_time_word",
        input: &[("DX_FUZZ_TIME", "soon")],
        says: &[
            "dx-ci: DX_FUZZ_TIME='soon' is not a duration such as 90s, 5m or 1h. Omit it for 300s.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_invocation_id_dot",
        input: &[("DX_INVOCATION_ID", "a.b")],
        says: &[
            "dx-ci: DX_INVOCATION_ID='a.b' is not 1 to 40 letters, digits, underscores or hyphens.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_invocation_id_slash",
        input: &[("DX_INVOCATION_ID", "a/b")],
        says: &[
            "dx-ci: DX_INVOCATION_ID='a/b' is not 1 to 40 letters, digits, underscores or hyphens.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_invocation_id_space",
        input: &[("DX_INVOCATION_ID", "a b")],
        says: &[
            "dx-ci: DX_INVOCATION_ID='a b' is not 1 to 40 letters, digits, underscores or hyphens.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_invocation_id_too_long",
        input: &[(
            "DX_INVOCATION_ID",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        )],
        says: &[
            "dx-ci: DX_INVOCATION_ID='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' is not 1 to 40 letters, digits, underscores or hyphens.",
        ],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_duplicate",
        input: &[(
            "DX_PLATFORMS",
            r#"["linux_x86_64","linux_arm64","linux_x86_64"]"#,
        )],
        says: &["dx-ci: DX_PLATFORMS lists 'linux_x86_64' twice."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_empty_array",
        input: &[("DX_PLATFORMS", "[]")],
        says: &["dx-ci: DX_PLATFORMS is an empty array."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_label_whitespace",
        input: &[("DX_PLATFORMS", r#"[" linux_x86_64 "]"#)],
        says: &["dx-ci: DX_PLATFORMS names unknown platform ' linux_x86_64 '."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_malformed_json",
        input: &[("DX_PLATFORMS", r#"["linux_x86_64""#)],
        says: &["dx-ci: DX_PLATFORMS is not a JSON array:"],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_number_element",
        input: &[("DX_PLATFORMS", "[80]")],
        says: &["dx-ci: DX_PLATFORMS holds a JSON number, not a platform label string."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_object",
        input: &[("DX_PLATFORMS", r#"{"a":1}"#)],
        says: &["dx-ci: DX_PLATFORMS is a JSON object, not an array."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_string",
        input: &[("DX_PLATFORMS", r#""linux_x86_64""#)],
        says: &["dx-ci: DX_PLATFORMS is a JSON string, not an array."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "fail_platforms_unknown_label",
        input: &[("DX_PLATFORMS", r#"["linux_ppc64le"]"#)],
        says: &["dx-ci: DX_PLATFORMS names unknown platform 'linux_ppc64le'."],
        outcome: Outcome::Rejected,
    },
    Case {
        name: "pass_all_platforms",
        input: &[(
            "DX_PLATFORMS",
            r#"["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]"#,
        )],
        says: &[
            r#"DX_PLATFORMS ["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]"#,
        ],
        outcome: Outcome::Accepted {
            platforms: r#"["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]"#,
            suffix: "",
        },
    },
    Case {
        name: "pass_bench_max_regression_hundred",
        input: &[("DX_BENCH_MAX_REGRESSION", "100")],
        says: &["DX_BENCH_MAX_REGRESSION 100"],
        outcome: Outcome::Accepted {
            platforms: r#"["linux_x86_64"]"#,
            suffix: "",
        },
    },
    Case {
        name: "pass_bench_max_regression_zero",
        input: &[("DX_BENCH_MAX_REGRESSION", "0")],
        says: &["DX_BENCH_MAX_REGRESSION 0"],
        outcome: Outcome::Accepted {
            platforms: r#"["linux_x86_64"]"#,
            suffix: "",
        },
    },
    Case {
        name: "pass_defaults",
        input: &[],
        says: &[r#"DX_PLATFORMS ["linux_x86_64"]"#],
        outcome: Outcome::Accepted {
            platforms: r#"["linux_x86_64"]"#,
            suffix: "",
        },
    },
    Case {
        name: "pass_invocation_id",
        input: &[("DX_INVOCATION_ID", "api-linux_x86_64")],
        says: &["DX_INVOCATION_ID api-linux_x86_64"],
        outcome: Outcome::Accepted {
            platforms: r#"["linux_x86_64"]"#,
            suffix: "-api-linux_x86_64",
        },
    },
];

enum Outcome {
    Rejected,
    Accepted {
        platforms: &'static str,
        suffix: &'static str,
    },
}

struct Case {
    name: &'static str,
    input: &'static [(&'static str, &'static str)],
    says: &'static [&'static str],
    outcome: Outcome,
}

impl Case {
    fn status(&self) -> i32 {
        i32::from(matches!(self.outcome, Outcome::Rejected))
    }

    fn outputs(&self) -> BTreeMap<String, String> {
        let Outcome::Accepted { platforms, suffix } = self.outcome else {
            return BTreeMap::new();
        };
        COMMON_OUTPUTS
            .into_iter()
            .chain([("platforms", platforms), ("artifact_suffix", suffix)])
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }
}

fn run(scratch: &std::path::Path, case: &Case) -> (i32, String, BTreeMap<String, String>) {
    let output = scratch.join(format!("{}.outputs", case.name));
    let bin =
        runfiles_root().join(std::env::var("DX_INPUT_VALIDATION").expect("DX_INPUT_VALIDATION"));
    let mut command = Command::new(bin);
    for name in INPUTS {
        command.env_remove(name);
    }
    for (key, value) in case.input {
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
fn every_case_states_one_expected_outcome() {
    assert!(!CASES.is_empty(), "no input validation case");
    let mut seen = BTreeSet::new();
    for case in CASES {
        assert!(seen.insert(case.name), "{} is listed twice", case.name);
        assert!(
            !case.says.is_empty(),
            "{} expects no validator text",
            case.name
        );
        assert_eq!(
            case.status() == 0,
            !case.outputs().is_empty(),
            "{} pairs its status with its outputs",
            case.name
        );
        for (name, _) in case.input {
            assert!(
                INPUTS.contains(name),
                "{} passes unread input {name}",
                case.name
            );
        }
    }
}

#[test]
fn cases_report_the_expected_diagnostic_and_write_the_validated_outputs() {
    let scratch = dx_test_scratch::scratch("input-validation").unwrap();
    for case in CASES {
        let name = case.name;
        let (code, text, written) = run(scratch.path(), case);
        assert_eq!(code, case.status(), "{name} exited {code}: {text}");
        for says in case.says {
            assert!(
                text.contains(says),
                "{name} never reported [{says}]: {text}"
            );
        }
        if case.status() == 0 {
            assert_eq!(
                written,
                case.outputs(),
                "{name} wrote other outputs: {text}"
            );
        } else {
            assert!(
                written.is_empty(),
                "{name} wrote {written:?} beside its rejection"
            );
        }
    }
}

#[test]
fn every_input_has_a_rejected_case() {
    let rejected: Vec<&str> = CASES
        .iter()
        .filter(|case| case.status() == 1)
        .flat_map(|case| case.input.iter().map(|(name, _)| *name))
        .collect();
    let missing: Vec<&str> = INPUTS
        .into_iter()
        .filter(|name| !rejected.contains(name))
        .collect();
    assert!(missing.is_empty(), "no case rejects {missing:?}");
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
fn host_table_matches_the_registry() {
    let table: BTreeSet<&str> = hosts().iter().map(|(name, _)| *name).collect();
    let text = env_text("DX_HOST_CELLS");
    let registry: BTreeSet<&str> = text.split_whitespace().collect();
    assert_eq!(table, registry);
    assert_eq!(hosts().len(), registry.len());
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

const SETUP_ACTION: &str = ".github/actions/setup-bazel/action.yml";
const PRESET_STEP: &str = "Write the Bazel preset layers";
const MACOS_DISK_STEP: &str = "Free preinstalled macOS content in the background";
const CACHE_JOBS: [&str; 2] = ["checks", "security-audit"];

fn consumer_jobs() -> Vec<(String, Value)> {
    ci_workflow::jobs(CONSUMER_WORKFLOW).unwrap()
}

fn step_named<'a>(job: &'a Value, name: &str) -> Option<&'a Value> {
    ci_workflow::steps_of(job)
        .iter()
        .find(|step| step["name"].as_str() == Some(name))
}

fn setup_bazel_steps(job: &Value) -> Vec<&Value> {
    ci_workflow::steps_of(job)
        .iter()
        .filter(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| uses.starts_with("bazel-contrib/setup-bazel@"))
        })
        .collect()
}

#[test]
fn only_checks_and_security_audit_save_local_caches() {
    let local = "${{ env.BAZEL_CONFIG == '' }}";
    for (id, job) in consumer_jobs() {
        let want = CACHE_JOBS.contains(&id.as_str()).then_some(local);
        for setup in setup_bazel_steps(&job) {
            for key in ["bazelisk-cache", "disk-cache", "repository-cache"] {
                let got = setup["with"][key].as_str().or_else(|| {
                    setup["with"][key]
                        .as_bool()
                        .map(|on| if on { "true" } else { "false" })
                });
                assert_eq!(got, want.or(Some("false")), "{id}: {key}");
            }
        }
    }
}

#[test]
fn the_setup_bazel_action_keeps_local_caches_when_asked() {
    let action = ci_workflow::parse(SETUP_ACTION, &read_runfiles(SETUP_ACTION)).unwrap();
    let steps = action["runs"]["steps"].as_array().unwrap();
    let setup = steps
        .iter()
        .find(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| uses.starts_with("bazel-contrib/setup-bazel@"))
        })
        .expect("the action runs setup-bazel");
    for key in ["bazelisk-cache", "disk-cache", "repository-cache"] {
        assert_eq!(
            setup["with"][key].as_str(),
            Some("${{ inputs.local-cache }}"),
            "{key}"
        );
    }
    assert_eq!(
        action["inputs"]["local-cache"]["default"].as_str(),
        Some("false")
    );
    let check = ci_check_job();
    let used = ci_workflow::steps_of(&check)
        .iter()
        .find(|step| step["uses"].as_str() == Some("./.github/actions/setup-bazel"))
        .expect("check sets up Bazel");
    assert_eq!(
        used["with"]["local-cache"].as_str(),
        Some("${{ env.BAZEL_CONFIG == '' }}")
    );
}

#[cfg(unix)]
fn bazel_args_of(job: &str, step: &Value, bazel_config: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let scratch = dx_test_scratch::scratch("consumer_step_flags").unwrap();
    let bin = scratch.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("bazel");
    std::fs::write(
        &fake,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$DX_FAKE_LOG\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let log = scratch.path().join("log");
    let code = ci_workflow::step_code(step).join("\n");
    let done = Command::new("bash")
        .arg("-c")
        .arg(&code)
        .current_dir(scratch.path())
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("BAZEL_CONFIG", bazel_config)
        .env("BB_ARGS", "--bazelrc=cache.rc")
        .env("DX_FAKE_LOG", &log)
        .output()
        .expect("run bash");
    assert!(done.status.success(), "{job}: {done:?}");
    std::fs::read_to_string(&log).unwrap_or_else(|_| panic!("{job} never ran Bazel"))
}

#[cfg(unix)]
#[test]
fn flags_before_the_preset_layers_exist_name_no_config() {
    let jobs = consumer_jobs();
    let config = "--config=ci --config=ci-pr";
    let validate = &jobs.iter().find(|(id, _)| id == "validate").unwrap().1;
    let validate_step = step_named(validate, "Validate workflow inputs").unwrap();
    let checks = &jobs.iter().find(|(id, _)| id == "checks").unwrap().1;
    let preset = step_named(checks, PRESET_STEP).expect("checks writes the preset layers");
    for (job, step) in [("validate", validate_step), ("preset layers", preset)] {
        let flags = bazel_args_of(job, step, config);
        assert!(flags.contains("--lockfile_mode=error"), "{job}: {flags}");
        assert!(!flags.contains("--config="), "{job}: {flags}");
    }
}

#[test]
fn macos_matrix_jobs_free_disk_before_setting_up_bazel() {
    let jobs = consumer_jobs();
    for id in ["checks", "security-audit"] {
        let job = &jobs.iter().find(|(name, _)| name == id).unwrap().1;
        let steps = ci_workflow::steps_of(job);
        let free = steps
            .iter()
            .position(|step| step["name"].as_str() == Some(MACOS_DISK_STEP))
            .unwrap_or_else(|| panic!("{id} frees macOS disk"));
        let setup = steps
            .iter()
            .position(|step| {
                step["uses"]
                    .as_str()
                    .is_some_and(|uses| uses.starts_with("bazel-contrib/setup-bazel@"))
            })
            .unwrap();
        assert!(free < setup, "{id}");
        assert_eq!(
            steps[free]["if"].as_str(),
            Some("${{ runner.os == 'macOS' }}"),
            "{id}"
        );
    }
}
