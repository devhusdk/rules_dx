use super::harness::GHA_SHA;
use crate::test_support::Harness;
use crate::test_support::json_events;
use std::fs;

fn gha_commit_json() -> String {
    format!("{{\"sha\": \"{GHA_SHA}\", \"commit\": {{\"message\": \"v5\"}}}}")
}

fn gha_tag_offline_is_refused() {
    let harness = Harness::new("update-live-gha-tag");
    harness.write_source(
        ".github/workflows/ci.yml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n",
    );
    let (code, _, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        "v5",
        "--offline",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
}

fn gha_tag_resolves_and_widens_every_workflow() {
    let sha = GHA_SHA;
    let commit_json = gha_commit_json();
    let mut harness = Harness::new("update-live-gha-resolved");
    harness.write_source(
        ".github/workflows/ci.yml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n      - uses: actions/cache@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
    );
    harness.write_source(
        ".github/workflows/reusable.yaml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
    );
    harness.write_source("commit.json", &commit_json);
    harness.edit_commit_json = Some(harness.workspace.join("commit.json").display().to_string());
    let (code, out, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        "v5",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(err, "", "{err}");
    let widened =
        fs::read_to_string(harness.workspace.join(".github/workflows/ci.yml")).expect("workflow");
    assert!(
        widened.contains(&format!("actions/checkout@{sha}")),
        "{widened}"
    );
    assert!(widened.contains("actions/cache@bbbb"), "{widened}");
    assert!(
        widened.contains(&format!("actions/checkout@{sha} # v5")),
        "{widened}"
    );
    let widened_yaml =
        fs::read_to_string(harness.workspace.join(".github/workflows/reusable.yaml"))
            .expect("workflow");
    assert!(
        widened_yaml.contains(&format!("actions/checkout@{sha}")),
        "{widened_yaml}"
    );
    let events = json_events(&out);
    assert!(
        events.iter().any(|event| event["code"] == "update_widened"),
        "{out}"
    );
    assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
}

fn gha_tag_already_current_is_no_change() {
    let sha = GHA_SHA;
    let commit_json = gha_commit_json();
    let mut harness = Harness::new("update-live-gha-nochange");
    harness.write_source(
        ".github/workflows/ci.yml",
        &format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{sha} # v5\n"),
    );
    harness.write_source("commit.json", &commit_json);
    harness.edit_commit_json = Some(harness.workspace.join("commit.json").display().to_string());
    let (code, out, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        "v5",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(err, "", "{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".github/workflows/ci.yml")).expect("workflow"),
        format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{sha} # v5\n")
    );
    let events = json_events(&out);
    assert!(
        events
            .iter()
            .any(|event| event["code"] == "update_no_change"),
        "{out}"
    );
    assert_eq!(events.last().expect("finished")["exit_code"], 0i32);

    let (code_5, out_4, err_4) =
        harness.run(&["update", "github-actions:actions/checkout", "v5", "--apply"]);
    assert_eq!(code_5, 0i32, "{out_4}{err_4}");
    assert!(out_4.contains("no-change"), "{out_4}");
    assert!(err_4.is_empty(), "{err_4}");
}

fn gha_tag_failed_lookup_does_not_widen() {
    for (name, body) in [
        ("missing-file", None),
        ("invalid-json", Some("not json")),
        ("upstream-error", Some("{\"message\": \"Not Found\"}")),
        ("missing-sha", Some("{\"commit\": {}}")),
        ("invalid-sha", Some("{\"sha\": \"v5\"}")),
    ] {
        let mut harness = Harness::new(&format!("update-live-gha-fail-{name}"));
        harness.write_source(
            ".github/workflows/ci.yml",
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n",
        );
        match body {
            Some(body_inner) => {
                harness.write_source("commit.json", body_inner);
                harness.edit_commit_json =
                    Some(harness.workspace.join("commit.json").display().to_string());
            }
            None => {
                harness.edit_commit_json =
                    Some(harness.workspace.join("absent.json").display().to_string());
            }
        }
        let (code, out, err) =
            harness.run(&["update", "github-actions:actions/checkout", "v5", "--apply"]);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        assert!(err.contains("update_widen_failed"), "{name}: {err}");
        assert_eq!(
            fs::read_to_string(harness.workspace.join(".github/workflows/ci.yml"))
                .expect("workflow"),
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n",
            "{name}: failed lookup must not widen"
        );
    }
}

#[test]
fn live_github_tag_resolution_matrix() {
    gha_tag_offline_is_refused();
    gha_tag_resolves_and_widens_every_workflow();
    gha_tag_already_current_is_no_change();
    gha_tag_failed_lookup_does_not_widen();
}

#[test]
fn live_github_actions_widens_every_workflow_that_pins_the_action() {
    let harness = Harness::new("update-live-gha-every");
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    for name in ["ci.yml", "reusable.yaml"] {
        harness.write_source(
            &format!(".github/workflows/{name}"),
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n      - uses: actions/cache@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n",
        );
    }
    harness.write_source(
        ".github/workflows/update.yml",
        "jobs:\n  b:\n    steps:\n      - uses: bazel-contrib/setup-bazel@c5acdfb288317d0b5c0bbd7a396a3dc868bb0f86 # v0.19.0\n",
    );
    harness.write_source(".github/workflows/README.md", "not a workflow\n");
    let (code, out, err) =
        harness.run(&["update", "github-actions:actions/checkout", sha, "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(err.is_empty(), "{err}");
    assert!(
        out.contains(
            "widened github-actions:actions/checkout to aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa in \
             .github/workflows/ci.yml, .github/workflows/reusable.yaml"
        ),
        "{out}"
    );
    for name in ["ci.yml", "reusable.yaml"] {
        let widened =
            fs::read_to_string(harness.workspace.join(format!(".github/workflows/{name}")))
                .expect("workflow");
        assert!(
            widened.contains(&format!("actions/checkout@{sha} # v7")),
            "{widened}"
        );
        assert!(widened.contains("actions/cache@bbbb"), "{widened}");
    }
    let untouched = fs::read_to_string(harness.workspace.join(".github/workflows/update.yml"))
        .expect("workflow");
    assert!(untouched.contains("setup-bazel"), "{untouched}");
}

#[test]
fn live_github_actions_fails_closed_and_writes_no_workflow() {
    let sha = "cccccccccccccccccccccccccccccccccccccccc";
    let cases = [
        (
            "ambiguous",
            vec![(
                "ci.yml",
                vec![
                    "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n",
                    "      - uses: actions/checkout@2222222222222222222222222222222222222222\n",
                ],
            )],
            "ambiguous requirement",
        ),
        (
            "unpinned",
            vec![(
                "ci.yml",
                vec![
                    "jobs:\n  b:\n    steps:\n      - uses: bazel-contrib/setup-bazel@cccccccccccccccccccccccccccccccccccccccc # v0.19.0\n",
                ],
            )],
            "no declared requirement",
        ),
        (
            "malformed",
            vec![
                (
                    "a.yml",
                    vec![
                        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n",
                    ],
                ),
                ("b.yml", vec!["jobs: [\n"]),
            ],
            "not valid YAML",
        ),
        (
            "aliased",
            vec![
                (
                    "a.yml",
                    vec![
                        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@1111111111111111111111111111111111111111\n",
                    ],
                ),
                (
                    "b.yml",
                    vec!["x: &s\n  - uses: actions/checkout@v1\njobs:\n  b:\n    steps: *s\n"],
                ),
            ],
            "aliases or merge keys",
        ),
        (
            "no-workflows",
            vec![("README.md", vec!["not a workflow\n"])],
            "no declared requirement",
        ),
    ];
    for (name, workflows, expected) in cases {
        let harness = Harness::new(&format!("update-live-gha-{name}"));
        for workflow in &workflows {
            harness.write_source(
                &format!(".github/workflows/{}", workflow.0),
                &workflow.1.concat(),
            );
        }
        let (code, _, err) =
            harness.run(&["update", "github-actions:actions/checkout", sha, "--apply"]);
        assert_eq!(code, 1i32, "{name}: {err}");
        assert!(err.contains("update_widen_failed"), "{name}: {err}");
        assert!(err.contains(expected), "{name}: {err}");
        assert!(err.contains(".github/workflows"), "{name}: {err}");
        for workflow in &workflows {
            let text = fs::read_to_string(
                harness
                    .workspace
                    .join(format!(".github/workflows/{}", workflow.0)),
            )
            .expect("workflow");
            assert_eq!(&text, &workflow.1.concat(), "{name} must widen nothing");
        }
    }
    let missing = Harness::new("update-live-gha-missing-dir");
    missing.write_source(".bazelversion", "9.2.0\n");
    let (code, _, err) =
        missing.run(&["update", "github-actions:actions/checkout", sha, "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("cannot list .github/workflows"), "{err}");
}
