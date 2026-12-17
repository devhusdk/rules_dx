use super::{
    after_undecodable, bep, out_uri, test_result, test_result_with_identity, test_summary,
};
use crate::Events;
use crate::test_outputs::{
    TestEventScan, TestResultFile, TestSummaryRecord, collect_test_events, rule_language,
};
use alloc::collections::BTreeSet;

#[test]
fn events_capture_result_metadata() {
    let stream = format!(
        r#"{{"id":{{"testResult":{{"label":"//a:t","run":1,"shard":1,"attempt":2,"configuration":{{"id":"cfg1"}}}}}},"testResult":{{"status":"FAILED","cachedLocally":true,"testAttemptDuration":"0.029s","executionInfo":{{"strategy":"remote"}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
        out_uri("a.xml")
    );
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    let result = &events.results[0];
    assert_eq!(result.label, "//a:t");
    assert_eq!(result.configuration.as_deref(), Some("cfg1"));
    assert_eq!((result.run, result.shard, result.attempt), (1, 1, 2));
    assert_eq!(result.status.as_deref(), Some("FAILED"));
    assert_eq!(result.cached, Some(true));
    assert_eq!(result.duration_millis, Some(29));
    assert_eq!(result.strategy.as_deref(), Some("remote"));
    assert_eq!(events.summaries, Vec::<TestSummaryRecord>::new());
}

