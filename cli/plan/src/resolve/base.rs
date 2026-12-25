use super::{QueryRunner, merge_base, missing_base_shallow_error, shallow_clone};
use dx_process_core::capture;
use std::path::Path;

const DEFAULT_BRANCH_CANDIDATES: [&str; 4] = ["origin/main", "main", "origin/master", "master"];

fn git_text(runner: &dyn QueryRunner, workspace: &Path, args: &[&str]) -> Option<String> {
    let mut git_argv = vec![capture::git_program().to_string_lossy().into_owned()];
    git_argv.extend(args.iter().map(ToString::to_string));
    let result = runner.run_query(&git_argv, workspace).ok()?;
    let stdout = capture::git_stdout(result.code, result.stdout, result.stderr).ok()?;
    let text = String::from_utf8(stdout).ok()?;
    let text_second = text.trim();
    if text_second.is_empty() {
        None
    } else {
        Some(text_second.to_owned())
    }
}

fn resolves_to_commit(runner: &dyn QueryRunner, workspace: &Path, name: &str) -> bool {
    let spec = format!("{name}^{{commit}}");
    git_text(
        runner,
        workspace,
        &["rev-parse", "--verify", "--quiet", &spec],
    )
    .is_some()
}

fn require_work_tree(runner: &dyn QueryRunner, workspace: &Path) -> Result<(), String> {
    match git_text(runner, workspace, &["rev-parse", "--is-inside-work-tree"]).as_deref() {
        Some("true") => Ok(()),
        _ => Err(format!(
            "{} is not inside a git work tree; commit and changed-line checks compare against git history, so run them in a git checkout",
            workspace.display()
        )),
    }
}

fn default_branch(runner: &dyn QueryRunner, workspace: &Path) -> Result<String, String> {
    let head = git_text(
        runner,
        workspace,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    );
    let candidates = head.into_iter().chain(
        DEFAULT_BRANCH_CANDIDATES
            .iter()
            .map(|candidate| (*candidate).to_owned()),
    );
    for candidate in candidates {
        if resolves_to_commit(runner, workspace, &candidate) {
            return Ok(candidate);
        }
    }
    if shallow_clone(workspace) {
        return Err(missing_base_shallow_error());
    }
    Err(format!(
        "cannot find the default branch: tried origin/HEAD, {}",
        DEFAULT_BRANCH_CANDIDATES.join(", ")
    ))
}

#[inline]
pub fn base_commit(workspace: &Path, runner: &dyn QueryRunner) -> Result<String, String> {
    require_work_tree(runner, workspace)?;
    named_base(workspace, runner).map(|(_, base)| base)
}

#[inline]
pub fn named_base(workspace: &Path, runner: &dyn QueryRunner) -> Result<(String, String), String> {
    let git = capture::git_program().to_path_buf();
    let branch = default_branch(runner, workspace)?;
    let base =
        merge_base(&git, workspace, runner, &branch, "HEAD").map_err(|error| error.to_string())?;
    Ok((branch, base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::GitRunner;
    use dx_test_scratch::write;

    fn repo() -> dx_test_scratch::TempDir {
        let base = dx_testing::cached_tree("dx-plan-topic", |root| {
            dx_test_git::init_main(root, root);
            write(root, "a.txt", "a\n").unwrap();
            dx_test_git::commit_all(root, root, "base");
            drop(dx_test_git::git_ok(
                root,
                root,
                &["checkout", "--quiet", "-b", "topic"],
            ));
        });
        copied(base)
    }

    fn dev_repo() -> dx_test_scratch::TempDir {
        let base = dx_testing::cached_tree("dx-plan-dev", |root| {
            dx_test_git::init_branch(root, root, "dev");
            write(root, "x", "x").unwrap();
            dx_test_git::commit_all(root, root, "x");
        });
        copied(base)
    }

    fn copied(base: &Path) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-plan-");
        dx_testing::copy_tree(base, dir.path());
        dir
    }

    #[test]
    fn missing_default_branch_is_a_git_error() {
        let dir = dev_repo();
        let runner = GitRunner;
        assert_eq!(
            base_commit(dir.path(), &runner).unwrap_err(),
            format!(
                "cannot find the default branch: tried origin/HEAD, {}",
                DEFAULT_BRANCH_CANDIDATES.join(", ")
            )
        );
    }

    #[test]
    fn dangling_origin_head_falls_through_to_origin_main() {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_git::git_ok(
            root,
            root,
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        ));
        drop(dx_test_git::git_ok(
            root,
            root,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/master",
            ],
        ));
        let runner = GitRunner;
        let Ok((branch, _)) = named_base(root, &runner) else {
            panic!("expected a base");
        };
        assert_eq!(branch, "origin/main");
    }

    #[test]
    fn missing_default_branch_error_names_the_refs_tried() {
        let dir = dev_repo();
        let runner = GitRunner;
        let Err(message) = base_commit(dir.path(), &runner) else {
            panic!("expected a git error");
        };
        assert!(message.contains("origin/main"), "{message}");
    }

    #[test]
    fn missing_default_branch_in_a_shallow_clone_names_the_fix() {
        let dir = dev_repo();
        write(dir.path(), ".git/shallow", "").unwrap();
        let runner = GitRunner;
        let Err(message) = base_commit(dir.path(), &runner) else {
            panic!("expected a git error");
        };
        assert!(message.contains("shallow"), "{message}");
        assert!(message.contains("git fetch origin"), "{message}");
    }

    #[test]
    fn outside_git_says_so_instead_of_blaming_the_default_branch() {
        dx_test_git::pin_git();
        let dir = dx_test_scratch::tempdir("dx-plan-");
        let runner = GitRunner;
        let Err(message) = base_commit(dir.path(), &runner) else {
            panic!("expected a git error");
        };
        assert!(message.contains("not inside a git work tree"), "{message}");
    }
}
