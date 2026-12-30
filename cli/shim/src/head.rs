use core::time::Duration;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_digest::sha256_hex;
use dx_error::code::ErrorCode;
use dx_output::{EXCERPT_BYTES, EXCERPT_LINES, diagnostic_excerpt};
use dx_path::host::host_filename;
use dx_process::stderr_tail;
use dx_process_core::capture;
use dx_process_core::lifecycle::{StreamOutput, run_command_routed};
use dx_worktree::host::same_path;
use dx_worktree::pool::main_checkout;

use crate::protocol::LaunchError;
use crate::spec::Spec;

pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(300);
pub(crate) const SERVER_IDLE: &str = "--max_idle_secs=600";
const CHECKOUT_FILE: &str = "checkout";
const COPIES_DIR: &str = "bin";
const CURRENT_FILE: &str = "tree";

pub(crate) struct SharedBuild {
    dir: PathBuf,
    from_main: bool,
    main: PathBuf,
}

fn main_of(root: &Path) -> Option<PathBuf> {
    let real = fs::canonicalize(main_checkout(root).ok()?).ok()?;
    Some(dx_path::without_verbatim(&real))
}

pub(crate) fn is_slot(root: &Path) -> bool {
    main_of(root).is_some_and(|main| !same_path(root, &main))
}

impl SharedBuild {
    pub(crate) fn of(root: &Path, cache: &Path) -> Option<Self> {
        let main = main_of(root)?;
        let key = sha256_hex(main.as_os_str().as_encoded_bytes());
        Some(Self {
            dir: cache.join("source").join(key.get(..16).unwrap_or(&key)),
            from_main: same_path(root, &main),
            main,
        })
    }

    pub(crate) fn dx(&self) -> Result<PathBuf, LaunchError> {
        if let Some(bin) = self.settled() {
            return Ok(bin);
        }
        fs::create_dir_all(&self.dir).map_err(|error| io_failure("create", &self.dir, &error))?;
        let lock_path = self.dir.join("lock");
        let lock =
            File::create(&lock_path).map_err(|error| io_failure("open", &lock_path, &error))?;
        lock.lock()
            .map_err(|error| io_failure("lock", &lock_path, &error))?;
        if let Some(bin) = self.settled() {
            return Ok(bin);
        }
        let tree = git(capture::git_isolated(&self.main).args(["rev-parse", "HEAD^{tree}"]))?;
        let bin = self.copy_of(&tree);
        if !bin.is_file() {
            self.build(&tree, &bin)?;
        }
        self.publish(&tree)?;
        Ok(bin)
    }

    fn settled(&self) -> Option<PathBuf> {
        if self.from_main {
            return None;
        }
        let tree = fs::read_to_string(self.dir.join(CURRENT_FILE)).ok()?;
        Some(self.copy_of(&tree)).filter(|bin| bin.is_file())
    }

    fn copy_of(&self, tree: &str) -> PathBuf {
        self.dir
            .join(COPIES_DIR)
            .join(tree)
            .join(host_filename("dx"))
    }

    fn build(&self, tree: &str, bin: &Path) -> Result<(), LaunchError> {
        let src = self.dir.join("src");
        fs::create_dir_all(&src).map_err(|error| io_failure("create", &src, &error))?;
        let checkout = self.dir.join(CHECKOUT_FILE);
        dx_atomic_fs::write_dx_file(&checkout, self.main.to_string_lossy().as_bytes())
            .map_err(|error| io_failure("write", &checkout, &error))?;
        let index = self.dir.join("index");
        dx_atomic_fs::discard_file(index.with_extension("lock"));
        let mut work_tree = OsString::from("--work-tree=");
        work_tree.push(&src);
        let _checkout = git(capture::git_isolated(&self.main)
            .env("GIT_INDEX_FILE", &index)
            .arg(work_tree)
            .args(["read-tree", "--reset", "-u", tree]))?;
        let spec = Spec::read(&src)?;
        let flags = spec.first_flags(&src, &[SERVER_IDLE.to_owned()]);
        build(&src, &spec.build_args(&flags), "cannot build dx from HEAD")?;
        dx_atomic_fs::copy_atomic(&spec.binary(&src), bin)
            .map_err(|error| io_failure("write", bin, &error))
    }