#[test]
fn events_keep_results_before_a_cut_off_last_event() {
    let stream = format!(
        "{}\n{}",
        test_result("//a:t", &[("test.xml", &out_uri("a.xml"))]),
        r#"{"id":{"buildFinished":{}},"lastMessage":true}"#
    );
    let mut bytes = bep(&stream).into_inner();
    let _last = bytes.pop();
    let events = collect_test_events(bytes.as_slice(), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    assert_eq!(events.results[0].label, "//a:t");
    let problem = events.problem.expect("problem");
    assert!(problem.starts_with("event 2: cut off"), "{problem}");
    assert!(!events.ended);
}

#[test]
fn events_skip_an_undecodable_event_mid_stream_and_report_it() {
    let stream = test_result("//a:t", &[("test.xml", &out_uri("a.xml"))]);
    let events = collect_test_events(after_undecodable(&stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    let problem = events.problem.expect("problem");
    assert!(problem.starts_with("event 1: undecodable"), "{problem}");
}

#[test]
fn events_leave_default_leaf_metadata_unknown() {
    let stream = format!(
        r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"NO_STATUS","cachedLocally":false,"testAttemptDuration":"0s","executionInfo":{{"strategy":""}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
        out_uri("a.xml")
    );
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    let result = &events.results[0];
    assert_eq!(result.status, None);
    assert_eq!(result.cached, None);
    assert_eq!(result.duration_millis, None);
    assert_eq!(result.strategy, None);
}

#[test]
fn events_without_problem_on_clean_stream() {
    let stream = format!(
        "{}\n\n",
        test_result("//a:t", &[("test.xml", &out_uri("a.xml"))])
    );
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    assert_eq!(events.problem, None);
}

#[test]
fn events_capture_executed_result_without_cache_facts() {
    let stream = format!(
        r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"PASSED","testAttemptDuration":"0.023s","executionInfo":{{"strategy":"linux-sandbox"}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
        out_uri("a.xml")
    );
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    let result = &events.results[0];
    assert_eq!(result.status.as_deref(), Some("PASSED"));
    assert_eq!(
        result.cached, None,
        "an executed run without cachedLocally stays unknown, not false"
    );
    assert_eq!(result.duration_millis, Some(23));
    assert_eq!(result.strategy.as_deref(), Some("linux-sandbox"));
    assert_eq!(result.configuration, None);
}

#[test]
fn events_count_a_remote_cache_hit_as_cached() {
    let stream = format!(
        r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"PASSED","testAttemptDuration":"0.023s","executionInfo":{{"strategy":"remote","cachedRemotely":true}},"testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
        out_uri("a.xml")
    );
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    assert_eq!(events.results[0].cached, Some(true));
}

#[test]
fn events_capture_summary_metadata() {
    let stream = [
        test_summary("//a:t", Some(2)),
        r#"{"id":{"testSummary":{"label":"//a:t"}},"testSummary":{"overallStatus":"FLAKY","totalNumCached":1,"runCount":2,"attemptCount":3}}"#.to_owned(),
    ]
    .join("\n");
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.summaries.len(), 2);
    let summary = &events.summaries[1];
    assert_eq!(summary.label, "//a:t");
    assert_eq!(summary.overall_status.as_deref(), Some("FLAKY"));
    assert_eq!(summary.total_num_cached, Some(1));
    assert_eq!(summary.run_count, Some(2));
    assert_eq!(summary.attempt_count, Some(3));
}

fn configured_test(label: &str) -> String {
    format!(
        r#"{{"id":{{"targetConfigured":{{"label":"{label}"}}}},"configured":{{"testSize":"SMALL"}}}}"#
    )
}

fn configured_tagged_test(label: &str, tags: &str) -> String {
    format!(
        r#"{{"id":{{"targetConfigured":{{"label":"{label}"}}}},"configured":{{"testSize":"SMALL","tag":[{tags}]}}}}"#
    )
}

#[test]
fn a_tagged_configured_test_has_no_coverage_collector() {
    let stream = [
        configured_tagged_test("//a:zig", r#""manual","dx-no-coverage-collector""#),
        configured_tagged_test("//a:rust", r#""manual""#),
        configured_test("//a:plain"),
        r#"{"id":{"targetConfigured":{"label":"//a:aspect","aspect":"//x:a.bzl%a"}},"configured":{"testSize":"SMALL","tag":["dx-no-coverage-collector"]}}"#.to_owned(),
    ]
    .join("\n");
    let events = collect_test_events(bep(&stream), || None).expect("events");
    let labels: Vec<&str> = events
        .no_coverage_collector
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(labels, ["//a:zig"]);
}

fn completed(label: &str, success: bool) -> String {
    format!(
        r#"{{"id":{{"targetCompleted":{{"label":"{label}"}}}},"completed":{{"success":{success}}}}}"#
    )
}

#[test]
fn a_completed_test_without_summary_is_filtered() {
    let stream = [
        configured_test("//a:gone"),
        completed("//a:gone", true),
        configured_test("//a:ran"),
        completed("//a:ran", true),
        test_summary("//a:ran", Some(1)),
    ]
    .join("\n");
    let events = collect_test_events(bep(&stream), || None).expect("events");
    let labels: Vec<&str> = events
        .filtered
        .iter()
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(labels, ["//a:gone"]);
}

fn many_results_stream(count: usize) -> String {
    let uri = out_uri("a.xml");
    let mut lines = Vec::with_capacity(3 * count + 2);
    lines.push(configured_test("//a:t"));
    lines.push(completed("//a:t", true));
    for shard in 1..=count {
        lines.push(test_result_with_identity(
            "//a:t",
            1,
            u32::try_from(shard).expect("shard fits"),
            1,
            &[("test.xml", uri.as_str())],
        ));
    }
    for index in 0..count {
        let label = format!("//f:t{index}");
        lines.push(configured_test(&label));
        lines.push(completed(&label, true));
    }
    lines.join("\n")
}

#[test]
fn a_stream_with_many_results_collects_every_result() {
    const COUNT: usize = 5_000;
    let stream = many_results_stream(COUNT);
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert_eq!(events.results.len(), COUNT);
    assert_eq!(events.filtered.len(), COUNT);
}

#[test]
fn failed_and_non_test_completions_are_not_filtered() {
    let stream = [
        configured_test("//a:broken"),
        completed("//a:broken", false),
        completed("//a:lib", true),
    ]
    .join("\n");
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert!(events.filtered.is_empty(), "{:?}", events.filtered);
    assert_eq!(events.unbuilt.len(), 1);
}

#[test]
fn shard_counts_must_not_be_negative() {
    let stream = r#"{"id":{"testSummary":{"label":"//a:t"}},"testSummary":{"shardCount":-1}}"#;
    let err = collect_test_events(bep(stream), || None).expect_err("must fail");
    let reason = err.to_string();
    assert!(reason.contains("testSummary.shardCount"), "{reason}");
    assert!(reason.contains("non-negative"), "{reason}");
}

#[test]
fn aborted_and_aspect_completions_do_not_make_unbuilt_tests() {
    let skipped = r#"{"id":{"targetCompleted":{"label":"//a:s"}},"aborted":{"reason":"SKIPPED"}}"#;
    let aspect = r#"{"id":{"targetCompleted":{"label":"//a:t","aspect":"//x:a.bzl%a"}},"completed":{"success":false}}"#;
    let stream = [
        configured_test("//a:s"),
        configured_test("//a:t"),
        skipped.to_owned(),
        aspect.to_owned(),
    ]
    .join("\n");
    let events = collect_test_events(bep(&stream), || None).expect("events");
    assert!(events.unbuilt.is_empty(), "{:?}", events.unbuilt);
    assert_eq!(events.skipped.len(), 1);
}

#[test]
fn rule_language_comes_from_the_rule_kind() {
    assert_eq!(rule_language("rust_test rule"), "rust");
    assert_eq!(rule_language("_zig_forward_test rule"), "zig");
    assert_eq!(rule_language(""), "other");
}

#[test]
fn a_test_result_without_outputs_still_counts() {
    let stream = r#"{"id":{"testResult":{"label":"//a:t"}},"testResult":{"status":"PASSED"}}"#;
    let events = collect_test_events(bep(stream), || None).expect("events");
    assert_eq!(events.results.len(), 1);
    assert_eq!(events.results[0].files, Vec::<TestResultFile>::new());
}

#[test]
fn events_carry_the_test_size_and_timeout_of_each_result() {
    let stream = [
        r#"{"id":{"targetConfigured":{"label":"//a:t"}},"configured":{"testSize":"LARGE"}}"#.to_owned(),
        r#"{"id":{"targetCompleted":{"label":"//a:t"}},"completed":{"success":true,"testTimeout":"900s"}}"#.to_owned(),
        test_result("//a:t", &[("test.xml", &out_uri("a.xml"))]),
        test_result("//a:other", &[("test.xml", &out_uri("b.xml"))]),
    ]
    .join("\n");
    let events = collect_test_events(bep(&stream), || None).expect("events");
    let plain = &events.results[0];
    assert_eq!(plain.label, "//a:other");
    assert_eq!((plain.size.as_deref(), plain.timeout_seconds), (None, None));
    let sized = &events.results[1];
    assert_eq!(sized.label, "//a:t");
    assert_eq!(sized.size.as_deref(), Some("large"));
    assert_eq!(sized.timeout_seconds, Some(900));
}

#[test]
fn an_incremental_scan_gives_the_whole_stream_records_of_the_asked_labels() {
    let stream = [
        test_result_with_identity("//a:t", 1, 1, 1, &[("test.xml", &out_uri("a1.xml"))]),
        test_result_with_identity("//b:t", 1, 1, 1, &[("test.xml", &out_uri("b.xml"))]),
        test_result_with_identity("//a:t", 1, 2, 1, &[("test.xml", &out_uri("a2.xml"))]),
        test_result_with_identity("//a:t", 1, 2, 2, &[("test.xml", &out_uri("a3.xml"))]),
        test_summary("//a:t", Some(2)),
        test_summary("//b:t", None),
    ]
    .join("\n");
    let whole = collect_test_events(bep(&stream), || None).expect("whole");
    let mut scan = TestEventScan::default();
    let mut events = Events::new(bep(&stream));
    while let Some((number, event)) = events.next_event().expect("event") {
        scan.observe(event, number).expect("observe");
    }
    let labels = BTreeSet::from(["//a:t".to_owned()]);
    let asked = scan.events_for(&labels, || None).expect("asked");
    let want_results: Vec<_> = whole
        .results
        .iter()
        .filter(|result| result.label == "//a:t")
        .cloned()
        .collect();
    let want_summaries: Vec<_> = whole
        .summaries
        .iter()
        .filter(|summary| summary.label == "//a:t")
        .cloned()
        .collect();
    assert_eq!(want_results.len(), 3);
    assert_eq!(asked.results, want_results);
    assert_eq!(asked.summaries, want_summaries);
}
