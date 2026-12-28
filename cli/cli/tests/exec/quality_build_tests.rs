use super::quality_platforms_tests::platform_options;
use super::test_support::*;

fn clean_harness(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    harness.write_source("src/a.sh", "true\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness
}

#[test]
fn a_label_scope_survives_a_broken_unrelated_package_only_as_a_partial_result() {
    for (code, survives) in [(3i32, true), (2i32, false)] {
        let mut harness = Harness::new(&format!("broken-unrelated-{code}"));
        harness.write_source("app/BUILD.bazel", "");
        harness.write_source("app/x.py", "x = 1\n");
        harness.write_source("broken/BUILD.bazel", "nope(\n");
        drop(
            harness
                .results
                .insert("//app:x".to_owned(), harness.valid_result(vec![], vec![])),
        );
        harness.query.stand_sources(code, &["//app:x.py"]);
        let (exit, out, err) = harness.run(&["lint", "//app:x", "--output=text"]);
        assert_eq!(exit == 0i32, survives, "{code}: {out}{err}");
        let expressions = harness.query.expressions.borrow();
        assert!(
            expressions
                .iter()
                .all(|expression| expression.starts_with("set(") && !expression.contains("//...")),
            "{expressions:?}"
        );
    }
}

#[test]
fn each_quality_command_runs_one_build_over_its_own_checks() {
    for command in CHECK_KINDS {
        let harness = clean_harness(&format!("one-build-{command}"));
        let (code, out, err) = harness.run(&[command, "--output=text"]);
        assert_eq!(code, 0i32, "{command}: {out}{err}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), 1, "{command}: {builds:?}");
        let checks: Vec<String> = build_labels(&builds[0])
            .into_iter()
            .filter(|label| check_kind(label).is_some())
            .collect();
        assert_eq!(checks, [format!("//test:corpus.{command}")], "{builds:?}");
    }
}

#[test]
fn a_repeated_command_runs_the_same_single_build() {
    let harness = clean_harness("one-build-repeated");
    assert_eq!(harness.run(&["lint", "--output=text"]).0, 0i32);
    assert_eq!(harness.run(&["lint", "--output=text"]).0, 0i32);
    let builds = harness.build_argv.borrow();
    assert_eq!(builds.len(), 2, "{builds:?}");
    assert_eq!(build_labels(&builds[0]), build_labels(&builds[1]));
}

#[test]
fn unsafe_reaches_the_build_argv_and_the_started_event() {
    const GROUPS: &str = "--output_groups=dx_results_unsafe,dx_skips";
    let harness = clean_harness("build-unsafe");
    let (code, out, _) = harness.run(&["lint", "--apply", "--unsafe", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let started: serde_json::Value =
        serde_json::from_str(out.lines().next().expect("started line")).expect("json");
    assert_eq!(started["event"], "command_started");
    assert_eq!(started["unsafe_fixes"], true);
    assert!(
        harness.build_argv.borrow()[0]
            .iter()
            .any(|arg| arg == GROUPS)
    );

    let harness_3 = clean_harness("build-safe");
    let (code_2, out_3, _) = harness_3.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code_2, 0i32, "{out_3}");
    let started_3: serde_json::Value =
        serde_json::from_str(out_3.lines().next().expect("started line")).expect("json");
    assert_eq!(started_3.get("unsafe_fixes"), None, "{started_3}");
    assert!(
        !harness_3.build_argv.borrow()[0]
            .iter()
            .any(|arg| arg == GROUPS)
    );
}

fn unsafe_notices(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|line| line.starts_with("--unsafe"))
        .collect()
}

#[test]
fn unsafe_apply_prints_one_text_notice() {
    let harness = Harness::umbrella_findings("unsafe-notice");
    let (code, out, _) = harness.run(&["lint", "--apply", "--unsafe", "--output=text"]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(
        unsafe_notices(&out),
        ["--unsafe: fixes the tools mark unsafe were included; review them."],
        "{out}"
    );
    let harness_2 = Harness::umbrella_findings("safe-no-notice");
    let (_, out_2, _) = harness_2.run(&["lint", "--apply", "--output=text"]);
    assert_eq!(unsafe_notices(&out_2), Vec::<&str>::new(), "{out_2}");
}

fn dirty_build_output(name: &str) -> Harness {
    let harness = Harness::umbrella_clean(name);
    dx_test_git::init_main(&harness.workspace, &harness.workspace);
    harness.write_source("cli/target/debug/dx", "binary");
    harness
}

#[test]
fn lint_and_check_say_that_committed_changes_were_not_checked() {
    for command in ["lint", "check"] {
        let harness = Harness::umbrella_clean(&format!("{command}-no-merge-base"));
        dx_test_git::init_main(&harness.workspace, &harness.workspace);
        harness.write_source("tracked.txt", "kept\n");
        for args in [
            &["add", "tracked.txt"][..],
            &["commit", "-q", "-m", "init"],
        ] {
            drop(dx_test_git::git_ok(
                &harness.workspace,
                &harness.workspace,
                args,
            ));
        }
        let (_, out, err) = harness.run(&[command, "--output=json"]);
        let events = json_events(&out);
        let notice = events
            .iter()
            .find(|event| event["code"] == "files_unchecked")
            .unwrap_or_else(|| panic!("{command}: {out}{err}"));
        assert_eq!(
            notice["message"],
            "build-output check: no default branch or merge base found; checked the working tree only"
        );
        assert_eq!(events[0]["event"], "command_started", "{out}");
    }
}

#[test]
fn lint_check_rejects_build_output_without_launching_bazel() {
    let harness = dirty_build_output("lint-build-output");
    let (code, out, err) = harness.run(&["lint", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "build_output_in_change",
            "build output in change: cli/target/debug/dx: build output under cli/target/",
        )],
        "{err}"
    );
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn lint_json_names_build_output_in_change() {
    let harness = dirty_build_output("lint-json-build-output");
    let (code, out, err) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        json_events(&out)
            .iter()
            .any(|event| event["code"] == "build_output_in_change"),
        "{out}"
    );
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn lint_apply_is_not_refused_for_build_output() {
    let harness = dirty_build_output("lint-apply-build-output");
    let (_, out, err) = harness.run(&["lint", "--apply", "--output=json"]);
    assert!(
        !event_codes(&json_events(&out)).contains(&"build_output_in_change"),
        "{out}{err}"
    );
}

fn checks_harness(name: &str) -> Harness {
    let mut harness = clean_harness(name);
    *harness.query.rules.borrow_mut() = check_target_rules(&["lint"]);
    let result = harness.valid_result(vec![Harness::diagnostic("unused", false)], vec![]);
    drop(harness.results.insert("//p:x.lint".to_owned(), result));
    harness
}

#[test]
fn check_targets_are_built_and_reported_under_their_owner() {
    for (name, hosts) in [
        ("check-targets", &[][..]),
        ("check-targets-hosts", &["windows_x86_64", "linux_arm64"]),
    ] {
        let harness = checks_harness(name);
        let flag = format!("--hosts={}", hosts.join(","));
        let mut words = vec!["lint", "--output=json"];
        if !hosts.is_empty() {
            words.push(&flag);
        }
        let (_, out, err) = harness.run(&words);
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), hosts.len().max(1), "{builds:?}");
        for (build, host) in builds.iter().zip(hosts) {
            let platforms = platform_options(build);
            assert!(
                matches!(platforms.as_slice(), [only] if only.ends_with(host)),
                "{host}: {build:?}"
            );
        }
        for build in builds.iter() {
            assert!(build.contains(&"//p:x.lint".to_owned()), "{build:?}");
            assert!(!build.contains(&"//p:hand.lint".to_owned()), "{build:?}");
        }
        assert!(!out.contains("//p:x.lint"), "{out}{err}");
        let events = json_events(&out);
        let findings = events_of_kind(&events, "diagnostic");
        assert_eq!(findings.len(), 1, "{out}{err}");
        assert!(findings[0].to_string().contains("//p:x"), "{out}");
        let left_out: Vec<&serde_json::Value> = events
            .iter()
            .filter(|event| event["code"] == "targets_skipped")
            .map(|event| &event["labels"])
            .collect();
        assert_eq!(
            left_out,
            [
                &serde_json::json!(["//p:hand"]),
                &serde_json::json!(["//p:quiet"])
            ],
            "{name}"
        );
    }
}

#[test]
fn a_target_with_sources_that_no_check_covers_is_noted() {
    let harness = checks_harness("check-targets-bare");
    harness.write_source("p/BUILD.bazel", "");
    harness.write_source("p/a.yaml", "a: 1\n");
    let bare = serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": "//p:bare",
            "ruleClass": "_config",
            "ruleClassKey": "//deploy/private:config.bzl%_config",
            "attribute": [{"name": "srcs", "stringListValue": ["//p:a.yaml"]}],
        },
    });
    harness
        .query
        .rules
        .borrow_mut()
        .extend(format!("\n{bare}").into_bytes());
    let plain = checks_harness("check-targets-covered");
    let (expected, _, _) = plain.run(&["lint", "--output=json"]);
    let (code, out, err) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, expected, "{out}{err}");
    let events = json_events(&out);
    let noted: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| {
            event["code"] == "targets_skipped" && event["labels"] == serde_json::json!(["//p:bare"])
        })
        .collect();
    assert_eq!(noted.len(), 1, "{out}{err}");
    assert_eq!(noted[0]["severity"], "info", "{out}");
}

