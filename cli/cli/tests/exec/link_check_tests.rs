use super::test_support::Harness;
use dx_exec_quality_testing::{online_link_request, serve_links};
use dx_plan::plan::LINK_REQUEST_OUTPUT_GROUP;
use dx_testing::cli;
use serde_json::json;
use std::fs;
use std::path;
use std::path::Path;

fn link_request_bep(request: &Path) -> Vec<String> {
    vec![
        json!({
            "id": {"namedSet": {"id": "0"}},
            "namedSetOfFiles": {"files": [{"uri": format!("file://{}", request.display())}]},
        })
        .to_string(),
        json!({
            "id": {"targetCompleted": {"label": "//docs:readme"}},
            "completed": {
                "success": true,
                "outputGroup": [
                    {"name": LINK_REQUEST_OUTPUT_GROUP, "fileSets": [{"id": "0"}]},
                ],
            },
        })
        .to_string(),
    ]
}

#[test]
fn lint_online_reports_a_broken_link_from_the_build_events() {
    let lychee =
        path::absolute(dx_testing::env_file("DX_TEST_LYCHEE")).expect("absolute lychee path");
    let base = serve_links();
    let mut harness = Harness::new("lint-online");
    harness.write_source(
        "docs/README.md",
        &format!("# Links\n\n[up]({base}/ok)\n\n[gone]({base}/missing)\n"),
    );
    let request = harness.temp.join("readme-request.json");
    fs::write(&request, online_link_request(&lychee)).unwrap();
    harness.raw_bep = Some(link_request_bep(&request));
    harness
        .query
        .script_info(&format!("{}\n", harness.workspace.display()));
    let (code, stdout, stderr) = harness.run(&["lint", "--online", "--output=json"]);
    assert_ne!(code, 0i32, "{stdout}\n{stderr}");
    assert!(
        stdout.contains(&format!("{base}/missing")),
        "{stdout}\n{stderr}"
    );
    assert!(
        !stdout.contains(&format!("{base}/ok")),
        "{stdout}\n{stderr}"
    );
    assert!(
        harness
            .query
            .info_calls
            .borrow()
            .iter()
            .any(|argv| argv.ends_with(&["info".to_owned(), "execution_root".to_owned()])),
        "{stdout}\n{stderr}"
    );
}

#[test]
fn lint_without_online_leaves_the_link_requests_alone() {
    let mut harness = Harness::new("lint-offline");
    let request = harness.temp.join("readme-request.json");
    fs::write(&request, b"{").unwrap();
    harness.raw_bep = Some(link_request_bep(&request));
    let (_, stdout, stderr) = harness.run(&["lint", "--output=json"]);
    assert!(!stdout.contains("link check"), "{stdout}\n{stderr}");
    assert!(!stderr.contains("link check"), "{stdout}\n{stderr}");
}

fn assert_incomplete_link_check(harness: &Harness, problem: &str) {
    let (code, stdout, stderr) = harness.run(&["lint", "--online", "--output=json"]);
    assert_eq!(code, 1i32, "{stdout}\n{stderr}");
    let events = cli::json_events(&stdout);
    let error = cli::event(&events, "error");
    assert_eq!(error["code"], "incomplete_results", "{stdout}");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains(problem)),
        "{stdout}"
    );
    assert_eq!(
        cli::event(&events, "command_finished")["results_complete"],
        false,
        "{stdout}"
    );
    let (text_code, text_stdout, text_stderr) = harness.run(&["lint", "--online", "--output=text"]);
    assert_eq!(text_code, 1i32, "{text_stdout}\n{text_stderr}");
    assert!(text_stderr.contains(problem), "{text_stderr}");
    assert!(!text_stderr.contains("no findings"), "{text_stderr}");
}

#[test]
fn lint_online_fails_when_the_link_checker_cannot_run() {
    let mut harness = Harness::new("lint-online-no-lychee");
    harness.write_source("docs/README.md", "# Links\n");
    let request = harness.temp.join("readme-request.json");
    let missing = harness.temp.join("no-such-lychee");
    fs::write(&request, online_link_request(&missing)).unwrap();
    harness.raw_bep = Some(link_request_bep(&request));
    harness
        .query
        .script_info(&format!("{}\n", harness.workspace.display()));
    assert_incomplete_link_check(&harness, "lychee: spawn: ");
}

#[test]
fn lint_online_fails_when_bazel_does_not_name_its_roots() {
    let mut harness = Harness::new("lint-online-no-roots");
    let request = harness.temp.join("readme-request.json");
    fs::write(&request, online_link_request(Path::new("lychee"))).unwrap();
    harness.raw_bep = Some(link_request_bep(&request));
    harness.query.script_info("");
    assert_incomplete_link_check(&harness, "link check could not locate Bazel's roots");
}
