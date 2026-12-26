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
    assert_eq!(
        github.url_of("other/tool", "/releases"),
        "https://api.github.com/repos/other/tool/releases"
    );
    assert_eq!(github.graphql_endpoint(), "https://api.github.com/graphql");
}

#[test]
fn a_missing_token_is_reported_before_any_request() {
    let closed = dx_testing::closed_port_url();
    let github = GitHub::new(&closed, None, Path::new("."), Path::new("git"));
    let error = github
        .send(Method::Get, &format!("{closed}/x"), None)
        .expect_err("no token");
    assert!(error.to_string().contains("GITHUB_TOKEN"), "{error}");
}

#[test]
fn a_failing_git_remote_lookup_reports_what_git_said() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let git = dx_testing::stub_tool(dir.path(), "no-such-remote");
    let github = GitHub::new(DEFAULT_API, None, dir.path(), &git);
    let error = github.repo().expect_err("git failed");
    let text = error.to_string();
    assert!(text.contains("No such remote 'origin'"), "{text}");
    assert!(text.contains("GITHUB_REPOSITORY"), "{text}");
}

#[test]
fn the_repository_comes_from_the_origin_remote_and_is_asked_once() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let git = dx_testing::sidecar_tool(dir.path(), "git@github.com:owner/repo.git\n", "", 0);
    let github = GitHub::new(DEFAULT_API, None, dir.path(), &git);
    for path in ["/pulls", "/issues"] {
        assert_eq!(
            github.repo_url(path),
            Ok(format!("https://api.github.com/repos/owner/repo{path}"))
        );
    }
    assert_eq!(
        dx_testing::read(&git.with_extension("args")),
        "remote\nget-url\norigin\n"
    );
}

#[test]
fn an_origin_that_names_no_repository_asks_for_the_variable() {
    let dir = dx_test_scratch::tempdir("dx-http-");
    let git = dx_testing::sidecar_tool(dir.path(), "elsewhere\n", "", 0);
    let error = GitHub::new(DEFAULT_API, None, dir.path(), &git)
        .repo()
        .expect_err("no owner");
    assert!(error.to_string().contains("GITHUB_REPOSITORY"), "{error}");
}
