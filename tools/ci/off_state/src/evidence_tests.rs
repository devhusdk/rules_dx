use std::path::Path;

use dx_http::github::GitHub;
use dx_http::{Client, Settings};
use dx_testing::http::{Reply, serve};
use serde_json::{Value, json};

use super::{claims, problems};

fn reply(target: &str) -> Option<Value> {
    Some(match target {
        "/repos/o/r/issues/1" => json!({"state": "open"}),
        "/repos/o/r/issues/2" => json!({"state": "closed"}),
        "/repos/up/tool/releases?per_page=100" => json!([
            {"tag_name": "Release_1_10_0", "assets": [{"name": "Tool-1.10.0-Windows-ARM64.zip"}]},
            {"tag_name": "Release_1_9_0", "assets": [{"name": "tool-1.9.0-linux-x86_64.zip"}]},
            {"tag_name": "Release_1_8_0", "assets": [{"name": "tool-1.8.0-macos-arm64.zip"}]},
        ]),
        "/pypi/wheel/json" => json!({"releases": {
            "2.0": [{"filename": "wheel-2.0-win_arm64.whl"}],
            "3.0": [{"filename": "wheel-3.0-win_amd64.whl"}],
            "3.1rc1": [],
        }}),
        "/pypi/broken/json" => json!({"releases": {"1.0": [{}]}}),
        _ => return None,
    })
}

fn check(manifest: Value, platforms: &Value) -> Result<Vec<String>, String> {
    let (url, _) = serve(|target| {
        Some(Reply {
            body: reply(target)?.to_string().into_bytes(),
            content_type: "application/json",
        })
    })
    .expect("serve");
    let github =
        GitHub::new(&url, Some("t".to_owned()), Path::new("."), Path::new("git")).with_repo("o/r");
    let client = Client::new(Settings {
        https_only: false,
        ..Settings::default()
    })
    .expect("a client");
    problems(&github, &client, &url, claims(&[manifest], platforms)?)
        .map(|found| found.iter().map(|line| line.replace(&url, "URL")).collect())
}

fn upstream(package: &str, version: &str, mark: &str) -> Value {
    json!({"upstream": {"package": package, "version": version, "platform": ["other", mark]}})
}

#[test]
fn a_limit_ends_when_its_evidence_does() {
    for (evidence, expected) in [
        (json!({"vendor": "https://example.com"}), None),
        (json!({"ours": 1}), None),
        (
            json!({"ours": 2}),
            Some("#2 is closed, but it is the reason for USER"),
        ),
        (upstream("github/up/tool", "1.9.0", "linux-arm64"), None),
        (upstream("github/up/tool", "1.9.0", "macos-arm64"), None),
        (
            upstream("github/up/tool", "1.9.0", "windows-arm64"),
            Some(
                "github/up/tool Release_1_10_0 ships Tool-1.10.0-Windows-ARM64.zip, so the limit of USER may be over",
            ),
        ),
        (upstream("pypi/wheel", "3.0", "win_arm64"), None),
        (
            upstream("pypi/wheel", "2.0", "win_arm64"),
            Some("pypi/wheel 2.0 ships wheel-2.0-win_arm64.whl, so the limit of USER may be over"),
        ),
        (
            upstream("pypi/wheel", "2.5", "win_arm64"),
            Some("pypi/wheel lists no release 2.5, but it is the evidence for USER"),
        ),
        (
            upstream("pypi/broken", "1.0", "win_arm64"),
            Some("USER: URL/pypi/broken/json: a file has no filename"),
        ),
    ] {
        for (user, manifest) in [
            (
                "go on windows_arm64",
                json!({"name": "go", "evidence": {"windows_arm64": evidence}}),
            ),
            (
                "go_fuzz",
                json!({"name": "go", "limits": {"go_fuzz": {"evidence": evidence}, "go_flag": {}}}),
            ),
        ] {
            let want: Vec<String> = expected
                .iter()
                .map(|line| line.replace("USER", user))
                .collect();
            assert_eq!(check(manifest, &json!({})), Ok(want), "{evidence}");
        }
    }
}

#[test]
fn a_platform_without_support_ends_with_its_issue() {
    for (issue, expected) in [
        (1, vec![]),
        (
            2,
            vec!["#2 is closed, but it is the reason for the platform intel".to_owned()],
        ),
    ] {
        let platforms = json!({"platforms": {"intel": {"issue": issue}, "arm": {}}});
        assert_eq!(check(json!({"name": "go"}), &platforms), Ok(expected));
    }
}

#[test]
fn a_registry_that_does_not_answer_is_a_problem() {
    let manifest = json!({"name": "go", "limits": {
        "go_a": {"evidence": upstream("pypi/gone", "1.0", "arm64")},
        "go_b": {"evidence": upstream("github/up/gone", "1.0", "arm64")},
    }});
    let found = check(manifest, &json!({})).expect("the other claims are still checked");
    let [pypi, github] = found.as_slice() else {
        panic!("{found:?}");
    };
    assert!(pypi.starts_with("go_a: ") && pypi.contains("404"), "{pypi}");
    assert!(
        github.starts_with("go_b: ") && github.contains("404"),
        "{github}"
    );
}

#[test]
fn evidence_that_says_nothing_is_an_error() {
    for evidence in [
        json!({}),
        json!({"ours": "soon"}),
        json!({"upstream": {"package": "pypi/a", "version": "1", "platform": []}}),
        json!({"upstream": {"package": "pypi/a", "platform": ["arm64"]}}),
    ] {
        let manifest = json!({"name": "go", "evidence": {"linux_arm64": evidence}});
        assert!(claims(&[manifest], &json!({})).is_err(), "{evidence}");
    }
}
