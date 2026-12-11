use dx_test_scratch::{git, git_program, isolate_git, scratch};
use dx_testing::CommandExt as _;
use std::fs;
use std::path::Path;
use std::process::Command;

fn git_in(repo: &Path) -> Command {
    let mut cmd = Command::new(git_program());
    let _repo: &mut Command = cmd.arg("-C").arg(repo);
    cmd
}

#[test]
fn isolate_git_ignores_ambient_repos_and_config() {
    let dir = scratch("dx-isolate-git-").unwrap();
    let sandbox = dir.path().canonicalize().expect("canonical");
    let repo = sandbox.join("repo");
    fs::create_dir_all(&repo).expect("repo dir");
    let mut probe = git_in(&repo);
    let _probe_args: &mut Command = probe.args(["rev-parse", "--is-inside-work-tree"]);
    let _probe_sandbox = isolate_git(&mut probe, &sandbox);
    assert!(
        !probe.run_output().expect("git").status.success(),
        "not a repo"
    );
    let mut init = git_in(&repo);
    let _init_args: &mut Command = init.args(["init", "-q"]);
    let _init_sandbox = isolate_git(&mut init, &sandbox);
    assert!(init.run_status().expect("git").success());
    let mut list = git_in(&repo);
    let _list_args: &mut Command = list.args(["config", "--global", "--list"]);
    let _list_sandbox = isolate_git(&mut list, &sandbox);
    let out = list.run_output().expect("git");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "");
}

#[test]
fn isolate_git_drops_identity_and_date_overrides() {
    let sandbox = scratch("git-identity").unwrap();
    let root = sandbox.path().join("repo");
    fs::create_dir_all(&root).unwrap();
    let _init = git(&root, sandbox.path(), &["init", "-q"]).unwrap();
    let mut commit = git_in(&root);
    let _commit_args: &mut Command = commit.args([
        "-c",
        "user.name=dx",
        "-c",
        "user.email=dx@example.com",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "x",
    ]);
    for var in [
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
    ] {
        let _ambient: &mut Command = commit.env(var, "ambient");
    }
    let _commit_sandbox = isolate_git(&mut commit, sandbox.path());
    assert!(commit.run_status().unwrap().success());
    assert_eq!(
        git(
            &root,
            sandbox.path(),
            &["log", "-1", "--format=%an <%ae> %cn <%ce>"]
        )
        .unwrap(),
        "dx <dx@example.com> dx <dx@example.com>"
    );
}
