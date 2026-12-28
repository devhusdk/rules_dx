use crate::scaffold::plan::plan_init_files;
use crate::scaffold::plan::{Deployments, RELEASE_CALLER, plan_init_files_at};
use crate::scaffold::workflow::CONSUMER_WORKFLOW_OWNER;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_PATH;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_PIN;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_REPO;
use crate::scaffold::workflow::CiProvider;
use crate::scaffold::workflow::detect_default_branch;
use crate::scaffold::workflow::pick_default_branch;
use crate::scaffold::workflow::remote_is_gitlab;
use crate::scaffold::workflow::render_consumer_caller;
use crate::scaffold::workflow::render_gitlab_caller;
use dx_module_bazel::RULES_DX;
use std::fs;
use std::path::Path;

#[test]
fn init_plans_every_file() {
    let paths: Vec<String> = plan_init_files("demo")
        .expect("init plans")
        .into_iter()
        .map(|file| file.path)
        .collect();
    let mut want = [
        ".bazelversion",
        ".devcontainer/devcontainer.json",
        "REPO.bazel",
        ".gitattributes",
        ".envrc",
        ".vscode/settings.json",
        ".vscode/extensions.json",
        ".github/workflows/ci.yml",
        ".github/workflows/dx-update.yml",
        ".github/workflows/release.yml",
    ];
    want.sort_unstable();
    let mut got: Vec<&str> = paths.iter().map(String::as_str).collect();
    got.sort_unstable();
    assert_eq!(got, want);
}

fn paths_for(ci: CiProvider) -> Vec<String> {
    let scratch = dx_test_scratch::tempdir("dx-adopt-ci-");
    let files = plan_init_files_at(scratch.path(), "demo", Some(ci), Deployments::InBuildFiles)
        .expect("plans");
    scratch.close().expect("cleanup");
    files.into_iter().map(|file| file.path).collect()
}

#[test]
fn gitlab_init_writes_one_ci_file_that_includes_the_pinned_template() {
    let paths = paths_for(CiProvider::Gitlab);
    assert!(paths.contains(&".gitlab-ci.yml".to_owned()));
    assert!(!paths.iter().any(|item| item.starts_with(".github/")));
    let caller = render_gitlab_caller(RULES_DX);
    assert!(caller.contains(&format!(
        "- remote: https://raw.githubusercontent.com/devhusdk/rules_dx/{CONSUMER_WORKFLOW_PIN}/ci/gitlab/dx.gitlab-ci.yml\n"
    )));
}

#[test]
fn ci_callers_pass_on_the_name_the_workspace_gives_rules_dx() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-ci-repo-name-");
    let root = scratch.path();
    let callers = |repo: &str, repo_name: &str| -> Vec<String> {
        fs::write(
            root.join("BUILD.bazel"),
            format!(
                "load(\"@{repo}//deploy:defs.bzl\", \"deployment\")\n\ndeployment(name = \"npm\")\n"
            ),
        )
        .expect("build file");
        fs::write(
            root.join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"0.0.0\"{repo_name})\n"),
        )
        .expect("module file");
        [
            (CiProvider::Github, ".github/workflows/ci.yml"),
            (CiProvider::Github, RELEASE_CALLER),
            (CiProvider::Gitlab, ".gitlab-ci.yml"),
        ]
        .into_iter()
        .map(|(ci, path)| {
            plan_init_files_at(root, "demo", Some(ci), Deployments::InBuildFiles)
                .expect("plans")
                .into_iter()
                .find(|file| file.path == path)
                .expect(path)
                .content
        })
        .collect()
    };
    let own = callers(RULES_DX, "");
    let renamed = callers("dx", ", repo_name = \"dx\"");
    let input = "      rules_dx_repo: \"dx\"\n";
    for ((plain, named), added) in
        own.iter()
            .zip(&renamed)
            .zip([input, input, &format!("    inputs:\n{input}")])
    {
        assert_eq!(&named.replacen(added, "", 1), plain);
        assert_ne!(named, plain);
    }
    scratch.close().expect("cleanup");
}

