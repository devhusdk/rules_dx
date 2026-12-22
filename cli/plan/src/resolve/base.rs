use super::{QueryRunner, ResolveError, merge_base, missing_base_shallow_error, shallow_clone};
use dx_process_core::capture;
use std::path::Path;

const DEFAULT_BRANCH_CANDIDATES: [&str; 4] = ["origin/main", "main", "origin/master", "master"];

#[derive(Debug)]
pub enum PlanError {
    Git(String),
    Resolve(ResolveError),
}

impl From<ResolveError> for PlanError {
    #[inline]
    fn from(error: ResolveError) -> Self {
        Self::Resolve(error)
    }
}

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

fn require_work_tree(runner: &dyn QueryRunner, workspace: &Path) -> Result<(), PlanError> {
    match git_text(runner, workspace, &["rev-parse", "--is-inside-work-tree"]).as_deref() {
        Some("true") => Ok(()),
        _ => Err(PlanError::Git(format!(
            "{} is not inside a git work tree; commit and changed-line checks compare against git history, so run them in a git checkout",
            workspace.display()
        ))),
    }
}

#[inline]
#[must_use]
pub fn base_expected(workspace: &Path) -> bool {
    shallow_clone(workspace) || matches!(configured_base(workspace), Ok(Some(_)))
}

fn configured_base(workspace: &Path) -> Result<Option<String>, PlanError> {
    Ok(git_config(workspace)?.base)
}

fn git_config(workspace: &Path) -> Result<dx_config::GitConfig, PlanError> {
    match dx_config::load(workspace) {
        Ok(config) => Ok(config.map(|loaded| loaded.git).unwrap_or_default()),
        Err(problem) => Err(PlanError::Resolve(ResolveError::Config {
            message: problem.to_string(),
        })),
    }
}

fn base_branch(runner: &dyn QueryRunner, workspace: &Path) -> Result<String, PlanError> {
    let Some(name) = configured_base(workspace)? else {
        return default_branch(runner, workspace);
    };
    if resolves_to_commit(runner, workspace, &name) {
        return Ok(name);
    }
    if shallow_clone(workspace) {
        return Err(PlanError::Git(missing_base_shallow_error()));
    }
    Err(PlanError::Git(format!(
        "dx.toml [git] base {name:?} does not name a commit"
    )))
}

fn default_branch(runner: &dyn QueryRunner, workspace: &Path) -> Result<String, PlanError> {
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
        return Err(PlanError::Git(missing_base_shallow_error()));
    }
    Err(PlanError::Git(format!(
        "cannot find the default branch: tried origin/HEAD, {}",
        DEFAULT_BRANCH_CANDIDATES.join(", ")
    )))
}

#[inline]
pub fn base_commit(workspace: &Path, runner: &dyn QueryRunner) -> Result<String, PlanError> {
    require_work_tree(runner, workspace)?;
    named_base(workspace, runner).map(|(_, base)| base)
}

#[inline]
pub fn named_base(
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<(String, String), PlanError> {
    let git = capture::git_program().to_path_buf();
    let branch = base_branch(runner, workspace)?;
    let base = merge_base(&git, workspace, runner, &branch, "HEAD")
        .map_err(|error| PlanError::Git(error.to_string()))?;
    Ok((branch, base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::QueryResult;
    use dx_test_scratch::write;
    use dx_testing::CommandExt as _;
    use std::io;
    use std::process::Command as Process;

    struct GitRunner;

    impl QueryRunner for GitRunner {
        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            let out = Process::new(&argv[0])
                .args(&argv[1..])
                .current_dir(cwd)
                .env("GIT_CEILING_DIRECTORIES", cwd.parent().unwrap_or(cwd))
                .run_output()?;
            Ok(QueryResult {
                code: out.status.code(),
                stdout: out.stdout,
                stderr: out.stderr,
            })
        }
    }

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
        assert!(matches!(
            base_commit(dir.path(), &runner),
            Err(PlanError::Git(_))
        ));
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
        let Err(PlanError::Git(message)) = base_commit(dir.path(), &runner) else {
            panic!("expected a git error");
        };
        assert!(message.contains("origin/main"), "{message}");
    }

    #[test]
    fn missing_default_branch_in_a_shallow_clone_names_the_fix() {
        let dir = dev_repo();
        write(dir.path(), ".git/shallow", "").unwrap();
        let runner = GitRunner;
        let Err(PlanError::Git(message)) = base_commit(dir.path(), &runner) else {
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
        let Err(PlanError::Git(message)) = base_commit(dir.path(), &runner) else {
            panic!("expected a git error");
        };
        assert!(message.contains("not inside a git work tree"), "{message}");
    }

    #[test]
    fn base_comes_from_dx_toml_then_detection() {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_git::git_ok(
            root,
            root,
            &["branch", "develop", "main"],
        ));
        let runner = GitRunner;
        let branch = || named_base(root, &runner).map(|(branch, _)| branch);
        assert!(matches!(branch().as_deref(), Ok("main")));
        write(root, "dx.toml", "[git]\nbase = \"develop\"\n").unwrap();
        assert!(matches!(branch().as_deref(), Ok("develop")));
        write(root, "dx.toml", "[git]\nbase = \"gone\"\n").unwrap();
        let Err(PlanError::Git(none_message)) = branch() else {
            panic!("expected a git error");
        };
        assert!(
            none_message.contains("dx.toml [git] base \"gone\""),
            "{none_message}"
        );
    }
}
