use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, TimeDelta, Utc};
use dx_http::github::GitHub;
use dx_testing::http::{Reply, serve};
use serde_json::{Value, json};

use super::problems;

const DAILY: &str = "on: {schedule: [{cron: 17 3 * * *}]}";
const WEEKLY: &str = "on: {schedule: [{cron: 17 3 * * 1}]}";
const PUSH: &str = "on: {push: {branches: [main]}}";
const BY_HAND: &str = "on: {workflow_dispatch: {}}";

type Replies = BTreeMap<String, Value>;

fn workflows(states: &[(&str, &str)]) -> (String, Value) {
    let list: Vec<Value> = states
        .iter()
        .map(|&(path, state)| json!({"path": path, "state": state}))
        .collect();
    (
        "/actions/workflows?per_page=100&page=1".to_owned(),
        json!({"total_count": list.len(), "workflows": list}),
    )
}

fn runs(query: &str, dates: &[&str]) -> (String, Value) {
    let list: Vec<Value> = dates
        .iter()
        .take(1)
        .map(|date| json!({"created_at": date}))
        .collect();
    (
        format!("/actions/workflows/w.yml/runs?per_page=1&{query}"),
        json!({"total_count": dates.len(), "workflow_runs": list}),
    )
}

fn issue(number: u64, state: &str) -> (String, Value) {
    (format!("/issues/{number}"), json!({"state": state}))
}

fn listed(off: &Value) -> Value {
    let mut entry = off.clone();
    entry["reason"] = json!("why");
    entry["issue"] = json!(1);
    entry
}

fn check(
    yaml: &str,
    listed: &[Value],
    pending: &[u64],
    replies: Replies,
) -> Result<Vec<String>, String> {
    check_from("switched-off.yml", yaml, listed, pending, replies)
}

fn check_from(
    own: &str,
    yaml: &str,
    listed: &[Value],
    pending: &[u64],
    replies: Replies,
) -> Result<Vec<String>, String> {
    let (url, _) = serve(move |target| {
        let body = replies.get(target.strip_prefix("/repos/o/r")?)?;
        Some(Reply {
            body: body.to_string().into_bytes(),
            content_type: "application/json",
        })
    })
    .expect("serve");
    let github =
        GitHub::new(&url, Some("t".to_owned()), Path::new("."), Path::new("git")).with_repo("o/r");
    let now: DateTime<Utc> = "2026-01-20T12:00:00Z".parse().expect("a date");
    let document = ci_workflow::parse("w.yml", yaml).expect("the sample parses");
    problems(
        &github,
        &[("w.yml".to_owned(), document)],
        listed,
        pending,
        own,
        now,
    )
}

fn healthy() -> Replies {
    Replies::from([
        workflows(&[("w.yml", "active"), ("old-branch.yml", "disabled_manually")]),
        runs("branch=main&event=push", &[]),
        runs("branch=main&event=schedule", &[]),
        runs("event=pull_request", &[]),
        runs("event=pull_request_target", &[]),
        runs(
            "branch=main&event=push&status=success",
            &["2026-01-20T10:00:00Z"],
        ),
        runs(
            "branch=main&event=schedule&status=success",
            &["2026-01-20T10:00:00Z"],
        ),
        issue(1, "open"),
    ])
}

