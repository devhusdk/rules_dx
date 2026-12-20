use super::junit_types::{JunitCase, JunitMessage};

fn junit_display_name(case: &JunitCase, show_run: bool, show_configuration: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if show_run {
        parts.push(format!("run={}", case.run));
    }
    if show_configuration {
        parts.push(format!(
            "config={}",
            case.configuration.as_deref().unwrap_or_default()
        ));
    }
    if case.shard != 0 || case.attempt != 0 {
        parts.push(format!("shard={},attempt={}", case.shard, case.attempt));
    }
    if parts.is_empty() {
        case.name.clone()
    } else {
        format!("{} [{}]", case.name, parts.join(","))
    }
}

fn junit_duration(time: f64) -> core::time::Duration {
    if time.is_finite() && time >= 0.0 {
        core::time::Duration::try_from_secs_f64(time).unwrap_or(core::time::Duration::ZERO)
    } else {
        core::time::Duration::ZERO
    }
}

const fn done<T>(_builder: &mut T) {}

fn junit_status(case: &JunitCase) -> quick_junit::TestCaseStatus {
    if let Some(failure) = case.failure.as_ref() {
        let mut status =
            quick_junit::TestCaseStatus::non_success(quick_junit::NonSuccessKind::Failure);
        if let Some(note) = failure.message.as_ref() {
            done(status.set_message(note.as_str()));
        }
        if !failure.text.is_empty() {
            done(status.set_description(failure.text.as_str()));
        }
        status
    } else if let Some(error) = case.error.as_ref() {
        let mut status =
            quick_junit::TestCaseStatus::non_success(quick_junit::NonSuccessKind::Error);
        if let Some(note) = error.message.as_ref() {
            done(status.set_message(note.as_str()));
        }
        if !error.text.is_empty() {
            done(status.set_description(error.text.as_str()));
        }
        status
    } else if let Some(skipped) = case.skipped.as_ref() {
        let mut status = quick_junit::TestCaseStatus::skipped();
        if let Some(note) = skipped.message.as_ref() {
            done(status.set_message(note.as_str()));
        }
        if !skipped.text.is_empty() {
            done(status.set_description(skipped.text.as_str()));
        }
        status
    } else {
        quick_junit::TestCaseStatus::success()
    }
}

#[inline]
pub fn render_junit(suites: &[(String, Vec<JunitCase>)]) -> Result<String, super::ReportError> {
    let mut ordered: Vec<(String, Vec<JunitCase>)> = suites.to_vec();
    for entry in &mut ordered {
        let cases = &mut entry.1;
        cases.sort_by(|left, right| {
            left.name
                .as_bytes()
                .cmp(right.name.as_bytes())
                .then(left.configuration.cmp(&right.configuration))
                .then(left.run.cmp(&right.run))
                .then(left.shard.cmp(&right.shard))
                .then(left.attempt.cmp(&right.attempt))
        });
    }
    ordered.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));

    let mut report = quick_junit::Report::new("dx");
    let mut total_time = core::time::Duration::ZERO;
    for entry in &ordered {
        let (label, cases) = (&entry.0, &entry.1);
        let mut suite = quick_junit::TestSuite::new(label.as_str());
        let mut suite_time = core::time::Duration::ZERO;
        let first = cases.first();
        let show_run = first.is_some_and(|first| cases.iter().any(|case| case.run != first.run));
        let show_configuration = first.is_some_and(|first| {
            cases
                .iter()
                .any(|case| case.configuration != first.configuration)
        });
        for case in cases {
            let display = junit_display_name(case, show_run, show_configuration);
            let mut test_case = quick_junit::TestCase::new(display, junit_status(case));
            if let Some(ref classname) = case.classname {
                done(test_case.set_classname(classname.as_str()));
            }
            let duration = junit_duration(case.time);
            done(test_case.set_time(duration));
            suite_time = suite_time.saturating_add(duration);
            if let Some(ref out) = case.system_out {
                done(test_case.set_system_out(out.as_str()));
            }
            if let Some(ref err_text) = case.system_err {
                done(test_case.set_system_err(err_text.as_str()));
            }
            done(suite.add_test_case(test_case));
        }
        done(suite.set_time(suite_time));
        total_time = total_time.saturating_add(suite_time);
        done(report.add_test_suite(suite));
    }
    done(report.set_time(total_time));
    report
        .to_string()
        .map_err(|err| super::ReportError::JunitRender {
            detail: err.to_string(),
        })
}