fn plans_release(root: &Path, deployments: Deployments) -> bool {
    plan_init_files_at(root, "demo", Some(CiProvider::Github), deployments)
        .expect("plans")
        .iter()
        .any(|file| file.path == RELEASE_CALLER)
}

#[test]
fn before_a_graph_exists_a_loaded_deployment_call_brings_the_release_caller() {
    for (build, want) in [
        ("", false),
        ("cross_deployment(name = \"x\")\n", false),
        (
            "load(\"@rules_dx//deploy:defs.bzl\", \"deployment\")\n\ndeployment(name = \"npm\")\n",
            true,
        ),
        (
            "load(\"@rules_dx//deploy:defs.bzl\", \"consumer_archive\", \"resources\")\n\nconsumer_archive(name = \"a\")\n\nresources(name = \"b\")\n",
            false,
        ),
        (
            "load(\"@rules_dx//deploy:defs.bzl\", \"npm_deploy\")\n\nnpm_deploy(name = \"npm\")\n",
            true,
        ),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-adopt-release-gate-");
        dx_test_scratch::write(scratch.path(), "BUILD.bazel", build).expect("build file");
        assert_eq!(
            plans_release(scratch.path(), Deployments::InBuildFiles),
            want,
            "{build}"
        );
        for (known, planned) in [(Deployments::Present, true), (Deployments::Absent, false)] {
            assert_eq!(plans_release(scratch.path(), known), planned, "{build}");
        }
        dx_test_scratch::write(scratch.path(), RELEASE_CALLER, "on: push\n").expect("caller");
        assert!(
            plans_release(scratch.path(), Deployments::Absent),
            "{build}"
        );
        scratch.close().expect("cleanup");
    }
}

#[test]
fn no_ci_writes_no_ci_file() {
    let paths = paths_for(CiProvider::None);
    assert!(
        !paths
            .iter()
            .any(|item| item.starts_with(".github/") || item == ".gitlab-ci.yml")
    );
}

#[test]
fn detection_prefers_the_ci_file_the_repo_has() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-detect-");
    let root = scratch.path();
    assert_eq!(CiProvider::detect(root), CiProvider::Github);
    dx_test_git::init_main(root, root);
    let url = "https://gitlab.com/acme/app.git";
    let _remote = dx_test_git::git_ok(root, root, &["remote", "add", "origin", url]);
    assert_eq!(CiProvider::detect(root), CiProvider::Gitlab);
    let below = root.join("below");
    fs::create_dir_all(&below).expect("below");
    assert_eq!(CiProvider::detect(&below), CiProvider::Gitlab);
    dx_testing::write(&root.join(".github/workflows/ci.yml"), "");
    assert_eq!(CiProvider::detect(root), CiProvider::Github);
    fs::write(root.join(".gitlab-ci.yml"), "").expect("gitlab");
    assert_eq!(CiProvider::detect(root), CiProvider::Gitlab);
    scratch.close().expect("cleanup");
}

#[test]
fn only_a_gitlab_host_means_gitlab() {
    for url in [
        "https://gitlab.com/acme/app.git",
        "git@gitlab.example.com:acme/app.git",
        "ssh://git@gitlab.internal:2222/acme/app.git",
    ] {
        assert!(remote_is_gitlab(url), "{url}");
    }
    for url in [
        "git@github.com:acme/gitlab-sync.git",
        "https://github.com/gitlab/app.git",
        "/srv/gitlab/app.git",
        "",
    ] {
        assert!(!remote_is_gitlab(url), "{url}");
    }
}

#[test]
fn release_workflow_calls_the_pinned_reusable_release() {
    let files = plan_init_files("demo").expect("init plans");
    let file = files
        .iter()
        .find(|file| file.path == RELEASE_CALLER)
        .expect("release scaffold");
    let uses = format!(
        "uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/.github/workflows/reusable-release.yml@{CONSUMER_WORKFLOW_PIN}"
    );
    for want in [
        "tags: ['v*']",
        "workflow_dispatch:",
        "deployables: ${{ inputs.deployables }}",
        "publish:",
        "default: false",
        "github.event_name != 'workflow_dispatch' || inputs.publish",
        uses.as_str(),
        "secrets:\n      CLOUDFLARE_API_TOKEN: ${{ secrets.CLOUDFLARE_API_TOKEN }}\n",
        "id-token: write",
        "attestations: write",
    ] {
        assert!(file.content.contains(want), "missing {want}");
    }
}