#[test]
fn a_named_target_that_no_check_covers_is_noted_in_text_and_json() {
    let rule = |name: &str, class: &str, attribute: serde_json::Value, inputs: &[&str]| {
        serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": name,
                "ruleClass": class,
                "attribute": attribute,
                "ruleInput": inputs,
            },
        })
        .to_string()
    };
    let hand = rule(
        "//p:by_hand",
        "py_library",
        serde_json::json!([
            {"name": "srcs", "type": "LABEL_LIST", "stringListValue": ["//p:a.py"]},
            {"name": "tags", "type": "STRING_LIST", "stringListValue": ["manual"]},
        ]),
        &["//p:a.py"],
    );
    let alias = rule(
        "//p:alias",
        "alias",
        serde_json::json!([{"name": "actual", "type": "LABEL", "stringValue": "//p:by_hand"}]),
        &["//p:by_hand"],
    );
    let suite = rule(
        "//p:suite",
        "test_suite",
        serde_json::json!([{"name": "tests", "type": "LABEL_LIST", "stringListValue": ["//p:by_hand", "//p:x"]}]),
        &["//p:by_hand", "//p:x"],
    );
    for (scope, is_checked) in [
        ("//p:by_hand", false),
        ("//p:alias", false),
        ("//p:suite", true),
        ("p/a.py", false),
    ] {
        for output in ["json", "text"] {
            let harness = checks_harness("check-targets-named");
            harness.write_source("p/BUILD.bazel", "");
            harness.write_source("p/a.py", "a = 1\n");
            harness
                .query
                .rules
                .borrow_mut()
                .extend(format!("\n{hand}\n{alias}\n{suite}").into_bytes());
            harness.query.stand_sources(0, &["//p:a.py"]);
            if scope == "p/a.py" {
                harness.query.script_graph(&[graph_rule(
                    "//p:by_hand",
                    &["//p:a.py"],
                    &["manual"],
                )]);
            }
            let flag = format!("--output={output}");
            let (_, out, err) = harness.run(&["lint", &flag, scope]);
            let is_noted = if output == "json" {
                json_events(&out).iter().any(|event| {
                    event["code"] == "targets_skipped"
                        && event["labels"] == serde_json::json!(["//p:by_hand"])
                })
            } else {
                err.contains("did not check targets") && err.contains("//p:by_hand")
            };
            assert!(is_noted, "{scope} {output}: {out}{err}");
            let has_built = harness
                .build_argv
                .borrow()
                .iter()
                .any(|build| build.contains(&"//p:x.lint".to_owned()));
            assert_eq!(has_built, is_checked, "{scope} {output}: {out}{err}");
        }
    }
}