#[must_use]
#[inline]
pub fn junit_infrastructure_case(detail: &str) -> (String, Vec<JunitCase>) {
    (
        "dx.infrastructure".to_owned(),
        vec![JunitCase {
            attempt: 0,
            classname: Some("dx.infrastructure".to_owned()),
            configuration: None,
            error: Some(JunitMessage {
                message: Some("incomplete_results".to_owned()),
                text: detail.to_owned(),
            }),
            failure: None,
            file: None,
            line: None,
            name: "incomplete_results".to_owned(),
            run: 0,
            shard: 0,
            skipped: None,
            system_err: None,
            system_out: None,
            time: 0.0,
        }],
    )
}

#[cfg(test)]
mod tests {
    use super::super::junit_parse::parse_test_xml;
    use super::*;

    fn junit_case(name: &str) -> JunitCase {
        JunitCase {
            attempt: 0,
            classname: None,
            configuration: None,
            error: None,
            failure: None,
            file: None,
            line: None,
            name: name.to_owned(),
            run: 0,
            shard: 0,
            skipped: None,
            system_err: None,
            system_out: None,
            time: 0.0,
        }
    }

    #[test]
    fn huge_case_times_saturate() {
        let mut case = junit_case("a");
        case.time = 1.0e19f64;
        let mut other = case.clone();
        other.name = "b".to_owned();
        let suites = [
            ("s".to_owned(), vec![case.clone(), other]),
            ("t".to_owned(), vec![case]),
        ];
        drop(render_junit(&suites).unwrap());
    }

    #[test]
    fn junit_helpers_cover_escapes_times_and_names() {
        assert_eq!(junit_duration(f64::NAN), core::time::Duration::ZERO);
        assert_eq!(junit_duration(-1.0), core::time::Duration::ZERO);
        assert_eq!(junit_duration(f64::INFINITY), core::time::Duration::ZERO);
        assert_eq!(
            junit_duration(1.23456),
            core::time::Duration::try_from_secs_f64(1.23456).expect("duration")
        );
        assert_eq!(junit_display_name(&junit_case("a"), false, false), "a");
        let retried = JunitCase {
            attempt: 2,
            shard: 1,
            ..junit_case("a")
        };
        assert_eq!(
            junit_display_name(&retried, false, false),
            "a [shard=1,attempt=2]"
        );
        let full = JunitCase {
            configuration: Some("cfg1".to_owned()),
            run: 2,
            ..retried
        };
        assert_eq!(
            junit_display_name(&full, true, true),
            "a [run=2,config=cfg1,shard=1,attempt=2]"
        );
        let doc = render_junit(&[(
            "a&<b>\"'".to_owned(),
            vec![JunitCase {
                attempt: 0,
                classname: Some("c&<>".to_owned()),
                configuration: None,
                error: None,
                failure: Some(JunitMessage {
                    message: Some("msg&<>".to_owned()),
                    text: "body&<>".to_owned(),
                }),
                file: None,
                line: None,
                name: "n&<m>\"'".to_owned(),
                run: 0,
                shard: 0,
                skipped: None,
                system_err: None,
                system_out: None,
                time: 1.0,
            }],
        )])
        .expect("render junit");
        assert!(doc.contains("&amp;"), "{doc}");
        assert!(doc.contains("&lt;"), "{doc}");
        let both_doc = render_junit(&[(
            "s".to_owned(),
            vec![JunitCase {
                error: Some(JunitMessage {
                    message: Some("e".to_owned()),
                    text: "et".to_owned(),
                }),
                failure: Some(JunitMessage {
                    message: Some("f".to_owned()),
                    text: "ft".to_owned(),
                }),
                ..junit_case("both")
            }],
        )])
        .expect("render junit");
        assert!(both_doc.contains("<failure"), "{both_doc}");
        let (_label, cases) = junit_infrastructure_case("detail");
        assert_eq!(cases[0].name, "incomplete_results");
    }

