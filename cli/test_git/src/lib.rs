use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use dx_path::without_verbatim;
use dx_process_core::capture;

static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| {
    let program = pinned_git(env!("DX_TEST_GIT"));
    capture::init_git_program(program.clone());
    program
});

fn pinned_git(key: &str) -> PathBuf {
    let found = dx_testing::rlocation(key)
        .and_then(fs::canonicalize)
        .unwrap_or_else(|error| panic!("pinned git {key}: {error}"));
    without_verbatim(&found)
}

#[inline]
pub fn isolate_git<'cmd>(cmd: &'cmd mut Command, sandbox: &Path) -> &'cmd mut Command {
    let home = sandbox.join(".home");
    let _env: &mut Command = cmd
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GIT_CEILING_DIRECTORIES", sandbox);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_AUTHOR_DATE",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "GIT_COMMITTER_DATE",
        "GIT_NAMESPACE",
    ] {
        let _removed: &mut Command = cmd.env_remove(var);
    }
    cmd
}

#[must_use]
#[inline]
pub fn git_program() -> &'static Path {
    &PROGRAM
}

#[inline]
pub fn pin_git() {
    let _program: &PathBuf = LazyLock::force(&PROGRAM);
}

#[must_use]
#[inline]
pub fn path_with_git<I>(front: I) -> OsString
where
    I: IntoIterator<Item = PathBuf>,
{
    let git_dir = git_program().parent().map(Path::to_path_buf);
    dx_testing::path_prepended(front.into_iter().chain(git_dir))
}

fn git_command(root: &Path, sandbox: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(git_program());
    let _root: &mut Command = cmd.arg("-C").arg(root);
    let _isolated = isolate_git(&mut cmd, sandbox);
    let _args: &mut Command = cmd
        .args([
            "-c",
            "user.name=dx",
            "-c",
            "user.email=dx@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "maintenance.auto=false",
        ])
        .args(args);
    cmd
}

#[inline]
pub fn git(root: &Path, sandbox: &Path, args: &[&str]) -> Result<String, String> {
    run(root, sandbox, args, None)
}

#[inline]
pub fn git_with_input(
    root: &Path,
    sandbox: &Path,
    args: &[&str],
    input: &[u8],
) -> Result<String, String> {
    run(root, sandbox, args, Some(input))
}

fn run(root: &Path, sandbox: &Path, args: &[&str], input: Option<&[u8]>) -> Result<String, String> {
    let mut cmd = git_command(root, sandbox, args);
    let result = capture::run_captured_with_input(&mut cmd, input, dx_test_wait::time_left())
        .map_err(capture::GitError::from)
        .and_then(|output| capture::git_stdout(output.code, output.stdout, output.stderr));
    match result {
        Ok(stdout) => Ok(String::from_utf8_lossy(&stdout).trim().to_owned()),
        Err(capture::GitError::Exit {
            code,
            stderr,
            stdout,
        }) => {
            let stderr = String::from_utf8_lossy(&stderr).trim().to_owned();
            let detail = if stderr.is_empty() {
                String::from_utf8_lossy(&stdout).trim().to_owned()
            } else {
                stderr
            };
            let status = code.map_or_else(
                || "killed by a signal".to_owned(),
                |code| format!("exit {code}"),
            );
            Err(format!("git {args:?} failed ({status}): {detail}"))
        }
        Err(error) => Err(format!("git {args:?} in {}: {error}", root.display())),
    }
}

#[inline]
#[must_use]
pub fn git_ok(root: &Path, sandbox: &Path, args: &[&str]) -> String {
    match git(root, sandbox, args) {
        Ok(stdout) => stdout,
        Err(error) => panic!("{error}"),
    }
}

#[inline]
pub fn init_main(root: &Path, sandbox: &Path) {
    init_branch(root, sandbox, "main");
}

#[inline]
pub fn init_bare(path: &Path, sandbox: &Path) {
    let path = path.to_string_lossy();
    drop(git_ok(
        sandbox,
        sandbox,
        &["init", "--quiet", "--bare", "--initial-branch=main", &path],
    ));
    stop_upkeep(Path::new(&*path), sandbox);
}