#[test]
fn a_named_target_without_any_check_is_noted_and_passes() {
    let rule = |name: &str, tags: &[&str]| {
        serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": name,
                "ruleClass": "genrule",
                "attribute": [{"name": "tags", "type": "STRING_LIST", "stringListValue": tags}],
            },
        })
        .to_string()
    };
    let rules = [rule("//p:made", &[]), rule("//p:calm", &["no-lint"])].join("\n");
    let made = &["//p:made"][..];
    for (command, scopes, noted) in [
        ("lint", &["//p:made"][..], made),
        ("lint", &["//p:made", "//p:x"], made),
        ("lint", &["//p:calm"], &[][..]),
        ("format", &["//p:calm"], &["//p:calm"]),
        ("lint", &["//p:x"], &[]),
        ("lint", &["//p/..."], &[]),
    ] {
        for output in ["json", "text"] {
            let mut harness = checks_harness("check-targets-none");
            let clean = harness.valid_result(vec![], vec![]);
            drop(harness.results.insert("//p:x.lint".to_owned(), clean));
            harness.write_source("p/BUILD.bazel", "");
            harness
                .query
                .rules
                .borrow_mut()
                .extend(format!("\n{rules}").into_bytes());
            harness.query.stand_sources(0, &[]);
            let flag = format!("--output={output}");
            let (code, out, err) = harness.run(&[&[command, flag.as_str()], scopes].concat());
            assert_eq!(code, 0i32, "{command} {scopes:?} {output}: {out}{err}");
            let message = format!(
                "did not check targets without a {command} check: {}",
                noted.join(" ")
            );
            let is_noted = if output == "json" {
                json_events(&out).iter().any(|event| {
                    event["code"] == "targets_skipped"
                        && event["message"] == message
                        && event["labels"] == serde_json::json!(noted)
                })
            } else {
                err.lines()
                    .any(|line| line == format!("dx: note: {message}"))
            };
            assert_eq!(
                is_noted,
                !noted.is_empty(),
                "{command} {scopes:?} {output}: {out}{err}"
            );
            let is_any_noted = format!("{out}{err}").contains("did not check targets without a");
            assert_eq!(
                is_any_noted, is_noted,
                "{command} {scopes:?} {output}: {out}{err}"
            );
        }
    }
}