#[test]
fn what_only_github_shows_as_off_must_be_listed() {
    let disabled = json!({"off": "disabled", "workflow": "w.yml"});
    let lost = |event: &str| json!({"off": "event", "workflow": "w.yml", "event": event});
    let red = |event: &str| json!({"off": "green run", "workflow": "w.yml", "event": event});
    let green = |event: &str, date: &str| {
        runs(
            &format!("branch=main&event={event}&status=success"),
            &[date],
        )
    };
    for (name, yaml, reply, off) in [
        ("healthy", DAILY, None, None),
        (
            "started by hand",
            BY_HAND,
            Some(runs("branch=main&event=push", &["2025-01-01T00:00:00Z"])),
            None,
        ),
        (
            "disabled by hand",
            DAILY,
            Some(workflows(&[("w.yml", "disabled_manually")])),
            Some(disabled.clone()),
        ),
        (
            "disabled by GitHub",
            BY_HAND,
            Some(workflows(&[("w.yml", "disabled_inactivity")])),
            Some(disabled),
        ),
        (
            "schedule removed",
            PUSH,
            Some(runs(
                "branch=main&event=schedule",
                &["2025-01-01T00:00:00Z"],
            )),
            Some(lost("schedule")),
        ),
        (
            "push removed",
            DAILY,
            Some(runs("branch=main&event=push", &["2025-01-01T00:00:00Z"])),
            Some(lost("push")),
        ),
        (
            "pull request trigger removed",
            PUSH,
            Some(runs("event=pull_request", &["2025-01-01T00:00:00Z"])),
            Some(lost("pull_request")),
        ),
        (
            "pull request trigger removed from a schedule",
            DAILY,
            Some(runs("event=pull_request_target", &["2025-01-01T00:00:00Z"])),
            Some(lost("pull_request_target")),
        ),
        (
            "pull request trigger kept",
            "on: {pull_request: {}}",
            Some(runs("event=pull_request", &["2025-01-01T00:00:00Z"])),
            None,
        ),
        (
            "never green",
            DAILY,
            Some(runs("branch=main&event=schedule&status=success", &[])),
            Some(red("schedule")),
        ),
        (
            "daily within two days",
            DAILY,
            Some(green("schedule", "2026-01-18T12:00:00Z")),
            None,
        ),
        (
            "daily after two days",
            DAILY,
            Some(green("schedule", "2026-01-18T11:59:59Z")),
            Some(red("schedule")),
        ),
        (
            "weekly within two weeks",
            WEEKLY,
            Some(green("schedule", "2026-01-06T12:00:00Z")),
            None,
        ),
        (
            "weekly after two weeks",
            WEEKLY,
            Some(green("schedule", "2026-01-06T11:59:59Z")),
            Some(red("schedule")),
        ),
        (
            "push within a week",
            PUSH,
            Some(green("push", "2026-01-13T12:00:00Z")),
            None,
        ),
        (
            "push after a week",
            PUSH,
            Some(green("push", "2026-01-13T11:59:59Z")),
            Some(red("push")),
        ),
    ] {
        let mut replies = healthy();
        replies.extend(reply);
        let unlisted: Vec<String> = off
            .iter()
            .map(|thing| format!("{thing} is off but not listed"))
            .collect();
        assert_eq!(
            check(yaml, &[], &[], replies.clone()),
            Ok(unlisted),
            "{name}"
        );
        let entries: Vec<Value> = off.iter().map(listed).collect();
        assert_eq!(
            check(yaml, &entries, &[], replies),
            Ok(Vec::new()),
            "{name}"
        );
    }
}

#[test]
fn a_schedule_may_miss_two_of_its_own_periods() {
    for (cron, allowed) in [
        ("0 * * * *", "2026-01-20T10:00:00Z"),
        ("*/15 * * * *", "2026-01-20T11:30:00Z"),
        ("0 */6 * * *", "2026-01-20T00:00:00Z"),
        ("0 8,20 * * *", "2026-01-19T12:00:00Z"),
        ("0 0-12 * * *", "2026-01-19T12:00:00Z"),
        ("17 3 * * 1-5", "2026-01-14T12:00:00Z"),
        ("17 3 * * 0", "2026-01-06T12:00:00Z"),
        ("17 3 * * 1'}, {cron: '17 3 * * 4", "2026-01-12T12:00:00Z"),
    ] {
        let yaml = format!("on: {{schedule: [{{cron: '{cron}'}}]}}");
        let allowed: DateTime<Utc> = allowed.parse().expect("a date");
        let too_old = allowed - TimeDelta::seconds(1);
        for (newest, expected) in [(allowed, 0), (too_old, 1)] {
            let mut replies = healthy();
            replies.extend([runs(
                "branch=main&event=schedule&status=success",
                &[&newest.to_rfc3339()],
            )]);
            let found = check(&yaml, &[], &[], replies).expect(cron);
            assert_eq!(found.len(), expected, "{cron} at {newest}: {found:?}");
        }
    }
}

#[test]
fn the_job_does_not_wait_for_its_own_green_run() {
    let mut replies = healthy();
    replies.extend([runs("branch=main&event=schedule&status=success", &[])]);
    let red = json!({"off": "green run", "workflow": "w.yml", "event": "schedule"});
    for (own, expected) in [
        ("w.yml", Vec::new()),
        ("other.yml", vec![format!("{red} is off but not listed")]),
    ] {
        assert_eq!(
            check_from(own, DAILY, &[], &[], replies.clone()),
            Ok(expected)
        );
    }
    replies.extend([workflows(&[("w.yml", "disabled_manually")])]);
    let disabled = json!({"off": "disabled", "workflow": "w.yml"});
    assert_eq!(
        check_from("w.yml", DAILY, &[], &[], replies),
        Ok(vec![format!("{disabled} is off but not listed")])
    );
}

#[test]
fn an_entry_that_is_no_longer_off_must_go() {
    for off in [
        json!({"off": "disabled", "workflow": "w.yml"}),
        json!({"off": "event", "workflow": "w.yml", "event": "push"}),
        json!({"off": "green run", "workflow": "w.yml", "event": "schedule"}),
    ] {
        assert_eq!(
            check(DAILY, &[listed(&off)], &[], healthy()),
            Ok(vec![format!("{off} is listed but not off")])
        );
    }
}

