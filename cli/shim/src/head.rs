use core::time::Duration;
use std::env::consts::EXE_SUFFIX;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_digest::sha256_hex;
use dx_error::stdio;
use dx_process_core::capture;
use dx_process_core::lifecycle::{
    self, CleanupBudget, EnvPolicy, Exit, StreamOutcome, StreamOutput, StreamSpec,
};

use crate::protocol::LaunchError;

const TOOL_TIMEOUT: Duration = Duration::from_secs(300);
const TARGET: &str = "//cli/cli:dx";
const CHECKOUT_FILE: &str = "checkout";

pub(crate) fn runs_from_head(own: bool, root: &Path, args: &[OsString]) -> bool {
    own && args.first().is_some_and(|first| first == "worktree") && root.join(".git").is_dir()
}

pub(crate) fn build_dir(cache: &Path, root: &Path) -> PathBuf {
    let key = sha256_hex(root.as_os_str().as_encoded_bytes());
    cache.join("source").join(key.get(..16).unwrap_or(&key))
}

pub(crate) fn dx_from_head(root: &Path, dir: &Path) -> Result<PathBuf, LaunchError> {
    let src = dir.join("src");
    fs::create_dir_all(&src).map_err(|error| io_failure("create", &src, &error))?;
    let lock_path = dir.join("lock");
    let lock = File::create(&lock_path).map_err(|error| io_failure("open", &lock_path, &error))?;
    lock.lock()
        .map_err(|error| io_failure("lock", &lock_path, &error))?;
    let checkout = dir.join(CHECKOUT_FILE);
    fs::write(&checkout, root.to_string_lossy().as_bytes())
        .map_err(|error| io_failure("write", &checkout, &error))?;
    let tree = git(capture::git_isolated(root).args(["rev-parse", "HEAD^{tree}"]))?;
    let stamp = dir.join("tree");
    let bin = src
        .join("bazel-bin/cli/cli")
        .join(format!("dx{EXE_SUFFIX}"));
    if fs::read_to_string(&stamp).is_ok_and(|built| built == tree) && bin.is_file() {
        return Ok(bin);
    }
    let mut work_tree = OsString::from("--work-tree=");
    work_tree.push(&src);
    let _checkout = git(capture::git_isolated(root)
        .env("GIT_INDEX_FILE", dir.join("index"))
        .arg(work_tree)
        .args(["read-tree", "--reset", "-u", &tree]))?;
    let built = build(&src);
    shutdown(&src);
    built?;
    fs::write(&stamp, &tree).map_err(|error| io_failure("write", &stamp, &error))?;
    Ok(bin)
}

fn git(command: &mut Command) -> Result<String, LaunchError> {
    capture::run_checked(command, TOOL_TIMEOUT)
        .map(|done| done.stdout_text().trim().to_owned())
        .map_err(|error| LaunchError::failure(format!("cannot copy HEAD for dx worktree: {error}")))
}

fn build(src: &Path) -> Result<(), LaunchError> {
    let mut spec = StreamSpec::new(
        vec!["bazel".into(), "build".into(), TARGET.into()],
        src.to_path_buf(),
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    spec.stdout = StreamOutput::Forward(Box::new(io::stderr()));
    let failed = |detail: String| {
        LaunchError::failure(format!(
            "cannot build dx from HEAD in {}: {detail}",
            src.display()
        ))
    };
    match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None) {
        Ok(StreamOutcome::Exited(Exit::Code(0))) => Ok(()),
        Ok(outcome) => Err(failed(format!(
            "bazel build {TARGET} ended with {outcome:?}"
        ))),
        Err(error) => Err(failed(error.to_string())),
    }
}

fn shutdown(src: &Path) {
    let mut command = Command::new("bazel");
    let _configured = command.arg("shutdown").current_dir(src);
    if let Err(error) = capture::run_checked(&mut command, TOOL_TIMEOUT) {
        stdio::eprint_line(format_args!(
            "dx: warning: cannot stop the Bazel server in {}: {error}",
            src.display()
        ));
    }
}

fn io_failure(action: &str, path: &Path, error: &io::Error) -> LaunchError {
    LaunchError::failure(format!("cannot {action} {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_worktree_commands_in_the_main_checkout_run_from_head() {
        let main = tempfile::tempdir().expect("main");
        fs::create_dir_all(main.path().join(".git")).expect("git dir");
        let slot = tempfile::tempdir().expect("slot");
        fs::write(slot.path().join(".git"), "gitdir: elsewhere\n").expect("git file");
        let worktree = [OsString::from("worktree"), OsString::from("add")];
        let check = [OsString::from("check")];
        assert!(runs_from_head(true, main.path(), &worktree));
        assert!(!runs_from_head(true, main.path(), &check));
        assert!(!runs_from_head(true, main.path(), &[]));
        assert!(!runs_from_head(false, main.path(), &worktree));
        assert!(!runs_from_head(true, slot.path(), &worktree));
    }

    #[test]
    fn each_checkout_gets_its_own_build_dir() {
        let cache = Path::new("/cache");
        let one = build_dir(cache, Path::new("/code/one"));
        assert_eq!(one, build_dir(cache, Path::new("/code/one")));
        assert_ne!(one, build_dir(cache, Path::new("/code/two")));
        assert!(one.starts_with("/cache/source"));
    }
}