#[test]
fn a_tagged_target_without_a_check_fails_before_the_build() {
    let harness = checks_harness("check-targets-missing");
    let (code, out, err) = harness.run(&["format", "--output=text"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(
        err.contains("//p:hand is tagged dx-has-checks but has no format check; remove the tag"),
        "{out}{err}"
    );
    assert_eq!(harness.build_argv.borrow().len(), 0);
}

#[test]
fn a_check_that_the_build_filter_leaves_out_is_named() {
    let mut harness = checks_harness("check-targets-filtered");
    harness.raw_bep = Some(vec![
        serde_json::json!({
            "id": {"pattern": {"pattern": ["//..."]}},
            "children": [{"targetConfigured": {"label": "//p:x"}}],
            "expanded": {},
        })
        .to_string(),
        serde_json::json!({
            "id": {"targetConfigured": {"label": "//p:x"}},
            "children": [{"targetCompleted": {"label": "//p:x"}}],
            "configured": {"targetKind": "rust_library rule"},
        })
        .to_string(),
        serde_json::json!({
            "id": {"targetCompleted": {"label": "//p:x"}},
            "completed": {"success": true},
        })
        .to_string(),
    ]);
    let words = ["lint", "--output=text", "--", "--build_tag_filters=-manual"];
    let (code, out, err) = harness.run(&words);
    assert_eq!(code, 0i32, "{out}{err}");
    let builds = harness.build_argv.borrow();
    let filters: Vec<&String> = builds[0]
        .iter()
        .filter(|arg| arg.starts_with("--build_tag_filters="))
        .collect();
    assert_eq!(filters, ["--build_tag_filters=-manual"]);
    assert!(
        err.contains("did not check targets whose lint check a Bazel filter left out: //p:x;"),
        "{err}"
    );
}
