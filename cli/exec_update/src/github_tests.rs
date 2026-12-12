use super::*;

#[test]
fn a_pull_request_from_another_repository_is_marked_cross() {
    let own = serde_json::json!({"number": 4i32, "head": {"ref": "dx-update/cargo", "repo": {"full_name": "Owner/Repo"}}});
    let fork = serde_json::json!({"number": 5i32, "head": {"ref": "dx-update/cargo", "repo": {"full_name": "fork/Repo"}}});
    let gone =
        serde_json::json!({"number": 6i32, "head": {"ref": "dx-update/cargo", "repo": null}});
    assert_eq!(
        open_pr(&own, "owner/repo").map(|pr| (pr.number, pr.cross_repository)),
        Some((4, false))
    );
    assert_eq!(
        open_pr(&fork, "owner/repo").map(|pr| pr.cross_repository),
        Some(true)
    );
    assert_eq!(
        open_pr(&gone, "owner/repo").map(|pr| pr.cross_repository),
        Some(true)
    );
    assert_eq!(
        open_pr(&serde_json::json!({"number": 1i32}), "owner/repo"),
        None
    );
}

#[test]
fn a_missing_token_is_reported_before_any_request() {
    let github = GitHub {
        api: Api::new(
            &dx_testing::closed_port_url(),
            None,
            Path::new("."),
            Path::new("git"),
        )
        .with_repo("o/r"),
        git: PathBuf::from("git"),
        root: PathBuf::from("."),
    };
    let error = github.list_open("main").expect_err("no token");
    assert!(
        error.message().contains("GITHUB_TOKEN"),
        "{}",
        error.message()
    );
}