#[test]
fn dx_update_workflow_is_generic() {
    let files = plan_init_files("demo").expect("init plans");
    let file = files
        .iter()
        .find(|file| file.path == ".github/workflows/dx-update.yml")
        .expect("dx-update scaffold");
    for want in [
        "cron: \"0 4 * * *\"",
        "workflow_dispatch",
        "contents: write",
        "pull-requests: write",
        "bazel run @rules_dx//dx/launch:dx -- update --pr",
        "DX_UPDATE_APP_ID",
        "DX_UPDATE_APP_PRIVATE_KEY",
        "::warning::",
    ] {
        assert!(file.content.contains(want), "missing {want}");
    }
    for banned in ["./.github/actions", "BUILDBUDDY"] {
        assert!(!file.content.contains(banned), "found {banned}");
    }
}

#[test]
fn default_branch_prefers_what_the_repository_has_over_a_guess() {
    let pick = |known: Option<&str>, current: Option<&str>, configured: Option<&str>| {
        let owned = |name: Option<&str>| name.map(str::to_owned);
        let branch = pick_default_branch(owned(known), || owned(current), || owned(configured));
        (branch.name, branch.guessed)
    };
    for (known, current, configured, name, guessed) in [
        (Some("trunk"), Some("topic"), Some("dev"), "trunk", false),
        (Some("a b"), Some("master"), Some("dev"), "master", false),
        (None, Some("topic"), Some("dev"), "topic", true),
        (None, None, Some("dev"), "dev", true),
        (Some("a b"), None, Some(""), "main", true),
    ] {
        assert_eq!(
            pick(known, current, configured),
            (name.to_owned(), guessed),
            "{known:?} {current:?} {configured:?}"
        );
    }
}

#[test]
fn detects_the_branch_a_repository_has() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-branch-");
    let dir = scratch.path();
    dx_test_git::init_main(dir, dir);
    let git = |args: &[&str]| dx_test_git::git_ok(dir, dir, args);
    drop(git(&["config", "init.defaultBranch", "trunk"]));
    drop(git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/gone",
    ]));
    drop(git(&["commit", "--quiet", "--allow-empty", "-m", "first"]));
    drop(git(&["branch", "--move", "master"]));
    drop(git(&["switch", "--quiet", "-c", "topic"]));
    assert_eq!(detect_default_branch(dir).name, "master");
    drop(git(&["branch", "--delete", "master"]));
    assert_eq!(detect_default_branch(dir).name, "topic");
    drop(git(&["switch", "--quiet", "--detach"]));
    assert_eq!(detect_default_branch(dir).name, "trunk");
    scratch.close().expect("cleanup");
    assert_eq!(
        detect_default_branch(Path::new("/nonexistent-dx-dir")).name,
        "main"
    );
}

#[test]
fn caller_leaves_reusable_defaults_out() {
    let caller = render_consumer_caller();
    assert!(!caller.contains("platforms:"), "{caller}");
}

#[test]
fn generated_caller_carries_the_required_inputs_permissions_and_secrets() {
    let caller = render_consumer_caller();
    let pin_ok = CONSUMER_WORKFLOW_PIN.len() == 40
        && CONSUMER_WORKFLOW_PIN
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch));
    assert!(pin_ok, "caller must pin a full lowercase commit SHA");
    assert!(
        caller.contains(&format!(
            "uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{CONSUMER_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}"
        )),
        "{caller}"
    );
    for required in [
        "merge_group:\n    types: [checks_requested]",
        "with:\n      remote_cache: ${{ vars.DX_REMOTE_CACHE }}\n      deploy_dry_run: true",
        "secrets:\n      BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}",
        "permissions:",
        "actions: read",
        "contents: read",
        "pull-requests: write",
    ] {
        assert!(
            caller.contains(required),
            "caller lacks {required}: {caller}"
        );
    }
    assert!(
        !caller.contains("  checks: "),
        "caller grants checks: {caller}"
    );
    assert!(!caller.contains("<reviewed-commit>"), "{caller}");
}
