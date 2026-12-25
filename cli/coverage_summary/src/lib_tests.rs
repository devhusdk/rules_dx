use super::*;

const CASES: [(&str, &str); 4] = [
    ("", "<!-- dx-coverage-summary: coverage linux_x86_64 -->"),
    ("b", "<!-- dx-coverage-summary: coverage linux_x86_64 b -->"),
    (
        "bb",
        "<!-- dx-coverage-summary: coverage linux_x86_64 bb -->",
    ),
    ("c", "<!-- dx-coverage-summary: coverage linux_x86_64 c -->"),
];

fn inputs(invocation_id: &str) -> Inputs {
    Inputs::new(
        "linux_x86_64".to_owned(),
        invocation_id.to_owned(),
        Run::new(
            "abc123".to_owned(),
            "https://github.example".to_owned(),
            "devhusdk/rules_dx".to_owned(),
            "1".to_owned(),
        ),
        Some("0\n".to_owned()),
        String::new(),
        String::new(),
        Vec::new(),
    )
}

#[test]
fn each_invocation_has_its_own_coverage_marker() {
    let bodies: Vec<String> = CASES.iter().map(|case| render(&inputs(case.0))).collect();
    for (index, &(invocation, marker)) in CASES.iter().enumerate() {
        assert_eq!(
            bodies[index].lines().next(),
            Some(marker),
            "marker for {invocation:?}"
        );
        for (other, body) in bodies.iter().enumerate() {
            assert_eq!(
                body.contains(marker),
                other == index,
                "{invocation:?} marker found in comment {other}"
            );
        }
    }
}

const CLEAN_BODY: &str = "<!-- dx-coverage-summary: coverage linux_x86_64 -->
## Coverage summary \u{2014} coverage linux_x86_64 \u{2014} PASS

Analyzed revision: `abc123` | Run: https://github.example/devhusdk/rules_dx/actions/runs/1 | Cell: `coverage linux_x86_64`.

Gate exit: 0 (comment never changes this outcome).

Changed-line gate: not run (`dx.settings` in MODULE.bazel sets no `coverage_min_changed_lines`, or coverage stopped first)

LCOV: Bazel-owned combined report for this cell (see workflow run 1).

Scope: per-cell exact counts only; no cross-cell union, no averaged percentages, no rounding up. Codecov stays opt-in only, never required.

Findings outside the diff stay in counts only; no invented review locations.
";

fn paragraphs(body: &str) -> Vec<&str> {
    body.split("\n\n").collect()
}

fn beside_clean_run(body: &str) -> (Vec<&str>, Vec<&str>) {
    let (clean, ours) = (paragraphs(CLEAN_BODY), paragraphs(body));
    (
        clean
            .iter()
            .filter(|paragraph| !ours.contains(paragraph))
            .copied()
            .collect(),
        ours.iter()
            .filter(|paragraph| !clean.contains(paragraph))
            .copied()
            .collect(),
    )
}

#[test]
fn a_clean_run_renders_a_passing_body() {
    assert_eq!(render(&inputs("")), CLEAN_BODY);
}

#[test]
fn a_missing_coverage_exit_fails_as_unknown() {
    let mut cell = inputs("");
    cell.dx_rc = None;
    assert_eq!(
        beside_clean_run(&render(&cell)),
        (
            vec![
                "<!-- dx-coverage-summary: coverage linux_x86_64 -->\n## Coverage summary \u{2014} coverage linux_x86_64 \u{2014} PASS",
                "Gate exit: 0 (comment never changes this outcome).",
            ],
            vec![
                "<!-- dx-coverage-summary: coverage linux_x86_64 -->\n## Coverage summary \u{2014} coverage linux_x86_64 \u{2014} FAIL",
                "Gate exit: unknown (comment never changes this outcome).",
            ],
        )
    );
}

#[test]
fn the_below_minimum_error_wins_over_a_pass_event() {
    let mut cell = inputs("");
    cell.dx_rc = Some("1".to_owned());
    cell.events = [
        r#"{"event":"coverage","status":"pass","minimum":80,"covered_lines":9,"eligible_lines":10,"cell":"x"}"#,
        "not json",
        r#"{"event":"error","code":"coverage_below_minimum","message":"coverage 50% below 80%"}"#,
    ]
    .join("\n");
    assert_eq!(
        beside_clean_run(&render(&cell)).1,
        [
            "<!-- dx-coverage-summary: coverage linux_x86_64 -->\n## Coverage summary \u{2014} coverage linux_x86_64 \u{2014} FAIL",
            "coverage 50% below 80%",
            "Gate exit: 1 (comment never changes this outcome).",
        ]
    );
}

#[test]
fn a_pass_with_a_minimum_names_the_counts() {
    let mut cell = inputs("");
    cell.events = [
        r#"{"event":"coverage","status":"pass","minimum":null,"covered_lines":1,"eligible_lines":2,"cell":"y"}"#,
        r#"{"event":"coverage","status":"pass","minimum":80,"covered_lines":9,"eligible_lines":10,"cell":"x"}"#,
    ]
    .join("\n");
    assert_eq!(
        beside_clean_run(&render(&cell)),
        (
            Vec::new(),
            vec!["coverage 9/10 lines meets minimum 80% on x"]
        )
    );
}

