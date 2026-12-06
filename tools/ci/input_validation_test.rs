#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Checks input validation.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::fs;
    #[cfg(unix)]
    use std::fs::Permissions;
    use std::path::Path;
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

    #[cfg(unix)]
    const PRESET_STEP: &str = "Write the Bazel preset layers";
    const COMMON_KEYS: [&str; 4] = ["check_lines", "checks", "checks_timeout", "runners"];

    const CASES: &[Case] = &[
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "101")],
            name: "fail_bench_max_regression_above_range",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION='101' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "-1")],
            name: "fail_bench_max_regression_below_range",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_BENCH_MAX_REGRESSION='-1' is not a whole percent from 0 to 100."],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "80.5")],
            name: "fail_bench_max_regression_decimal",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_BENCH_MAX_REGRESSION='80.5' is not a whole percent from 0 to 100."],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "80%")],
            name: "fail_bench_max_regression_percent_sign",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_BENCH_MAX_REGRESSION='80%' is not a whole percent from 0 to 100."],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", " 80")],
            name: "fail_bench_max_regression_whitespace",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_BENCH_MAX_REGRESSION=' 80' is not a whole percent from 0 to 100."],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "eighty")],
            name: "fail_bench_max_regression_word",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION='eighty' is not a whole percent from 0 to 100.",
            ],
        },
        Case {
            input: &[
                ("DX_BENCH_MAX_REGRESSION", "101"),
                ("DX_FUZZ_TIME", "soon"),
                ("DX_INVOCATION_ID", "a/b"),
                ("DX_PLATFORMS", r#"["plan9_x86_64"]"#),
            ],
            name: "fail_every_input",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS names unknown platform 'plan9_x86_64'.",
                "dx-ci: DX_INVOCATION_ID='a/b' is not 1 to 40 letters, digits, underscores or hyphens.",
                "dx-ci: DX_FUZZ_TIME='soon' is not a duration such as 90s, 5m or 1h.",
                "dx-ci: DX_BENCH_MAX_REGRESSION='101' is not a whole percent from 0 to 100.",
            ],
        },
        Case {
            input: &[("DX_FUZZ_TIME", "soon")],
            name: "fail_fuzz_time_word",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_FUZZ_TIME='soon' is not a duration such as 90s, 5m or 1h. Omit it for 300s.",
            ],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "a.b")],
            name: "fail_invocation_id_dot",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_INVOCATION_ID='a.b' is not 1 to 40 letters, digits, underscores or hyphens.",
            ],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "a/b")],
            name: "fail_invocation_id_slash",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_INVOCATION_ID='a/b' is not 1 to 40 letters, digits, underscores or hyphens.",
            ],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "a b")],
            name: "fail_invocation_id_space",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_INVOCATION_ID='a b' is not 1 to 40 letters, digits, underscores or hyphens.",
            ],
        },
        Case {
            input: &[(
                "DX_INVOCATION_ID",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            )],
            name: "fail_invocation_id_too_long",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_INVOCATION_ID='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' is not 1 to 40 letters, digits, underscores or hyphens.",
            ],
        },
        Case {
            input: &[(
                "DX_PLATFORMS",
                r#"["linux_x86_64","linux_arm64","linux_x86_64"]"#,
            )],
            name: "fail_platforms_duplicate",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS lists 'linux_x86_64' twice."],
        },
        Case {
            input: &[("DX_PLATFORMS", "[]")],
            name: "fail_platforms_empty_array",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS is an empty array."],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"[" linux_x86_64 "]"#)],
            name: "fail_platforms_label_whitespace",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS names unknown platform ' linux_x86_64 '."],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"["linux_x86_64""#)],
            name: "fail_platforms_malformed_json",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS is not a JSON array:"],
        },
        Case {
            input: &[("DX_PLATFORMS", "[80]")],
            name: "fail_platforms_number_element",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS holds a JSON number, not a platform label string."],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"{"a":1}"#)],
            name: "fail_platforms_object",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS is a JSON object, not an array."],
        },
        Case {
            input: &[("DX_PLATFORMS", r#""linux_x86_64""#)],
            name: "fail_platforms_string",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS is a JSON string, not an array."],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"["linux_ppc64le"]"#)],
            name: "fail_platforms_unknown_label",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS names unknown platform 'linux_ppc64le'."],
        },
        Case {
            input: &[(
                "DX_PLATFORMS",
                r#"["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]"#,
            )],
            name: "pass_all_platforms",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]"#,
                suffix: "",
            },
            says: &[
                r#"DX_PLATFORMS ["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]"#,
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "100")],
            name: "pass_bench_max_regression_hundred",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "",
            },
            says: &["DX_BENCH_MAX_REGRESSION 100"],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "0")],
            name: "pass_bench_max_regression_zero",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "",
            },
            says: &["DX_BENCH_MAX_REGRESSION 0"],
        },
        Case {
            input: &[],
            name: "pass_defaults",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "",
            },
            says: &[r#"DX_PLATFORMS ["linux_x86_64"]"#],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "api-linux_x86_64")],
            name: "pass_invocation_id",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "-api-linux_x86_64",
            },
            says: &["DX_INVOCATION_ID api-linux_x86_64"],
        },
    ];

    enum Outcome {
        Accepted {
            platforms: &'static str,
            suffix: &'static str,
        },
        Rejected,
    }

    struct Case {
        input: &'static [(&'static str, &'static str)],
        name: &'static str,
        outcome: Outcome,
        says: &'static [&'static str],
    }

    impl Case {
        fn outputs(&self) -> BTreeMap<String, String> {
            let Outcome::Accepted { platforms, suffix } = self.outcome else {
                return BTreeMap::new();
            };
            [("platforms", platforms), ("artifact_suffix", suffix)]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect()
        }

        fn status(&self) -> i32 {
            i32::from(matches!(self.outcome, Outcome::Rejected))
        }
    }

    fn run(scratch: &Path, case: &Case) -> (i32, String, BTreeMap<String, String>) {
        let output = scratch.join(format!("{}.outputs", case.name));
        let bin =
            runfiles_root().join(env::var("DX_INPUT_VALIDATION").expect("DX_INPUT_VALIDATION"));
        let mut command = Command::new(bin);
        for name in INPUTS {
            let _unused = command.env_remove(name);
        }
        for &(key, value) in case.input {
            let _unused = command.env(key, value);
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
        let mut lines = fs::read_to_string(&output)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
            .into_iter();
        while let Some(line) = lines.next() {
            if let Some((key, _)) = line.split_once("<<DX_EOF") {
                let body: Vec<String> = lines
                    .by_ref()
                    .take_while(|entry| entry != "DX_EOF")
                    .collect();
                let _unused = written.insert(key.to_owned(), body.join("\n"));
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let _unused = written.insert(key.to_owned(), value.to_owned());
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
                case.status() == 0i32,
                !case.outputs().is_empty(),
                "{} pairs its status with its outputs",
                case.name
            );
            for &(name, _) in case.input {
                assert!(
                    INPUTS.contains(&name),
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
            if case.status() == 0i32 {
                for key in COMMON_KEYS {
                    assert!(written.contains_key(key), "{name} wrote no {key}: {text}");
                }
                for (key, value) in case.outputs() {
                    assert_eq!(
                        written.get(&key),
                        Some(&value),
                        "{name} wrote another {key}: {text}"
                    );
                }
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
            .filter(|case| case.status() == 1i32)
            .flat_map(|case| case.input.iter().map(|&(name, _)| name))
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
                            .all(|ch| ch.is_ascii_alphanumeric() || extra.contains(ch))
                };
                assert!(
                    kind.chars().all(|ch| ch.is_ascii_lowercase()) && word(file, "_.-"),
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
            && table.iter().all(|&(platform, runner)| {
                map.get(platform).and_then(Value::as_str) == Some(runner)
            })
    }

    fn lists_every_host(literal: &Value) -> bool {
        let listed: Vec<&str> = literal
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let table = hosts();
        listed.len() == table.len() && table.iter().all(|&(name, _)| listed.contains(&name))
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
        for &(path, ref text) in workflows {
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
        if !hosts().iter().all(|&(_, runner)| labels.contains(&runner)) {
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
    fn host_drift_catches_a_copied_host_list() {
        let (workflows, consumer, actionlint) = copies();
        let catches =
            |files: &[(&str, String)], consumer_text: &str, lint_config: &str, what: &str| {
                let problems = host_drift(files, consumer_text, lint_config);
                assert!(
                    problems.iter().any(|problem| problem.contains(what)),
                    "{what}: {problems:?}"
                );
            };
        let edit = |from: &str, to: &str| -> Vec<(&'static str, String)> {
            workflows
                .iter()
                .map(|&(path, ref text)| (path, text.replacen(from, to, 1)))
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
        let copied = consumer.replacen(
            "platform: ${{ fromJSON(needs.validate.outputs.platforms) }}",
            "platform: ${{ fromJSON(needs.validate.outputs.platforms) }}\n        include:\n          - platform: linux_x86_64\n            runner: ubuntu-latest",
            1,
        );
        catches(&workflows, &copied, &actionlint, "copies runner labels");
        let patched = actionlint.replace("macos-15-intel", "x");
        catches(
            &workflows,
            &read_runfiles(CONSUMER_WORKFLOW),
            &patched,
            ACTIONLINT_CONFIG,
        );
    }

    #[test]
    fn host_table_matches_the_registry() {
        let table: BTreeSet<&str> = hosts().iter().map(|&(name, _)| name).collect();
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
            vec!["//pkg:npm".to_owned(), "@repo//pkg:github".to_owned()]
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
            runfiles_root().join(env::var("DX_INPUT_VALIDATION").expect("DX_INPUT_VALIDATION"));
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

    #[cfg(unix)]
    fn consumer_jobs() -> Vec<(String, Value)> {
        ci_workflow::jobs(CONSUMER_WORKFLOW).unwrap()
    }

    #[cfg(unix)]
    fn step_named<'job>(job: &'job Value, name: &str) -> Option<&'job Value> {
        ci_workflow::steps_of(job)
            .iter()
            .find(|step| step["name"].as_str() == Some(name))
    }

    #[cfg(unix)]
    fn bazel_args_of(job: &str, step: &Value, bazel_config: &str) -> String {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::scratch("consumer_step_flags").unwrap();
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("bazel");
        fs::write(
            &fake,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$DX_FAKE_LOG\"\n",
        )
        .unwrap();
        fs::set_permissions(&fake, Permissions::from_mode(0o755)).unwrap();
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
        fs::read_to_string(&log).unwrap_or_else(|_| panic!("{job} never ran Bazel"))
    }

    #[cfg(unix)]
    #[test]
    fn flags_before_the_preset_exists_name_no_config() {
        let jobs = consumer_jobs();
        let config = "--config=ci --config=ci-pr";
        let validate = &jobs
            .iter()
            .find(|&entry| {
                let id = &entry.0;
                id == "validate"
            })
            .unwrap()
            .1;
        let validate_step = step_named(validate, "Validate workflow inputs").unwrap();
        let checks = &jobs
            .iter()
            .find(|&entry| {
                let id = &entry.0;
                id == "checks"
            })
            .unwrap()
            .1;
        let preset = step_named(checks, PRESET_STEP).expect("checks writes the preset");
        for (job, step) in [("validate", validate_step), ("preset", preset)] {
            let flags = bazel_args_of(job, step, config);
            assert!(flags.contains("--lockfile_mode=error"), "{job}: {flags}");
            assert!(!flags.contains("--config="), "{job}: {flags}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_checks_step_runs_the_tests_once_under_coverage_for_every_scope() {
        use std::os::unix::fs::PermissionsExt as _;
        let jobs = consumer_jobs();
        let checks = &jobs
            .iter()
            .find(|&entry| {
                let id = &entry.0;
                id == "checks"
            })
            .unwrap()
            .1;
        let step = step_named(checks, "Run the checks").expect("checks runs dx");
        let code = ci_workflow::step_code(step).join("\n");
        let lines = MATRIX_CHECKS
            .iter()
            .map(|check| {
                format!(
                    "{}|{}|{}|{}",
                    check.id,
                    check.args.join(" "),
                    check.reports.join(" "),
                    check.passthrough
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        for (affected, scope) in [("true", "--affected"), ("false", "//...")] {
            let scratch = dx_test_scratch::scratch("consumer_checks_step").unwrap();
            let root = scratch.path();
            let bin = root.join("bin");
            fs::create_dir_all(&bin).unwrap();
            let executable = |path: &Path, text: &str| {
                fs::write(path, text).unwrap();
                fs::set_permissions(path, Permissions::from_mode(0o755)).unwrap();
            };
            executable(
                &bin.join("bazel"),
                &format!(
                    "#!/bin/sh\ncase \"$1\" in\n  cquery) echo bin/dx ;;\n  info) echo {} ;;\nesac\n",
                    root.display()
                ),
            );
            executable(
                &root.join("bin/dx"),
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$DX_FAKE_LOG\"\n",
            );
            let log = root.join("log");
            let done = Command::new("bash")
                .arg("-c")
                .arg(&code)
                .current_dir(root)
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("BAZEL_CONFIG", "")
                .env("BB_ARGS", "")
                .env("RUNNER_TEMP", root)
                .env("GITHUB_STEP_SUMMARY", root.join("summary"))
                .env("DX_AFFECTED", affected)
                .env("DX_CHECK_LINES", &lines)
                .env("DX_FAKE_LOG", &log)
                .output()
                .expect("run bash");
            assert!(done.status.success(), "{affected}: {done:?}");
            let calls = fs::read_to_string(&log).unwrap();
            let verbs = |verb: &str| {
                calls
                    .lines()
                    .filter(|call| call.split(' ').next() == Some(verb))
                    .count()
            };
            let covered: Vec<&str> = calls
                .lines()
                .filter(|call| call.contains(" --coverage "))
                .collect();
            assert_eq!(verbs("test"), 0, "{affected}: {calls}");
            assert_eq!(verbs("coverage"), 0, "{affected}: {calls}");
            assert_eq!(covered.len(), 1, "{affected}: {calls}");
            assert!(covered[0].starts_with("check "), "{affected}: {calls}");
            assert!(covered[0].contains(scope), "{affected}: {calls}");
        }
    }

    #[test]
    fn push_checks_everything_and_pull_requests_check_what_they_affect() {
        let text = read_runfiles(CI_WORKFLOW);
        for stale in ["push_base", "--since"] {
            assert!(!text.contains(stale), "ci.yml still mentions {stale}");
        }
        let check = ci_workflow::steps(CI_WORKFLOW, "check").unwrap();
        let scope = check
            .iter()
            .find(|step| step["name"].as_str() == Some("dx check"))
            .and_then(|step| step["env"]["SCOPE"].as_str())
            .expect("the dx check step sets SCOPE");
        assert!(
            scope.contains("github.event_name == 'push' && '//...'"),
            "{scope}"
        );
        assert!(
            scope.contains("format('--affected --base={0}', steps.base.outputs.sha)"),
            "{scope}"
        );
        let merge_base = check
            .iter()
            .find(|step| step["id"].as_str() == Some("base"))
            .expect("pull requests find their merge base");
        assert_eq!(
            merge_base["if"].as_str(),
            Some("${{ github.event_name == 'pull_request' }}")
        );
        let code = ci_workflow::step_code(merge_base).join("\n");
        assert!(
            code.contains("git merge-base \"$TARGET_TIP\" HEAD"),
            "{code}"
        );
        assert!(!code.contains("HEAD^1"), "{code}");
        let depth =
            ci_workflow::job(CI_WORKFLOW, "check").unwrap()["steps"][0]["with"]["fetch-depth"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
        assert!(
            depth.contains("pull_request' && 0"),
            "full history for the merge base: {depth}"
        );
        let clippy = ci_workflow::steps(CI_WORKFLOW, "clippy-all-hosts").unwrap();
        let listing = clippy
            .iter()
            .find(|step| {
                ci_workflow::step_code(step)
                    .join("\n")
                    .contains("--affected")
            })
            .expect("clippy lists the affected targets");
        let condition = listing["if"].as_str().unwrap_or_default();
        assert!(
            condition.contains("github.event_name == 'push'"),
            "{condition}"
        );
        assert!(condition.starts_with("${{ !("), "{condition}");
        let env = listing["env"]["BASE"].as_str().unwrap_or_default();
        assert!(
            env.contains("format('--base={0}', steps.base.outputs.sha)"),
            "{env}"
        );
        assert!(
            !ci_workflow::step_code(listing)
                .join("\n")
                .contains("HEAD^1")
        );
    }
}