#[test]
fn a_reason_ends_when_its_issue_is_closed() {
    let entry = listed(&json!({"off": "trigger", "workflow": "w.yml"}));
    let mut pull_request = issue(1, "open");
    pull_request.1["pull_request"] = json!({});
    for (reply, pending, expected) in [
        (issue(1, "open"), vec![1], None),
        (
            issue(1, "closed"),
            vec![],
            Some("#1 is closed, but it is the reason for w.yml"),
        ),
        (
            issue(1, "closed"),
            vec![1],
            Some("#1 is closed, but it is the reason for a pending conformance test, w.yml"),
        ),
        (
            pull_request,
            vec![],
            Some("#1 is a pull request, not an issue, but it is the reason for w.yml"),
        ),
    ] {
        let mut replies = healthy();
        replies.extend([reply]);
        let expected: Vec<String> = expected.into_iter().map(str::to_owned).collect();
        assert_eq!(
            check(BY_HAND, core::slice::from_ref(&entry), &pending, replies),
            Ok(expected)
        );
    }
}

#[test]
fn a_decision_to_stay_off_waits_for_no_issue() {
    let entry = json!({"off": "trigger", "workflow": "w.yml", "reason": "why", "stays_off": true});
    assert_eq!(check(BY_HAND, &[entry], &[], healthy()), Ok(Vec::new()));
}

#[test]
fn a_workflow_that_github_does_not_list_is_a_problem() {
    let mut replies = healthy();
    replies.extend([workflows(&[("other.yml", "active")])]);
    assert_eq!(
        check(DAILY, &[], &[], replies),
        Ok(vec!["GitHub does not list w.yml".to_owned()])
    );
}

#[test]
fn an_answer_that_cannot_be_read_is_an_error() {
    let all = healthy();
    for (yaml, path) in [
        (DAILY, workflows(&[]).0),
        (DAILY, runs("branch=main&event=push", &[]).0),
        (DAILY, runs("event=pull_request", &[]).0),
        (
            DAILY,
            runs("branch=main&event=schedule&status=success", &[]).0,
        ),
        (DAILY, issue(1, "open").0),
    ] {
        let mut missing = all.clone();
        drop(missing.remove(&path));
        let refused = check(yaml, &[], &[1], missing).expect_err(&path);
        assert!(refused.starts_with("HTTP 404 from "), "{refused}");
        let mut empty = all.clone();
        drop(empty.insert(path.clone(), json!({})));
        let error = check(yaml, &[], &[1], empty).expect_err(&path);
        assert!(error.contains("GitHub gives no "), "{error}");
    }
    for (name, reply) in [
        (
            "a bad date",
            runs("branch=main&event=schedule&status=success", &["yesterday"]),
        ),
        (
            "a count without runs",
            (
                runs("branch=main&event=push", &[]).0,
                json!({"total_count": 1, "workflow_runs": []}),
            ),
        ),
    ] {
        let mut replies = all.clone();
        replies.extend([reply]);
        assert!(check(DAILY, &[], &[], replies).is_err(), "{name}");
    }
    for cron in [
        "17 3 1 * *",
        "17 3 * 1 *",
        "17 3 * *",
        "@daily",
        "60 3 * * *",
        "17 5-3 * * *",
        "*/0 * * * *",
    ] {
        let yaml = format!("on: {{schedule: [{{cron: '{cron}'}}]}}");
        let error = check(&yaml, &[], &[], all.clone()).expect_err(cron);
        assert!(error.contains("cannot tell how often"), "{error}");
    }
}

#[test]
fn every_page_of_workflows_is_read() {
    let first = |page: u32, total: u64, list: Value| {
        (
            format!("/actions/workflows?per_page=100&page={page}"),
            json!({"total_count": total, "workflows": list}),
        )
    };
    let entry = |path: &str| json!([{"path": path, "state": "active"}]);
    let mut replies = healthy();
    replies.extend([first(1, 2, entry("a.yml")), first(2, 2, entry("w.yml"))]);
    assert_eq!(check(DAILY, &[], &[], replies.clone()), Ok(Vec::new()));
    replies.extend([first(2, 2, json!([]))]);
    let error = check(DAILY, &[], &[], replies).expect_err("a workflow is missing");
    assert!(error.ends_with("GitHub lists 1 of 2 workflows"), "{error}");
}

#[test]
fn every_unpublished_prebuilt_names_an_issue_to_keep_open() {
    let listed = json!({"unpublished": {"deadnix": {"linux_arm64": 7, "linux_x86_64": 7}}});
    let named = super::unpublished(&listed).expect("listed");
    let users = [
        "the unpublished prebuilt deadnix linux_arm64".to_owned(),
        "the unpublished prebuilt deadnix linux_x86_64".to_owned(),
    ];
    assert_eq!(named, [(7, users.into())].into());
    assert_eq!(super::unpublished(&json!({})), Ok(BTreeMap::new()));
    let bad = json!({"unpublished": {"deadnix": {"linux_x86_64": "7"}}});
    drop(super::unpublished(&bad).expect_err("an issue is a number"));
}