#[test]
fn source_events_are_fenced_and_capped() {
    let mut cell = inputs("");
    let mut lines = vec![r#"{"code":"coverage_sources_incomplete","message":"m"}"#.to_owned()];
    lines.extend(
        (0..MAX_SOURCE_LINES).map(|n| format!(r#"{{"code":"coverage_sources","message":"s{n}"}}"#)),
    );
    cell.events = lines.join("\n");
    let mut fence = String::from("```text\ncoverage_sources_incomplete: m\n");
    for n in 0..MAX_SOURCE_LINES - 1 {
        writeln!(fence, "coverage_sources: s{n}").unwrap();
    }
    fence.push_str("```");
    assert_eq!(
        beside_clean_run(&render(&cell)),
        (Vec::new(), vec![fence.as_str()])
    );
}

#[test]
fn profiles_with_cached_actions_render_one_line_each() {
    let mut cell = inputs("");
    cell.profiles = vec![
        (
            "build".to_owned(),
            r#"{"cache":{"actions":3,"hit_percent":66.7,"remote_hits":1,"disk_hits":1},"duration_micros":125500000,"critical_path_micros":5000000}"#.to_owned(),
        ),
        (
            "test".to_owned(),
            r#"{"cache":{"actions":0,"hit_percent":0,"remote_hits":0,"disk_hits":0},"duration_micros":1,"critical_path_micros":1}"#.to_owned(),
        ),
    ];
    assert_eq!(
        beside_clean_run(&render(&cell)),
        (
            Vec::new(),
            vec![
                "```text\nbuild: 66.7% cache hits (remote 33%, disk 33%), 2m05s, critical path 0m05s\n```"
            ]
        )
    );
}

#[test]
fn the_changed_line_result_explains_the_coverage_exit() {
    let mut cell = inputs("");
    cell.dx_rc = Some("1\n".to_owned());
    cell.changed_lines =
        "\n  \nchanged-line coverage fail: 1/2 lines\nchanged_line_uncovered: a:1\n".to_owned();
    assert_eq!(
        beside_clean_run(&render(&cell)).1,
        [
            "<!-- dx-coverage-summary: coverage linux_x86_64 -->\n## Coverage summary \u{2014} coverage linux_x86_64 \u{2014} FAIL",
            "Gate exit: 1 (comment never changes this outcome).",
            "Changed-line gate: changed-line coverage fail: 1/2 lines",
        ]
    );
}

#[test]
fn a_changed_line_line_never_changes_a_passing_exit() {
    let mut cell = inputs("");
    cell.changed_lines = "changed-line coverage fail: 1/2 lines\n".to_owned();
    assert_eq!(
        beside_clean_run(&render(&cell)),
        (
            vec![
                "Changed-line gate: not run (`dx.settings` in MODULE.bazel sets no `coverage_min_changed_lines`, or coverage stopped first)"
            ],
            vec!["Changed-line gate: changed-line coverage fail: 1/2 lines"]
        )
    );
}

#[test]
fn clock_rounds_down_to_whole_seconds() {
    assert_eq!(clock(0), "0m00s");
    assert_eq!(clock(59_999_999), "0m59s");
    assert_eq!(clock(3_661_000_000), "61m01s");
}

#[test]
fn clock_never_goes_negative() {
    assert_eq!(clock(-5_000_000), "0m00s");
    assert_eq!(clock(i64::MIN), "0m00s");
}

#[test]
fn cache_percentages_stay_between_zero_and_one_hundred() {
    let mut cell = inputs("");
    cell.profiles = vec![(
        "build".to_owned(),
        r#"{"cache":{"actions":2,"hit_percent":100,"remote_hits":9,"disk_hits":-4},"duration_micros":0,"critical_path_micros":0}"#.to_owned(),
    )];
    assert_eq!(
        beside_clean_run(&render(&cell)).1,
        ["```text\nbuild: 100% cache hits (remote 100%, disk 0%), 0m00s, critical path 0m00s\n```"]
    );
}

#[test]
fn a_source_message_cannot_close_the_fence_or_span_lines() {
    let mut cell = inputs("");
    cell.events = r#"{"code":"coverage_sources","message":"a\n```\n# injected\r\nb"}"#.to_owned();
    assert_eq!(
        beside_clean_run(&render(&cell)).1,
        ["```text\ncoverage_sources: a ''' # injected  b\n```"]
    );
}

#[test]
fn the_marker_cannot_close_its_comment_early() {
    let mut cell = inputs("x --> <b>");
    cell.platform = "p\nq".to_owned();
    let body = render(&cell);
    let first = body.lines().next().unwrap_or_default();
    assert!(
        first.starts_with("<!-- ") && first.ends_with(" -->"),
        "{body}"
    );
    let closes_at = first.find("-->").map(|at| at + "-->".len());
    assert_eq!(closes_at, Some(first.len()), "{body}");
}
