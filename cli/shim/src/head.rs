use core::time::Duration;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_digest::sha256_hex;
use dx_path::host::host_filename;
use dx_process_core::capture;
use dx_process_core::lifecycle::{
    self, CleanupBudget, EnvPolicy, Exit, StreamOutcome, StreamOutput, StreamSpec,
};
use dx_worktree::host::same_path;
use dx_worktree::pool::main_checkout;

use crate::protocol::LaunchError;
use crate::spec::{Flags, Spec};

const TOOL_TIMEOUT: Duration = Duration::from_secs(300);
const SERVER_IDLE: &str = "--max_idle_secs=600";
const CHECKOUT_FILE: &str = "checkout";

pub(crate) struct SharedBuild {
    dir: PathBuf,
    from_main: bool,
    main: PathBuf,
}

impl SharedBuild {
    pub(crate) fn of(root: &Path, cache: &Path) -> Option<Self> {
        let real = fs::canonicalize(main_checkout(root).ok()?).ok()?;
        let main = dx_path::without_verbatim(&real);
        let key = sha256_hex(main.as_os_str().as_encoded_bytes());
        Some(Self {
            dir: cache.join("source").join(key.get(..16).unwrap_or(&key)),
            from_main: same_path(root, &main),
            main,
        })
    }

    pub(crate) fn dx(&self) -> Result<PathBuf, LaunchError> {
        let bin = self.dir.join(host_filename("dx"));
        if !self.from_main && bin.is_file() {
            return Ok(bin);
        }
        let src = self.dir.join("src");
        fs::create_dir_all(&src).map_err(|error| io_failure("create", &src, &error))?;
        let lock_path = self.dir.join("lock");
        let lock =
            File::create(&lock_path).map_err(|error| io_failure("open", &lock_path, &error))?;
        lock.lock()
            .map_err(|error| io_failure("lock", &lock_path, &error))?;
        let checkout = self.dir.join(CHECKOUT_FILE);
        fs::write(&checkout, self.main.to_string_lossy().as_bytes())
            .map_err(|error| io_failure("write", &checkout, &error))?;
        let tree = git(capture::git_isolated(&self.main).args(["rev-parse", "HEAD^{tree}"]))?;
        let stamp = self.dir.join("tree");
        if bin.is_file() && fs::read_to_string(&stamp).is_ok_and(|built| built == tree) {
            return Ok(bin);
        }
        let mut work_tree = OsString::from("--work-tree=");
        work_tree.push(&src);
        let _checkout = git(capture::git_isolated(&self.main)
            .env("GIT_INDEX_FILE", self.dir.join("index"))
            .arg(work_tree)
            .args(["read-tree", "--reset", "-u", &tree]))?;
        let spec = Spec::read(&src)?;
        let flags = Flags::new(vec![SERVER_IDLE.to_owned()], Vec::new());
        build(&src, &spec.build_args(&flags), "cannot build dx from HEAD")?;
        dx_atomic_fs::remove_stale_staging(&bin);
        dx_atomic_fs::copy_atomic(&spec.binary(&src), &bin)
            .map_err(|error| io_failure("write", &bin, &error))?;
        fs::write(&stamp, &tree).map_err(|error| io_failure("write", &stamp, &error))?;
        Ok(bin)
    }
}

fn git(command: &mut Command) -> Result<String, LaunchError> {
    capture::run_checked(command, TOOL_TIMEOUT)
        .map(|done| done.stdout_text().trim().to_owned())
        .map_err(|error| LaunchError::failure(format!("cannot copy HEAD for dx worktree: {error}")))
}

pub(crate) fn build(dir: &Path, args: &[String], context: &str) -> Result<(), LaunchError> {
    let mut command = vec![OsString::from("bazel")];
    command.extend(args.iter().map(OsString::from));
    let mut spec = StreamSpec::new(
        command,
        dir.to_path_buf(),
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    spec.stdout = StreamOutput::Forward(Box::new(io::stderr()));
    let failed =
        |detail: String| LaunchError::failure(format!("{context} in {}: {detail}", dir.display()));
    match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None) {
        Ok(StreamOutcome::Exited(Exit::Code(0))) => Ok(()),
        Ok(outcome) => Err(failed(format!(
            "bazel {} ended with {outcome:?}",
            args.join(" ")
        ))),
        Err(error) => Err(failed(error.to_string())),
    }
}

fn io_failure(action: &str, path: &Path, error: &io::Error) -> LaunchError {
    LaunchError::failure(format!("cannot {action} {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(scratch: &Path, name: &str) -> PathBuf {
        let root = scratch.join(name);
        fs::create_dir_all(&root).expect("repo dir");
        fs::write(root.join("file"), name).expect("file");
        dx_test_git::init_main(&root, scratch);
        dx_test_git::commit_all(&root, scratch, "one");
        root
    }

    #[test]
    fn every_checkout_of_a_repo_shares_the_build_of_its_main_checkout() {
        let scratch = dx_test_scratch::tempdir("dx-shim-");
        let main = repo(scratch.path(), "main");
        let slot = scratch.path().join("slot");
        drop(dx_test_git::git_ok(
            &main,
            scratch.path(),
            &[
                "worktree",
                "add",
                "--quiet",
                "--detach",
                &slot.to_string_lossy(),
            ],
        ));
        let cache = scratch.path().join("cache");
        let in_main = SharedBuild::of(&main, &cache).expect("main");
        let in_slot = SharedBuild::of(&slot, &cache).expect("slot");
        assert!(in_main.from_main);
        assert!(!in_slot.from_main);
        assert_eq!(in_main.dir, in_slot.dir);
        assert_eq!(in_main.main, in_slot.main);
        assert!(in_main.dir.starts_with(cache.join("source")));
    }

    #[test]
    fn each_repo_gets_its_own_build() {
        let scratch = dx_test_scratch::tempdir("dx-shim-");
        let [one, two] = ["one", "two"].map(|name| {
            SharedBuild::of(&repo(scratch.path(), name), scratch.path()).expect("build")
        });
        assert_ne!(one.dir, two.dir);
    }
}
