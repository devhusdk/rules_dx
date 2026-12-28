use super::*;
use dx_testing::http::{Reply, requests, serve};

fn github(api: &str, token: Option<&str>) -> GitHub {
    GitHub {
        api: Api::new(
            api,
            token.map(str::to_owned),
            Path::new("."),
            Path::new("git"),
        )
        .with_repo("o/r"),
        git: PathBuf::from("git"),
        root: PathBuf::from("."),
    }
}

#[test]
fn an_open_pull_request_is_read_with_its_text() {
    let answer = |body: serde_json::Value, repo: serde_json::Value| {
        serde_json::json!({
            "body": body,
            "head": {"ref": "dx-update/cargo", "repo": repo},
            "number": 4i32,
            "title": "deps: update cargo",
        })
    };
    let expected = |body: &str, cross_repository: bool| OpenPr {
        body: body.to_owned(),
        cross_repository,
        head: "dx-update/cargo".to_owned(),
        number: 4,
        title: "deps: update cargo".to_owned(),
    };
    let named = |name: &str| serde_json::json!({ "full_name": name });
    let null = serde_json::Value::Null;
    for (pr, want) in [
        (
            answer("- serde".into(), named("Owner/Repo")),
            Some(expected("- serde", false)),
        ),
        (
            answer(null.clone(), named("fork/Repo")),
            Some(expected("", true)),
        ),
        (answer(null.clone(), null), Some(expected("", true))),
        (serde_json::json!({"number": 1i32}), None),
    ] {
        assert_eq!(open_pr(&pr, "owner/repo"), want, "{pr}");
    }
}

#[test]
fn a_missing_token_is_reported_before_any_request() {
    let github = github(&dx_testing::closed_port_url(), None);
    let error = github.list_open("main").expect_err("no token");
    assert!(
        error.message().contains("GITHUB_TOKEN"),
        "{}",
        error.message()
    );
}

#[test]
fn a_check_is_required_by_the_branch_protection_or_by_a_rule() {
    let protected = |checks: &str| {
        format!(r#"{{"protection": {{"required_status_checks": {{"checks": {checks}}}}}}}"#)
    };
    let rule = |kind: &str, entries: &str| {
        format!(
            r#"[{{"type": "deletion"}}, {{"type": "{kind}", "parameters": {{"{kind}": {entries}}}}}]"#
        )
    };
    let none = || Some("[]".to_owned());
    for (branch, rules, want) in [
        (
            Some(protected(r#"[{"context": "ci"}]"#)),
            none(),
            Some(true),
        ),
        (Some(protected("[]")), none(), Some(false)),
        (Some("{}".to_owned()), none(), Some(false)),
        (
            Some(protected("[]")),
            Some(rule("required_status_checks", r#"[{"context": "ci"}]"#)),
            Some(true),
        ),
        (
            Some(protected("[]")),
            Some(rule("workflows", r#"[{"path": "ci.yml"}]"#)),
            Some(true),
        ),
        (
            Some(protected("[]")),
            Some(rule("required_status_checks", "[]")),
            Some(false),
        ),
        (
            Some(protected("[]")),
            Some(rule("required_reviewers", r#"[{"id": 1}]"#)),
            Some(false),
        ),
        (Some(protected("[]")), None, None),
        (None, none(), None),
    ] {
        let shown = format!("{branch:?} {rules:?}");
        let (api, log) = serve(move |target| {
            let body = match target {
                "/repos/o/r/branches/release/1%202" => branch.clone(),
                "/repos/o/r/rules/branches/release/1%202?per_page=100" => rules.clone(),
                _ => None,
            };
            body.map(|text| Reply {
                body: text.into_bytes(),
                content_type: "application/json",
            })
        })
        .expect("serve");
        let got = github(&api, Some("t")).requires_check("release/1 2");
        assert_eq!(got.ok(), want, "{shown} {:?}", requests(&log));
    }
}

#[test]
fn auto_merge_is_only_turned_off_where_it_is_on() {
    for (auto_merge, off, graphql) in [("null", true, false), ("{}", false, true)] {
        let pull = format!(r#"{{"node_id":"PR_7","auto_merge":{auto_merge}}}"#);
        let (api, log) = serve(move |target| {
            (target == "/repos/o/r/pulls/7").then(|| Reply {
                body: pull.clone().into_bytes(),
                content_type: "application/json",
            })
        })
        .expect("serve");
        let got = github(&api, Some("t")).set_auto_merge(7, false);
        let asked = requests(&log);
        assert_eq!(got.is_ok(), off, "{got:?} {asked:?}");
        assert_eq!(
            asked.iter().any(|target| target.ends_with("/graphql")),
            graphql,
            "{asked:?}"
        );
    }
}
