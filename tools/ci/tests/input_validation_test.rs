extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::process::Command;

    use dx_testing::{env_file, env_text, read_runfiles, workflow_files};
    use input_validation::{MATRIX_CHECKS, Run, aggregate, hosts};
    use serde_json::Value;

    const CONSUMER_WORKFLOW: &str = ".github/workflows/reusable-consumer.yml";
    const ACTIONLINT_CONFIG: &str = ".github/actionlint.yaml";
    const INPUTS: [&str; 4] = [
        "DX_PLATFORMS",
        "DX_INVOCATION_ID",
        "DX_FUZZ_TIME",
        "DX_BENCH_MAX_REGRESSION",
    ];

    #[cfg(unix)]
    const AGGREGATE_STEP: &str = "Fail unless every selected check succeeded or was superseded";
    const COMMON_KEYS: [&str; 3] = ["check_lines", "checks", "checks_timeout"];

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
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION='-1' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "80.5")],
            name: "fail_bench_max_regression_decimal",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION='80.5' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "80%")],
            name: "fail_bench_max_regression_percent_sign",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION='80%' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", " 80")],
            name: "fail_bench_max_regression_whitespace",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION=' 80' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "eighty")],
            name: "fail_bench_max_regression_word",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_BENCH_MAX_REGRESSION='eighty' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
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
                "dx-ci: DX_PLATFORMS names unknown platform 'plan9_x86_64'. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64.",
                "dx-ci: DX_INVOCATION_ID='a/b' is not 1 to 40 letters, digits, underscores or hyphens. Give every call in one parent run its own ID, or omit it for a single call.",
                "dx-ci: DX_FUZZ_TIME='soon' is not a duration such as 90s, 5m or 1h. Omit it for 300s.",
                "dx-ci: DX_BENCH_MAX_REGRESSION='101' is not a whole percent from 0 to 100. Write a whole number such as 80, or omit it to use 20.",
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
                "dx-ci: DX_INVOCATION_ID='a.b' is not 1 to 40 letters, digits, underscores or hyphens. Give every call in one parent run its own ID, or omit it for a single call.",
            ],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "a/b")],
            name: "fail_invocation_id_slash",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_INVOCATION_ID='a/b' is not 1 to 40 letters, digits, underscores or hyphens. Give every call in one parent run its own ID, or omit it for a single call.",
            ],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "a b")],
            name: "fail_invocation_id_space",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_INVOCATION_ID='a b' is not 1 to 40 letters, digits, underscores or hyphens. Give every call in one parent run its own ID, or omit it for a single call.",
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
                "dx-ci: DX_INVOCATION_ID='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' is not 1 to 40 letters, digits, underscores or hyphens. Give every call in one parent run its own ID, or omit it for a single call.",
            ],
        },
        Case {
            input: &[(
                "DX_PLATFORMS",
                r#"["linux_x86_64","linux_arm64","linux_x86_64"]"#,
            )],
            name: "fail_platforms_duplicate",
            outcome: Outcome::Rejected,
            says: &["dx-ci: DX_PLATFORMS lists 'linux_x86_64' twice. List every platform once."],
        },
        Case {
            input: &[("DX_PLATFORMS", "[]")],
            name: "fail_platforms_empty_array",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS is an empty array. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64. Omit it to run linux_x86_64.",
            ],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"[" linux_x86_64 "]"#)],
            name: "fail_platforms_label_whitespace",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS names unknown platform ' linux_x86_64 '. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64.",
            ],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"["linux_x86_64""#)],
            name: "fail_platforms_malformed_json",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS is not a JSON array: expected ',' or ']' at position 15. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64. Omit it to run linux_x86_64.",
            ],
        },
        Case {
            input: &[("DX_PLATFORMS", "[80]")],
            name: "fail_platforms_number_element",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS holds a JSON number, not a platform label string. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64. Omit it to run linux_x86_64.",
            ],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"{"a":1}"#)],
            name: "fail_platforms_object",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS is a JSON object, not an array. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64. Omit it to run linux_x86_64.",
            ],
        },
        Case {
            input: &[("DX_PLATFORMS", r#""linux_x86_64""#)],
            name: "fail_platforms_string",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS is a JSON string, not an array. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64. Omit it to run linux_x86_64.",
            ],
        },
        Case {
            input: &[("DX_PLATFORMS", r#"["linux_ppc64le"]"#)],
            name: "fail_platforms_unknown_label",
            outcome: Outcome::Rejected,
            says: &[
                "dx-ci: DX_PLATFORMS names unknown platform 'linux_ppc64le'. Accepted: linux_x86_64, linux_arm64, macos_arm64, macos_x86_64, windows_x86_64, windows_arm64.",
            ],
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
                "checks check,test,build",
                "DX_INVOCATION_ID (none)",
                "DX_BENCH_MAX_REGRESSION (none)",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "100")],
            name: "pass_bench_max_regression_hundred",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "",
            },
            says: &[
                r#"DX_PLATFORMS ["linux_x86_64"]"#,
                "checks check,test,build",
                "DX_INVOCATION_ID (none)",
                "DX_BENCH_MAX_REGRESSION 100",
            ],
        },
        Case {
            input: &[("DX_BENCH_MAX_REGRESSION", "0")],
            name: "pass_bench_max_regression_zero",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "",
            },
            says: &[
                r#"DX_PLATFORMS ["linux_x86_64"]"#,
                "checks check,test,build",
                "DX_INVOCATION_ID (none)",
                "DX_BENCH_MAX_REGRESSION 0",
            ],
        },
        Case {
            input: &[],
            name: "pass_defaults",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "",
            },
            says: &[
                r#"DX_PLATFORMS ["linux_x86_64"]"#,
                "checks check,test,build",
                "DX_INVOCATION_ID (none)",
                "DX_BENCH_MAX_REGRESSION (none)",
            ],
        },
        Case {
            input: &[("DX_INVOCATION_ID", "api-linux_x86_64")],
            name: "pass_invocation_id",
            outcome: Outcome::Accepted {
                platforms: r#"["linux_x86_64"]"#,
                suffix: "-api-linux_x86_64",
            },
            says: &[
                r#"DX_PLATFORMS ["linux_x86_64"]"#,
                "checks check,test,build",
                "DX_INVOCATION_ID api-linux_x86_64",
                "DX_BENCH_MAX_REGRESSION (none)",
            ],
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

    fn validate_case(case: &Case) -> Result<input_validation::Validated, Vec<String>> {
        input_validation::validate(|name| {
            case.input
                .iter()
                .find(|&&(key, _)| key == name)
                .map(|&(_, value)| value.to_owned())
                .unwrap_or_default()
        })
    }

    fn parse_github_output(text: &str) -> BTreeMap<String, String> {
        let mut written = BTreeMap::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            if let Some((key, _)) = line.split_once("<<DX_EOF") {
                let body: Vec<&str> = lines
                    .by_ref()
                    .take_while(|entry| *entry != "DX_EOF")
                    .collect();
                let _unused = written.insert(key.to_owned(), body.join("\n"));
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let _unused = written.insert(key.to_owned(), value.to_owned());
            }
        }
        written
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
    fn cases_report_the_expected_diagnostic_and_produce_the_validated_outputs() {
        let mut reports = Vec::new();
        for case in CASES {
            let name = case.name;
            let (text, written) = match validate_case(case) {
                Ok(validated) => {
                    assert_eq!(case.status(), 0i32, "{name} was accepted");
                    (validated.summary.join("\n"), validated.outputs)
                }
                Err(messages) => {
                    assert_eq!(case.status(), 1i32, "{name} was rejected: {messages:?}");
                    let lines: Vec<String> = messages
                        .iter()
                        .map(|message| format!("dx-ci: {message}"))
                        .collect();
                    (lines.join("\n"), BTreeMap::new())
                }
            };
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
            reports.push((name, text));
        }
        let expected: Vec<(&str, String)> = CASES
            .iter()
            .map(|case| (case.name, case.says.join("\n")))
            .collect();
        assert_eq!(reports, expected);
    }

    #[test]
    fn binary_writes_the_github_output_and_exits_zero() {
        let case = CASES
            .iter()
            .find(|case| case.status() == 0i32 && !case.input.is_empty())
            .expect("an accepted case with inputs");
        let expected = validate_case(case).expect("accepted case").outputs;
        let scratch = dx_test_scratch::tempdir("input-validation");
        let output = scratch.path().join("outputs");
        let bin = env_file("DX_INPUT_VALIDATION");
        let mut command = Command::new(bin);
        for name in INPUTS {
            let _unused = command.env_remove(name);
        }
        for &(key, value) in case.input {
            let _unused = command.env(key, value);
        }
        let done = command
            .env("GITHUB_OUTPUT", &output)
            .run_output()
            .expect("run input_validation_bin");
        dx_testing::assert_success(&done);
        let written = parse_github_output(&fs::read_to_string(&output).unwrap());
        assert_eq!(written, expected);
        assert!(
            expected.values().any(|value| value.contains('\n')),
            "no output exercises the heredoc form"
        );
    }

    fn binary() -> std::path::PathBuf {
        env_file("DX_INPUT_VALIDATION")
    }

    #[test]
    fn binary_exits_non_zero_and_reports_on_rejection() {
        let case = CASES
            .iter()
            .find(|case| case.status() == 1i32)
            .expect("a rejected case");
        let scratch = dx_test_scratch::tempdir("input-validation-reject");
        let output = scratch.path().join("outputs");
        let mut command = Command::new(binary());
        for name in INPUTS {
            let _unused = command.env_remove(name);
        }
        for &(key, value) in case.input {
            let _unused = command.env(key, value);
        }
        let done = command
            .env("GITHUB_OUTPUT", &output)
            .run_output()
            .expect("run input_validation_bin");
        assert!(!done.status.success(), "{} exited zero", case.name);
        assert_eq!(
            String::from_utf8_lossy(&done.stderr),
            format!("{}\n", case.says.join("\n")),
            "{}",
            case.name
        );
        assert!(
            !output.exists(),
            "{} wrote outputs beside its rejection",
            case.name
        );
    }

    #[test]
    fn deployables_mode_prints_labels() {
        let good = Command::new(binary())
            .arg("deployables")
            .env("DX_DEPLOYABLES", r#"["//pkg:npm", "//pkg:gh"]"#)
            .run_output()
            .expect("run input_validation_bin");
        dx_testing::assert_success(&good);
        assert_eq!(
            String::from_utf8_lossy(&good.stdout),
            "//pkg:npm\n//pkg:gh\n"
        );
    }

    #[test]
    fn binary_names_what_stops_each_mode() {
        let scratch = dx_test_scratch::tempdir("input-validation-stopped");
        let dir = scratch.path().to_str().unwrap();
        let stops: Vec<String> = [
            (&["deployables"][..], ("DX_DEPLOYABLES", "[]")),
            (&["aggregate"], ("DX_JOBS", "absent.json")),
            (&[], ("GITHUB_OUTPUT", "")),
            (&[], ("GITHUB_OUTPUT", dir)),
        ]
        .into_iter()
        .map(|(args, (key, value))| {
            let mut command = Command::new(binary());
            for name in INPUTS {
                let _unused = command.env_remove(name);
            }
            let done = command
                .args(args)
                .current_dir(scratch.path())
                .env(key, value)
                .run_output()
                .expect("run input_validation_bin");
            dx_testing::assert_exit_code(&done, 1);
            String::from_utf8_lossy(&done.stderr).into_owned()
        })
        .collect();
        let unread = fs::read_to_string(scratch.path().join("absent.json")).unwrap_err();
        let unwritable = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir)
            .unwrap_err();
        assert_eq!(
            stops,
            [
                "dx-ci: DX_DEPLOYABLES is an empty array. Pass a JSON array of labels such as [\"//pkg:npm\"], or leave it empty to publish every deployment tagged release.\n".to_owned(),
                format!("dx-ci: cannot read the jobs of this run from DX_JOBS=absent.json: {unread}\n"),
                "dx-ci: GITHUB_OUTPUT is unset, so the validated inputs cannot reach the jobs.\n".to_owned(),
                format!("dx-ci: cannot write {dir}: {unwritable}\n"),
            ]
        );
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
    }

    fn quoted_json(expression: &str) -> Vec<Value> {
        expression
            .split('\'')
            .skip(1)
            .step_by(2)
            .filter_map(|literal| serde_json::from_str(literal).ok())
            .collect()
    }

    fn runs_every_host_on_its_runner(runs_on: &str) -> bool {
        hosts().iter().all(|&(platform, runner)| {
            let context = |name: &str| {
                if name == "matrix.platform" {
                    ci_workflow::Outcome::Known(Value::from(platform))
                } else {
                    ci_workflow::Outcome::Unknown
                }
            };
            matches!(
                ci_workflow::evaluate(runs_on, &context),
                Ok(ci_workflow::Outcome::Known(Value::String(label))) if label == runner
            )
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

    fn host_copies(path: &str, text: &str) -> Vec<String> {
        let document = ci_workflow::parse(path, text).unwrap();
        let mut problems = Vec::new();
        if let Some(list) = document["env"]["PLATFORMS"].as_str()
            && !serde_json::from_str(list).is_ok_and(|literal: Value| lists_every_host(&literal))
        {
            problems.push(format!("{path} env PLATFORMS does not list every host"));
        }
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
            if runs_on.contains("matrix.platform") && !runs_every_host_on_its_runner(runs_on) {
                problems.push(format!("{path} job {id} maps a platform to a wrong runner"));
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

    fn host_drift(workflows: &[(String, String)], actionlint: &str) -> Vec<String> {
        let mut problems: Vec<String> = workflows
            .iter()
            .flat_map(|(path, text)| host_copies(path, text))
            .collect();
        let labels: Vec<&str> = actionlint
            .lines()
            .filter_map(|line| line.trim().strip_prefix("- "))
            .collect();
        if !hosts().iter().all(|&(_, runner)| labels.contains(&runner)) {
            problems.push(format!("{ACTIONLINT_CONFIG} labels miss a runner"));
        }
        problems
    }

    fn workflow_texts() -> Vec<(String, String)> {
        workflow_files()
            .into_iter()
            .map(|path| {
                let text = read_runfiles(&path);
                (path, text)
            })
            .collect()
    }

    #[test]
    fn workflows_match_the_host_table() {
        assert_eq!(
            host_drift(&workflow_texts(), &read_runfiles(ACTIONLINT_CONFIG)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn host_drift_catches_a_changed_copy() {
        let workflows = workflow_texts();
        let actionlint = read_runfiles(ACTIONLINT_CONFIG);
        let edited = |from: &str, to: &str| {
            let files: Vec<(String, String)> = workflows
                .iter()
                .map(|(path, text)| (path.clone(), text.replacen(from, to, 1)))
                .collect();
            host_drift(&files, &actionlint)
        };
        let names: Vec<&str> = hosts().iter().map(|&(name, _)| name).collect();
        let every_host = format!(r#"'["{}"]'"#, names.join(r#"",""#));
        let axis = format!("platform: ${{{{ fromJSON({every_host}) }}}}");
        let fanned_out = [
            (".github/workflows/ci.yml", "windows-without-symlinks"),
            (".github/workflows/prebuilt-rebuild.yml", "prebuilt"),
            (".github/workflows/release-cells.yml", "cell"),
            (".github/workflows/release-consumer.yml", "consumer"),
            (".github/workflows/release-tools.yml", "haskell"),
            (".github/workflows/tested-merge-round.yml", "check"),
        ];
        let jobs = |problem: &str| -> Vec<String> {
            fanned_out
                .iter()
                .map(|&(path, job)| format!("{path} job {job} {problem}"))
                .collect()
        };
        assert_eq!(
            edited(&axis, "platform: [linux_x86_64, macos_arm64]"),
            jobs("lists its platforms")
        );
        assert_eq!(
            edited(&axis, r#"platform: ${{ fromJSON('["linux_x86_64"]') }}"#),
            jobs("lists platforms but not every host")
        );
        assert_eq!(
            edited(
                &format!("needs.preflight.outputs.platforms || {every_host}"),
                r#"needs.preflight.outputs.platforms || '["linux_x86_64"]'"#
            ),
            [".github/workflows/prebuilt.yml job build lists platforms but not every host"]
        );
        let mut mapped = jobs("maps a platform to a wrong runner");
        mapped.extend(
            [
                ".github/workflows/evidence.yml job evidence",
                ".github/workflows/prebuilt.yml job build",
                ".github/workflows/reusable-consumer.yml job checks",
                ".github/workflows/reusable-release.yml job dry-run",
            ]
            .map(|job| format!("{job} maps a platform to a wrong runner")),
        );
        mapped.sort_unstable();
        assert_eq!(
            edited("'macos_arm64' && 'macos-15'", "'macos_arm64' && 'x'"),
            mapped
        );
        assert_eq!(
            edited(
                &format!("PLATFORMS: {every_host}"),
                r#"PLATFORMS: '["linux_x86_64"]'"#
            ),
            [".github/workflows/release.yml env PLATFORMS does not list every host"]
        );
        assert_eq!(
            edited(
                "platform: ${{ fromJSON(needs.validate.outputs.platforms) }}",
                "platform: ${{ fromJSON(needs.validate.outputs.platforms) }}\n        include:\n          - platform: linux_x86_64\n            runner: ubuntu-latest",
            ),
            [format!(
                "{CONSUMER_WORKFLOW} job checks copies runner labels"
            )]
        );
        assert_eq!(
            host_drift(&workflows, &actionlint.replace("macos-15-intel", "x")),
            [format!("{ACTIONLINT_CONFIG} labels miss a runner")]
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
        let cases = [
            ("[]", "is an empty array"),
            ("{}", "is a JSON object, not an array"),
            (
                "//pkg:npm",
                "is not a JSON array: unexpected character at position 0",
            ),
            ("[1]", "holds a JSON number, not a label string"),
            (
                r#"["pkg:npm"]"#,
                "holds 'pkg:npm', which is not a Bazel label like //pkg:name",
            ),
            (
                r#"["//pkg"]"#,
                "holds '//pkg', which is not a Bazel label like //pkg:name",
            ),
            (
                r#"["//pkg:a b"]"#,
                "holds '//pkg:a b', which is not a Bazel label like //pkg:name",
            ),
            ("null", "is a JSON null, not an array"),
            ("true", "is a JSON boolean, not an array"),
            ("[false]", "holds a JSON boolean, not a label string"),
            ("[[1]]", "holds a JSON array, not a label string"),
            (
                "[",
                "is not a JSON array: unexpected end of input at position 1",
            ),
            ("[] 1", "is not a JSON array: extra data at position 3"),
            ("nil", "is not a JSON array: unexpected value at position 0"),
            ("[-]", "is not a JSON array: invalid number at position 2"),
            (
                r#"{"a" 1}"#,
                "is not a JSON array: expected ':' at position 5",
            ),
            (
                r#"{"a":1 2}"#,
                "is not a JSON array: expected ',' or '}' at position 7",
            ),
            (
                r#"["a"#,
                "is not a JSON array: unterminated string at position 3",
            ),
            (
                r#"["\"#,
                "is not a JSON array: unterminated string at position 3",
            ),
            (
                r#"["\x"]"#,
                "is not a JSON array: invalid escape at position 4",
            ),
            (
                r#"["\u12"]"#,
                "is not a JSON array: invalid unicode escape at position 4",
            ),
            (
                r#"["\b\f\n\r\t\"\/\u00e9\ud800"]"#,
                "holds '\u{8}\u{c}\n\r\t\"/\u{e9}\u{fffd}', which is not a Bazel label like //pkg:name",
            ),
        ];
        let errors: Vec<String> = cases
            .iter()
            .map(|&(text, _)| validate_deployables(text).unwrap_err())
            .chain([validate_deployables(r#"["//pkg:a","//pkg:a"]"#).unwrap_err()])
            .collect();
        let expected: Vec<String> = cases
            .iter()
            .map(|&(_, problem)| {
                format!(
                    r#"DX_DEPLOYABLES {problem}. Pass a JSON array of labels such as ["//pkg:npm"], or leave it empty to publish every deployment tagged release."#
                )
            })
            .chain(["DX_DEPLOYABLES lists '//pkg:a' twice. List every deployable once.".to_owned()])
            .collect();
        assert_eq!(errors, expected);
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
        let scratch = dx_test_scratch::tempdir("consumer_step_flags");
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("bazel");
        dx_testing::shell_script(&fake, "printf '%s\\n' \"$@\" >> \"$DX_FAKE_LOG\"\n");
        dx_testing::shell_script(&bin.join("gh"), "exit 0\n");
        let log = scratch.path().join("log");
        let code = ci_workflow::step_code(step).join("\n");
        let done = Command::new("bash")
            .arg("-c")
            .arg(&code)
            .current_dir(scratch.path())
            .env("PATH", dx_testing::path_with_system_tools(&bin))
            .env("BAZEL_CONFIG", bazel_config)
            .env("BB_ARGS", "--bazelrc=cache.rc")
            .env("DX_FAKE_LOG", &log)
            .env("DX_JOBS", scratch.path().join("jobs.json"))
            .run_output()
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
        let dx_ci = &jobs
            .iter()
            .find(|&entry| {
                let id = &entry.0;
                id == "dx-ci"
            })
            .unwrap()
            .1;
        let aggregate_step = step_named(dx_ci, AGGREGATE_STEP).expect("dx-ci runs the helper");
        for (job, step) in [("validate", validate_step), ("dx-ci", aggregate_step)] {
            let flags = bazel_args_of(job, step, config);
            assert!(flags.contains("--lockfile_mode=error"), "{job}: {flags}");
            assert!(!flags.contains("--config="), "{job}: {flags}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_checks_step_runs_the_tests_once_under_coverage() {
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
                    "{}|{}|{}",
                    check.id,
                    check.args.join(" "),
                    check.reports.join(" ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let scratch = dx_test_scratch::tempdir("consumer_checks_step");
        let root = scratch.path();
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        dx_testing::shell_script(
            &bin.join("bazel"),
            &format!(
                "case \"$1\" in\n  cquery) echo bin/dx ;;\n  info) echo {} ;;\nesac\n",
                root.display()
            ),
        );
        dx_testing::shell_script(
            &root.join("bin/dx"),
            "printf '%s\\n' \"$*\" >> \"$DX_FAKE_LOG\"\n",
        );
        let log = root.join("log");
        let done = Command::new("bash")
            .arg("-c")
            .arg(&code)
            .current_dir(root)
            .env("PATH", dx_testing::path_with_system_tools(&bin))
            .env("BAZEL_CONFIG", "")
            .env("BB_ARGS", "")
            .env("RUNNER_TEMP", root)
            .env("GITHUB_STEP_SUMMARY", root.join("summary"))
            .env("DX_CHECK_LINES", &lines)
            .env("DX_FAKE_LOG", &log)
            .run_output()
            .expect("run bash");
        assert!(done.status.success(), "{done:?}");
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
        assert_eq!(verbs("test"), 0, "{calls}");
        assert_eq!(verbs("build"), 0, "{calls}");
        assert_eq!(verbs("coverage"), 0, "{calls}");
        assert_eq!(covered.len(), 1, "{calls}");
        assert!(covered[0].starts_with("check "), "{calls}");
        assert!(covered[0].contains("//..."), "{calls}");
    }

    #[cfg(unix)]
    #[test]
    fn the_security_audit_runs_dx_license_without_bazel_options() {
        let jobs = consumer_jobs();
        let audit = &jobs
            .iter()
            .find(|entry| entry.0 == "security-audit")
            .unwrap()
            .1;
        let step = step_named(audit, "Look for licenses that are not allowed")
            .expect("security-audit checks the licenses");
        let words = bazel_args_of("security-audit", step, "--config=ci");
        let (bazel, dx) = words
            .split_once("\n--\n")
            .expect("bazel run passes dx words");
        assert!(bazel.contains("--config=ci"), "{words}");
        assert_eq!(dx, "license\n//...\n");
    }

    const NEEDS_CANCELLED_CHECKS: &str = r#"{"validate":{"result":"success","outputs":{"platforms":"[\"linux_x86_64\",\"macos_arm64\"]"}},"checks":{"result":"cancelled","outputs":{}},"security-audit":{"result":"success","outputs":{}}}"#;

    #[test]
    fn fuzz_time_is_a_duration_above_zero() {
        use input_validation::validate_fuzz_time;
        for text in ["", "90", "90s", "5m", "1h"] {
            validate_fuzz_time(text).unwrap_or_else(|error| panic!("{text}: {error}"));
        }
        for text in ["0s", "s", "1d", "-1s", "1234567s"] {
            assert!(validate_fuzz_time(text).is_err(), "{text} is accepted");
        }
    }

    const PLATFORMS: &str = r#"["linux_x86_64","macos_arm64"]"#;

    fn job_record(id: u64, name: &str, conclusion: &str, started: bool) -> String {
        let (steps, runner) = if started {
            (
                r#"[{"name":"Set up job","status":"completed","conclusion":"success","number":1}]"#,
                r#""GitHub Actions 7""#,
            )
        } else {
            ("[]", "null")
        };
        format!(
            r#"{{"id":{id},"name":"{name}","status":"completed","conclusion":"{conclusion}","check_run_url":"https://api.github.com/repos/o/r/check-runs/{id}","runner_name":{runner},"labels":["ubuntu-latest"],"steps":{steps}}}"#
        )
    }

    fn jobs_of_run(macos_checks: &str, macos_started: bool) -> String {
        [
            job_record(40, "dx / validate (inputs)", "success", true),
            job_record(41, "dx / checks (linux_x86_64)", "success", true),
            job_record(42, "dx / checks (macos_arm64)", macos_checks, macos_started),
            job_record(43, "dx / security-audit (linux_x86_64)", "success", true),
            job_record(44, "dx / security-audit (macos_arm64)", "success", true),
            job_record(45, "other / checks (macos_arm64)", "failure", true),
            job_record(46, "other / dx-ci (aggregate)", "", true)
                .replace(r#""conclusion":"""#, r#""conclusion":null"#),
            job_record(47, "dx / dx-ci (aggregate)", "", true)
                .replace(r#""conclusion":"""#, r#""conclusion":null"#),
        ]
        .join("\n")
    }

    fn run_with<'run>(jobs: &'run str, needs: &'run str, superseded_passes: bool) -> Run<'run> {
        Run {
            check_run_id: "47",
            jobs,
            needs,
            platforms: PLATFORMS,
            superseded_passes,
        }
    }

    #[test]
    fn a_default_branch_push_passes_a_host_superseded_before_it_started() {
        let jobs = jobs_of_run("cancelled", false);
        let notices = aggregate(&run_with(&jobs, NEEDS_CANCELLED_CHECKS, true)).expect("passes");
        assert_eq!(
            notices,
            [
                "dx / checks (macos_arm64) was superseded before it started: a newer push to the default branch checks macos_arm64"
            ]
        );
    }

    #[test]
    fn other_events_fail_a_superseded_host_as_before() {
        let jobs = jobs_of_run("cancelled", false);
        let errors = aggregate(&run_with(&jobs, NEEDS_CANCELLED_CHECKS, false)).unwrap_err();
        assert_eq!(errors, ["checks ended cancelled"]);
    }

    #[test]
    fn a_host_that_started_and_did_not_succeed_fails_a_default_branch_push() {
        for conclusion in ["cancelled", "failure"] {
            let jobs = jobs_of_run(conclusion, true);
            let errors = aggregate(&run_with(&jobs, NEEDS_CANCELLED_CHECKS, true)).unwrap_err();
            assert_eq!(
                errors,
                [format!(
                    "dx / checks (macos_arm64) ended {conclusion} after it started"
                )]
            );
        }
    }

    #[test]
    fn a_host_that_failed_before_it_started_fails_a_default_branch_push() {
        let jobs = jobs_of_run("failure", false);
        let errors = aggregate(&run_with(&jobs, NEEDS_CANCELLED_CHECKS, true)).unwrap_err();
        assert_eq!(errors, ["dx / checks (macos_arm64) ended failure"]);
    }

    #[test]
    fn needs_must_map_each_job_to_its_result() {
        let jobs = jobs_of_run("success", true);
        for (needs, says) in [
            ("[]", "DX_NEEDS is a JSON array, not an object"),
            (r#"{"checks":1}"#, "checks ended missing"),
        ] {
            let errors = aggregate(&run_with(&jobs, needs, true)).unwrap_err();
            assert_eq!(errors, [says]);
        }
    }

    #[test]
    fn a_failed_or_skipped_job_fails_a_default_branch_push() {
        let jobs = jobs_of_run("success", true);
        for (result, job) in [
            ("failure", "checks"),
            ("skipped", "checks"),
            ("failure", "security-audit"),
        ] {
            let needs =
                format!(r#"{{"validate":{{"result":"success"}},"{job}":{{"result":"{result}"}}}}"#);
            let errors = aggregate(&run_with(&jobs, &needs, true)).unwrap_err();
            assert_eq!(errors, [format!("{job} ended {result}")]);
        }
    }

    #[test]
    fn coverage_skipped_behind_superseded_checks_passes_a_default_branch_push() {
        let jobs = jobs_of_run("cancelled", false);
        let needs = NEEDS_CANCELLED_CHECKS.replace(
            r#""security-audit""#,
            r#""coverage":{"result":"skipped"},"security-audit""#,
        );
        assert_eq!(
            aggregate(&run_with(&jobs, &needs, true))
                .expect("passes")
                .len(),
            1
        );
        let errors = aggregate(&run_with(&jobs, &needs, false)).unwrap_err();
        assert_eq!(errors, ["checks ended cancelled", "coverage ended skipped"]);
    }

    #[test]
    fn a_failed_or_skipped_coverage_job_fails_behind_successful_checks() {
        let jobs = jobs_of_run("success", true);
        for result in ["failure", "skipped"] {
            let needs = format!(
                r#"{{"checks":{{"result":"success"}},"coverage":{{"result":"{result}"}}}}"#
            );
            let errors = aggregate(&run_with(&jobs, &needs, true)).unwrap_err();
            assert_eq!(errors, [format!("coverage ended {result}")]);
        }
    }

    #[test]
    fn a_superseded_host_needs_its_own_job_and_every_leg_in_the_run() {
        let jobs = jobs_of_run("cancelled", false);
        let unknown = Run {
            check_run_id: "99",
            ..run_with(&jobs, NEEDS_CANCELLED_CHECKS, true)
        };
        assert_eq!(
            aggregate(&unknown).unwrap_err(),
            [
                r#"DX_JOBS holds no dx-ci (aggregate) job with check run "99", so the host jobs of this call are unknown"#
            ]
        );
        let missing: String = jobs
            .lines()
            .filter(|line| !line.contains("dx / checks (linux_x86_64)"))
            .collect::<Vec<_>>()
            .join("\n");
        let unlisted = aggregate(&run_with(&missing, NEEDS_CANCELLED_CHECKS, true)).unwrap_err();
        assert_eq!(
            unlisted,
            ["dx / checks (linux_x86_64) is not among the jobs of this run"]
        );
    }

    #[test]
    fn aggregate_mode_exits_by_the_decision() {
        let scratch = dx_test_scratch::tempdir("input-validation-aggregate");
        let jobs = scratch.path().join("jobs.json");
        fs::write(&jobs, jobs_of_run("cancelled", false)).unwrap();
        let run = |superseded_passes: &str| {
            Command::new(binary())
                .arg("aggregate")
                .env("DX_NEEDS", NEEDS_CANCELLED_CHECKS)
                .env("DX_PLATFORMS", PLATFORMS)
                .env("DX_CHECK_RUN_ID", "47")
                .env("DX_JOBS", &jobs)
                .env("DX_SUPERSEDED_PASSES", superseded_passes)
                .run_output()
                .expect("run input_validation_bin")
        };
        let passed = run("true");
        dx_testing::assert_success(&passed);
        assert_eq!(
            String::from_utf8_lossy(&passed.stdout),
            "::notice title=dx-ci::dx / checks (macos_arm64) was superseded before it started: a newer push to the default branch checks macos_arm64\n"
        );
        let failed = run("false");
        assert!(!failed.status.success(), "{failed:?}");
        assert_eq!(
            String::from_utf8_lossy(&failed.stderr),
            "dx-ci: checks ended cancelled\n"
        );
    }
}
