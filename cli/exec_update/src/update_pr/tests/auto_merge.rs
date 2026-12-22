use super::fixtures::fixture_failing;
use crate::update_pr::auto_merge::write_plan;
use std::fs;

const OPEN: &str = r#"[
    {"number": 3, "headRefName": "dx-update/cargo", "headRefOid": "c3"},
    {"number": 4, "headRefName": "dx-update/npm", "headRefOid": "c4"},
    {"number": 5, "headRefName": "locks/refresh", "headRefOid": "c5"},
    {"number": 6, "headRefName": "dx-update/pins", "headRefOid": "c6", "isCrossRepository": true}
]"#;

#[test]
fn only_a_named_pull_request_no_check_guards_is_handed_to_the_tests() {
    let cargo = r#"{"number":3,"sha":"c3"}"#;
    let locks = r#"{"number":5,"sha":"c5"}"#;
    let both = format!("{cargo},{locks}");
    for (branches, required, fail, planned, merges, problem) in [
        (
            &["dx-update/cargo", "locks/refresh"][..],
            false,
            None,
            both.as_str(),
            &[(3u64, false), (5, false)][..],
            "",
        ),
        (
            &["dx-update/cargo", "locks/refresh"],
            true,
            None,
            "",
            &[(3, true), (5, true)],
            "",
        ),
        (
            &["locks/refresh"],
            false,
            Some(("checks", "GitHub answered 403")),
            "",
            &[(5, false)],
            "GitHub answered 403",
        ),
        (
            &["locks/refresh"],
            true,
            Some(("merge", "Auto merge is not allowed")),
            "",
            &[(5, true)],
            "Auto merge is not allowed",
        ),
        (
            &["dx-update/pins", "dx-update/cargo"],
            false,
            None,
            cargo,
            &[(3, false)],
            "dx-update/pins has no open pull request into main",
        ),
        (
            &["locks/refresh"],
            false,
            Some(("list", "GitHub answered 502")),
            "",
            &[],
            "GitHub answered 502",
        ),
    ] {
        let shown = format!("{branches:?} {required} {fail:?}");
        let fx = fixture_failing(OPEN, None, fail);
        fx.requires_check.set(required);
        let output = fx.work.join("output");
        fs::write(&output, "before=1\n").expect("write");
        let named: Vec<String> = branches.iter().map(|&name| name.to_owned()).collect();
        let result = write_plan(&fx.tools, "main", &named, &output);
        let lines = if planned.is_empty() {
            String::new()
        } else {
            format!("prs=[{planned}]\n")
        };
        assert_eq!(
            dx_testing::read(&output),
            format!("before=1\n{lines}"),
            "{shown}"
        );
        assert_eq!(fx.merges(), merges, "{shown}");
        match result {
            Ok(()) => assert_eq!(problem, "", "{shown}"),
            Err(error) => {
                assert!(!problem.is_empty(), "{shown}: {error}");
                assert!(error.message().contains(problem), "{shown}: {error}");
            }
        }
    }
}