#[inline]
pub fn init_branch(root: &Path, sandbox: &Path, branch: &str) {
    let initial = format!("--initial-branch={branch}");
    drop(git_ok(root, sandbox, &["init", "--quiet", &initial]));
    stop_upkeep(root, sandbox);
}

// Why: after a commit, a fetch or a push Git starts a process that outlives the command and changes files in .git.
fn stop_upkeep(repository: &Path, sandbox: &Path) {
    let setting = ["config", "maintenance.auto", "false"];
    drop(git_ok(repository, sandbox, &setting));
}

#[inline]
pub fn commit_all(root: &Path, sandbox: &Path, message: &str) {
    drop(git_ok(root, sandbox, &["add", "."]));
    drop(git_ok(root, sandbox, &["commit", "--quiet", "-m", message]));
}

#[inline]
pub fn tag(root: &Path, sandbox: &Path, name: &str) {
    drop(git_ok(root, sandbox, &["tag", name]));
}

#[inline]
#[must_use]
pub fn paths_with_attribute(
    root: &Path,
    attribute: &str,
    value: &str,
    paths: &[&str],
) -> Vec<String> {
    init_main(root, root);
    let args = ["check-attr", "--stdin", "-z", attribute];
    let output = git_with_input(root, root, &args, paths.join("\0").as_bytes())
        .unwrap_or_else(|error| panic!("{error}"));
    let fields: Vec<&str> = output.split('\0').collect();
    fields
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|[_, _, found]| *found == value)
        .map(|[path, _, _]| (*path).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::scratch;

    #[test]
    fn git_reads_only_sandbox_config() {
        let sandbox = scratch("git-helper").unwrap();
        let root = sandbox.path().join("repo");
        fs::create_dir_all(&root).expect("dir");
        let _init = git(&root, sandbox.path(), &["init", "-q"]).unwrap();
        assert!(root.join(".git").is_dir());
        let _commit = git(
            &root,
            sandbox.path(),
            &["commit", "-q", "--allow-empty", "-m", "x"],
        )
        .unwrap();
        assert_eq!(
            git(&root, sandbox.path(), &["log", "-1", "--format=%an <%ae>"]).unwrap(),
            "dx <dx@example.com>"
        );
        let origins = git(
            &root,
            sandbox.path(),
            &["config", "--list", "--show-origin"],
        )
        .unwrap();
        let sandbox_text = sandbox.path().to_string_lossy().into_owned();
        for line in origins.lines() {
            assert!(
                line.starts_with("command line:")
                    || line.starts_with("file:.git/")
                    || line.contains(&sandbox_text),
                "config outside the sandbox: {line}"
            );
        }
    }

    #[test]
    fn product_code_runs_the_same_git() {
        pin_git();
        assert_eq!(capture::git_program(), git_program());
    }

    #[cfg(windows)]
    #[test]
    fn the_test_env_offers_no_host_git() {
        let error = dx_testing::CommandExt::run_output(Command::new("git").arg("--version"))
            .expect_err("a git from the host makes the result depend on the runner image");
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
    }

    #[test]
    fn a_child_finds_the_same_git_on_its_path() {
        let version = |program: &Path| {
            let mut cmd = Command::new(program);
            let _args: &mut Command = cmd.arg("--version").env("PATH", path_with_git([]));
            capture::run_git_command(&mut cmd, dx_test_wait::time_left()).unwrap()
        };
        assert_eq!(version(Path::new("git")), version(git_program()));
    }

    #[test]
    fn a_push_and_a_clone_need_no_program_from_the_path() {
        let sandbox = scratch("git-no-path").unwrap();
        let root = sandbox.path();
        let run = |dir: &str, args: &[&str]| {
            let mut cmd = git_command(&root.join(dir), root, args);
            let _no_path: &mut Command = cmd.env("PATH", "");
            capture::run_git_command(&mut cmd, dx_test_wait::time_left()).unwrap()
        };
        init_bare(&root.join("origin"), root);
        drop(run("", &["clone", "--quiet", "origin", "work"]));
        assert!(root.join("work/.git/info/exclude").is_file());
        drop(run("work", &["commit", "-q", "--allow-empty", "-m", "x"]));
        drop(run("work", &["push", "--quiet", "origin", "HEAD"]));
        drop(run("", &["clone", "--quiet", "origin", "copy"]));
        let head = ["rev-parse", "HEAD"];
        assert_eq!(run("copy", &head), run("work", &head));
    }

    #[test]
    fn no_command_leaves_git_running_upkeep_in_a_repository() {
        let sandbox = scratch("git-upkeep").unwrap();
        let root = sandbox.path();
        let trace = root.join("trace");
        let ran = |mut cmd: Command| {
            let _traced: &mut Command = cmd.env("GIT_TRACE2_EVENT", &trace);
            drop(capture::run_git_command(&mut cmd, dx_test_wait::time_left()).unwrap());
            let events = fs::read_to_string(&trace).unwrap();
            fs::remove_file(&trace).unwrap();
            events
                .lines()
                .filter(|event| event.contains(r#""event":"start""#))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let outside_the_helper = |dir: &str, args: &[&str]| {
            let mut cmd = Command::new(git_program());
            let _args: &mut Command = isolate_git(&mut cmd, root)
                .arg("-C")
                .arg(root.join(dir))
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args);
            cmd
        };
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        init_bare(&root.join("origin"), root);
        init_main(&work, root);
        let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
        let push = ["push", "--quiet", "../origin", "HEAD:main"];
        drop(git_ok(&work, root, &commit));
        drop(git_ok(&work, root, &push));
        drop(git_ok(root, root, &["clone", "--quiet", "origin", "copy"]));
        for cmd in [
            outside_the_helper("work", &commit),
            outside_the_helper("work", &push),
            git_command(&root.join("copy"), root, &commit),
        ] {
            let started = ran(cmd);
            assert_ne!(started, Vec::<String>::new());
            assert!(
                started
                    .iter()
                    .all(|event| !event.contains(r#""maintenance""#)),
                "{started:?}"
            );
        }
    }

    #[test]
    fn a_repository_and_its_clone_hold_spaced_non_ascii_and_long_paths() {
        let sandbox = scratch("git-paths").unwrap();
        let root = sandbox.path().join("a b \u{e9} \u{65e5}\u{672c}");
        fs::create_dir_all(&root).unwrap();
        init_main(&root, sandbox.path());
        drop(git_ok(
            &root,
            sandbox.path(),
            &["config", "core.longpaths", "true"],
        ));
        let long = format!("{}/leaf.txt", ["a-long-directory-name"; 14].join("/"));
        let names = [
            long.as_str(),
            "with space.txt",
            "\u{e9}-\u{65e5}\u{672c}.txt",
        ];
        for name in names {
            dx_testing::write(&root.join(name), name);
        }
        commit_all(&root, sandbox.path(), "paths");
        drop(git_ok(
            &root,
            sandbox.path(),
            &[
                "clone",
                "--quiet",
                "--config=core.longpaths=true",
                ".",
                "../copy \u{e9}",
            ],
        ));
        let copy = sandbox.path().join("copy \u{e9}");
        for name in names {
            assert_eq!(fs::read_to_string(copy.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn attributes_are_read_for_more_paths_than_a_command_line_holds() {
        let sandbox = scratch("git-attributes").unwrap();
        dx_testing::write(&sandbox.path().join(".gitattributes"), "*.lock mark\n");
        let deep = "a-long-directory-name/".repeat(5);
        let paths: Vec<String> = (0..70_000u32)
            .map(|index| {
                let kind = if index % 2 == 0 { "lock" } else { "txt" };
                format!("{deep}{index}.{kind}")
            })
            .collect();
        let asked: Vec<&str> = paths.iter().map(String::as_str).collect();
        let marked: Vec<&str> = asked.iter().copied().step_by(2).collect();
        assert_eq!(
            paths_with_attribute(sandbox.path(), "mark", "set", &asked),
            marked
        );
    }

    #[test]
    fn git_error_names_stdout_when_stderr_is_empty() {
        let sandbox = scratch("git-empty-stderr").unwrap();
        let root = sandbox.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        let _init = git(&root, sandbox.path(), &["init", "-q"]).unwrap();
        let _commit = git(
            &root,
            sandbox.path(),
            &["commit", "-q", "--allow-empty", "-m", "x"],
        )
        .unwrap();
        let err = git(&root, sandbox.path(), &["commit", "-m", "again"]).unwrap_err();
        assert!(err.contains("nothing to commit"), "{err}");
        assert!(err.contains("exit"), "{err}");
    }
}