    #[test]
    fn junit_render_covers_all_child_kinds() {
        let suites = vec![
            ("//b:t".to_owned(), vec![junit_case("b")]),
            (
                "//a:t".to_owned(),
                vec![
                    JunitCase {
                        failure: Some(JunitMessage {
                            message: Some("f".to_owned()),
                            text: "ft".to_owned(),
                        }),
                        ..junit_case("a1")
                    },
                    JunitCase {
                        attempt: 2,
                        error: Some(JunitMessage {
                            message: None,
                            text: String::new(),
                        }),
                        shard: 1,
                        system_err: Some("err".to_owned()),
                        system_out: Some("out".to_owned()),
                        ..junit_case("a2")
                    },
                    JunitCase {
                        skipped: Some(JunitMessage {
                            message: None,
                            text: String::new(),
                        }),
                        ..junit_case("a3")
                    },
                ],
            ),
        ];
        let doc = render_junit(&suites).expect("render junit");
        insta::assert_snapshot!(doc, @r#"
<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="dx" tests="4" skipped="1" failures="1" errors="1" time="0.000">
    <testsuite name="//a:t" tests="3" skipped="1" errors="1" failures="1" time="0.000">
        <testcase name="a1" time="0.000">
            <failure message="f">ft</failure>
        </testcase>
        <testcase name="a2 [shard=1,attempt=2]" time="0.000">
            <error/>
            <system-out>out</system-out>
            <system-err>err</system-err>
        </testcase>
        <testcase name="a3" time="0.000">
            <skipped/>
        </testcase>
    </testsuite>
    <testsuite name="//b:t" tests="1" skipped="0" errors="0" failures="0" time="0.000">
        <testcase name="b" time="0.000"/>
    </testsuite>
</testsuites>"#);
    }

    #[test]
    fn runs_and_configurations_get_distinct_case_names() {
        let doc = render_junit(&[
            (
                "//runs:t".to_owned(),
                vec![
                    JunitCase {
                        run: 1,
                        ..junit_case("a")
                    },
                    junit_case("a"),
                ],
            ),
            (
                "//configs:t".to_owned(),
                vec![
                    JunitCase {
                        configuration: Some("cfg2".to_owned()),
                        ..junit_case("b")
                    },
                    JunitCase {
                        configuration: Some("cfg1".to_owned()),
                        ..junit_case("b")
                    },
                ],
            ),
            ("//single:t".to_owned(), vec![junit_case("c")]),
        ])
        .expect("render junit");
        let report = quick_junit::Report::deserialize_from_str(&doc).expect("parse junit");
        let suites: Vec<(&str, Vec<&str>)> = report
            .test_suites
            .iter()
            .map(|suite| {
                (
                    suite.name.as_str(),
                    suite
                        .test_cases
                        .iter()
                        .map(|case| case.name.as_str())
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            suites,
            [
                ("//configs:t", vec!["b [config=cfg1]", "b [config=cfg2]"]),
                ("//runs:t", vec!["a [run=0]", "a [run=1]"]),
                ("//single:t", vec!["c"]),
            ]
        );
    }

    #[test]
    fn junit_writer_escapes_specials_and_strips_controls() {
        let tricky = "a&<>\"'\u{0}\u{1}\u{8}\u{b}\u{c}\u{e}b";
        let doc = render_junit(&[(
            format!("suite&<>\"'{tricky}"),
            vec![JunitCase {
                attempt: 0,
                classname: Some(format!("cls&<>\"'{tricky}")),
                configuration: None,
                error: None,
                failure: Some(JunitMessage {
                    message: Some(format!("msg&<>\"'{tricky}")),
                    text: format!("body&<>\"'{tricky}"),
                }),
                file: None,
                line: None,
                name: tricky.to_owned(),
                run: 0,
                shard: 0,
                skipped: None,
                system_err: Some(format!("err&<>{tricky}")),
                system_out: Some(format!("out&<>{tricky}")),
                time: 0.5,
            }],
        )])
        .expect("render junit");
        assert!(doc.contains("&amp;"), "{doc}");
        assert!(doc.contains("&lt;"), "{doc}");
        for raw in ['\u{0}', '\u{1}', '\u{8}', '\u{b}', '\u{c}', '\u{e}'] {
            assert!(!doc.contains(raw), "{doc}");
        }
        let reparsed = parse_test_xml(doc.as_bytes(), 0, 0).expect("reparse");
        assert_eq!(reparsed.len(), 1);
        assert!(reparsed[0].failure.is_some());
    }
}
