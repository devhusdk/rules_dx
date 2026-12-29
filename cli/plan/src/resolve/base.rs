use super::{QueryRunner, git_exit_detail, merge_base, missing_base_shallow_error, shallow_clone};
use alloc::fmt;
use dx_error::ErrorKind;
use dx_process_core::capture::{self, DEFAULT_BRANCH_CANDIDATES};
use std::path::Path;

const NO_ANSWER_EXIT: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BaseError {
    Absent(String),
    Git(String),
}

impl fmt::Display for BaseError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Absent(ref message) | Self::Git(ref message) => f.write_str(message),
        }
    }
}

fn git_text(
    runner: &dyn QueryRunner,
    workspace: &Path,
    args: &[&str],
) -> Result<Option<String>, BaseError> {
    let verb = args.first().copied().unwrap_or_default();
    let failed = |detail: String| BaseError::Git(format!("git {verb} failed: {detail}"));
    let mut git_argv = vec![capture::git_program().to_string_lossy().into_owned()];
    git_argv.extend(args.iter().map(ToString::to_string));
    let result = runner
        .run_query(&git_argv, workspace)
        .map_err(|error| failed(error.to_string()))?;
    match result.code {
        Some(0i32) => {}
        Some(NO_ANSWER_EXIT) => return Ok(None),
        code => return Err(failed(git_exit_detail(&result.stderr, code))),
    }
    let text = String::from_utf8(result.stdout)
        .map_err(|error| failed(format!("output is not UTF-8: {error}")))?;
    let trimmed = text.trim();
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

fn resolves_to_commit(
    runner: &dyn QueryRunner,
    workspace: &Path,
    name: &str,
) -> Result<bool, BaseError> {
    let spec = format!("{name}^{{commit}}");
    git_text(
        runner,
        workspace,
        &["rev-parse", "--verify", "--quiet", &spec],
    )
    .map(|commit| commit.is_some())
}

fn require_work_tree(runner: &dyn QueryRunner, workspace: &Path) -> Result<(), BaseError> {
    match git_text(runner, workspace, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(Some(answer)) if answer == "true" => Ok(()),
        Err(error) if !capture::no_repository(workspace) => Err(error),
        _ => Err(BaseError::Absent(format!(
            "{} is not inside a git work tree; commit and changed-line checks compare against git history, so run them in a git checkout",
            workspace.display()
        ))),
    }
}

fn default_branch(runner: &dyn QueryRunner, workspace: &Path) -> Result<String, BaseError> {
    let head = git_text(
        runner,
        workspace,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    )?;
    let candidates = head.into_iter().chain(
        DEFAULT_BRANCH_CANDIDATES
            .iter()
            .map(|candidate| (*candidate).to_owned()),
    );
    for candidate in candidates {
        if resolves_to_commit(runner, workspace, &candidate)? {
            return Ok(candidate);
        }
    }
    if shallow_clone(workspace) {
        return Err(BaseError::Absent(missing_base_shallow_error()));
    }
    Err(BaseError::Absent(format!(
        "cannot find the default branch: tried origin/HEAD, {}",
        DEFAULT_BRANCH_CANDIDATES.join(", ")
    )))
}

#[inline]
pub fn base_commit(workspace: &Path, runner: &dyn QueryRunner) -> Result<String, BaseError> {
    require_work_tree(runner, workspace)?;
    named_base(workspace, runner).map(|(_, base)| base)
}

#[inline]
pub fn named_base(
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<(String, String), BaseError> {
    let git = capture::git_program().to_path_buf();
    let branch = default_branch(runner, workspace)?;
    let base = merge_base(&git, workspace, runner, &branch, "HEAD").map_err(|error| match error
        .kind()
    {
        ErrorKind::Infra => BaseError::Git(error.to_string()),
        _ => BaseError::Absent(error.to_string()),
    })?;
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
            base_commit(dir.path(), &runner).unwrap_err().to_string(),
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
        let message = message.to_string();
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
        let message = message.to_string();
        assert!(message.contains("shallow"), "{message}");
        assert!(message.contains("git fetch origin"), "{message}");
    }

    #[test]
    fn outside_git_says_so_instead_of_blaming_the_default_branch() {
        dx_test_git::pin_git();
        let dir = dx_test_scratch::tempdir("dx-plan-");
        let top = dir.path().ancestors().last().expect("a file system root");
        let Err(message) = base_commit(top, &GitRunner) else {
            panic!("expected a git error");
        };
        assert!(matches!(message, BaseError::Absent(_)), "{message:?}");
        let message = message.to_string();
        assert!(message.contains("not inside a git work tree"), "{message}");
    }

    #[test]
    fn a_repository_git_refuses_to_read_is_a_git_failure() {
        let dir = repo();
        write(dir.path(), ".git/config", "[").unwrap();
        let Err(error) = base_commit(dir.path(), &GitRunner) else {
            panic!("expected a git error");
        };
        assert!(matches!(error, BaseError::Git(_)), "{error:?}");
        let message = error.to_string();
        assert!(message.contains("bad config"), "{message}");
    }
}