    fn publish(&self, tree: &str) -> Result<(), LaunchError> {
        let current = self.dir.join(CURRENT_FILE);
        let last = match fs::read_to_string(&current) {
            Ok(last) => last,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(io_failure("read", &current, &error)),
        };
        if last == tree {
            return Ok(());
        }
        dx_atomic_fs::write_dx_file(&current, tree.as_bytes())
            .map_err(|error| io_failure("write", &current, &error))?;
        let copies = self.dir.join(COPIES_DIR);
        let entries = fs::read_dir(&copies).map_err(|error| io_failure("read", &copies, &error))?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name != *tree && name != *last {
                dx_atomic_fs::discard_dir(entry.path());
            }
        }
        Ok(())
    }
}

fn git(command: &mut Command) -> Result<String, LaunchError> {
    capture::run_checked(command, TOOL_TIMEOUT)
        .map(|done| done.stdout_text().trim().to_owned())
        .map_err(|error| {
            LaunchError::of(
                ErrorCode::GitFailed,
                format!("cannot copy HEAD for dx worktree: {error}"),
            )
        })
}

pub(crate) fn build(dir: &Path, args: &[String], context: &str) -> Result<(), LaunchError> {
    let failed = |kind: ErrorCode, detail: String| {
        LaunchError::of(kind, format!("{context} in {}: {detail}", dir.display()))
    };
    let ran = run_command_routed(
        Command::new("bazel").args(args).current_dir(dir),
        StreamOutput::Forward(Box::new(io::stderr())),
        stderr_tail::copied(dir),
    );
    let exit = ran.map_err(|error| {
        failed(
            ErrorCode::LaunchFailed,
            format!("cannot run bazel: {error}"),
        )
    })?;
    let error = match exit.code() {
        Some(0) => return Ok(()),
        Some(code) => failed(
            ErrorCode::BazelFailed,
            format!("Bazel ended with exit code {code}"),
        ),
        None => failed(
            ErrorCode::BazelSignalled,
            "a signal stopped Bazel".to_owned(),
        ),
    };
    Err(LaunchError {
        excerpt: diagnostic_excerpt(
            stderr_tail::last_bazel_stderr().as_bytes(),
            EXCERPT_LINES,
            EXCERPT_BYTES,
        ),
        status: exit.code(),
        ..error
    })
}

pub(crate) fn io_failure(action: &str, path: &Path, error: &io::Error) -> LaunchError {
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
    #[test]
    fn a_new_build_keeps_the_copy_it_replaces_and_drops_older_ones() {
        let scratch = dx_test_scratch::tempdir("dx-shim-");
        let built = scratch.path().join("built");
        fs::write(&built, "dx").expect("built");
        let slot = SharedBuild {
            dir: scratch.path().join("shared"),
            from_main: false,
            main: scratch.path().to_path_buf(),
        };
        assert_eq!(slot.settled(), None);
        for tree in ["one", "two", "three"] {
            dx_atomic_fs::copy_atomic(&built, &slot.copy_of(tree)).expect("copy");
            slot.publish(tree).expect("publish");
            assert_eq!(slot.settled(), Some(slot.copy_of(tree)));
        }
        assert!(!slot.copy_of("one").exists());
        assert!(slot.copy_of("two").is_file());
    }

    #[test]
    fn an_unreadable_record_of_the_current_copy_drops_no_copy() {
        let scratch = dx_test_scratch::tempdir("dx-shim-");
        let slot = SharedBuild {
            dir: scratch.path().to_path_buf(),
            from_main: false,
            main: scratch.path().to_path_buf(),
        };
        let older = slot.copy_of("older");
        fs::create_dir_all(older.parent().expect("parent")).expect("copies");
        fs::write(&older, "dx").expect("copy");
        fs::write(slot.dir.join(CURRENT_FILE), [0xffu8]).expect("record");
        assert!(slot.publish("newer").is_err());
        assert!(older.is_file());
    }
}
