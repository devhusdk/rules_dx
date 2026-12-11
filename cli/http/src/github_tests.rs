use super::*;

#[test]
fn remotes_become_owner_and_name() {
    for remote in [
        "https://github.com/devhusdk/rules_dx.git",
        "https://github.com/devhusdk/rules_dx",
        "git@github.com:devhusdk/rules_dx.git",
        "ssh://git@github.com/devhusdk/rules_dx.git/",
        "https://x-access-token:t@github.com/devhusdk/rules_dx.git",
    ] {
        assert_eq!(
            repo_slug(remote).as_deref(),
            Some("devhusdk/rules_dx"),
            "{remote}"
        );
    }
    assert_eq!(repo_slug(""), None);
    assert_eq!(repo_slug("rules_dx"), None);
}

#[test]
fn the_graphql_endpoint_follows_the_api_endpoint() {
    assert_eq!(
        graphql_url("https://api.github.com"),
        "https://api.github.com/graphql"
    );
    assert_eq!(
        graphql_url("https://ghe.example/api/v3"),
        "https://ghe.example/api/graphql"
    );
}

#[test]
fn branch_names_are_escaped_per_segment() {
    assert_eq!(encode("main"), "main");
    assert_eq!(encode("a b&c"), "a%20b%26c");
    assert_eq!(
        encode_path("dx-update/bazel--rules_php"),
        "dx-update/bazel--rules_php"
    );
    assert_eq!(encode_path("dx-update/a b"), "dx-update/a%20b");
}

#[test]
fn urls_name_the_configured_repository() {
    let github = GitHub::new(
        "https://api.github.com/",
        None,
        Path::new("."),
        Path::new("git"),
    )
    .with_repo("owner/repo");
    assert_eq!(
        github.repo_url("/pulls").expect("url"),
        "https://api.github.com/repos/owner/repo/pulls"
    );
    assert_eq!(github.graphql_endpoint(), "https://api.github.com/graphql");
}

#[test]
fn a_missing_token_is_reported_before_any_request() {
    let github = GitHub::new("http://127.0.0.1:1", None, Path::new("."), Path::new("git"));
    let error = github
        .send(Method::Get, "http://127.0.0.1:1/x", None)
        .expect_err("no token");
    assert!(error.to_string().contains("GITHUB_TOKEN"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_failing_git_remote_lookup_reports_what_git_said() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dx_test_scratch::scratch("dx-http-").expect("tempdir");
    let git = dir.path().join("git");
    fs::write(
        &git,
        "#!/bin/sh\necho https://github.com/owner/repo.git\necho \"error: No such remote 'origin'\" >&2\nexit 2\n",
    )
    .expect("write fake git");
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).expect("chmod");
    let github = GitHub::new(DEFAULT_API, None, dir.path(), &git);
    let error = github.repo().expect_err("git failed");
    let text = error.to_string();
    assert!(text.contains("No such remote 'origin'"), "{text}");
    assert!(text.contains("GITHUB_REPOSITORY"), "{text}");
}
