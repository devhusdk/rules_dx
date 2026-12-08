#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use crate::fatbin::{library_search_paths, needed_libraries};
use crate::machine;
use core::any::Any;
use core::fmt::{self, Debug};
use core::iter;
use dx_deploy_tools::{archive_extract, archive_listing};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A consumer archive unpacked into a scratch directory that lives as long as this value.
pub struct Unpacked {
    /// The guard.
    pub guard: Box<dyn Any>,
    /// The dir.
    pub dir: PathBuf,
    /// The scratch.
    pub scratch: PathBuf,
}

impl fmt::Debug for Unpacked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unpacked")
            .field("dir", &self.dir)
            .field("scratch", &self.scratch)
            .finish_non_exhaustive()
    }
}

/// One GCC consumer archive and what it must hold, for one CPU architecture.
#[derive(Debug)]
pub struct GccArchive<'a> {
    /// The app.
    pub app: &'a str,
    /// The `machine` name every ELF member must report.
    pub machine: &'a str,
    /// Every member the archive lists, sorted.
    pub members: &'a [&'a str],
    /// Runtimes IDENTITY must list as `(name, version, kind)`.
    pub runtimes: &'a [[&'a str; 3]],
    /// The scratch prefix.
    pub scratch_prefix: &'a str,
    /// Libraries the app must need and the archive must ship next to it.
    pub shipped_libs: &'a [&'a str],
    /// The stdout.
    pub stdout: &'a str,
}

#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
fn must<T, E>(result: Result<T, E>, what: &str) -> T
where
    E: Debug,
{
    result.unwrap_or_else(|error| panic!("{what}: {error:?}"))
}

/// The names in a consumer archive, in the order the archive lists them.
#[must_use]
#[inline]
pub fn listing(archive: &Path) -> Vec<String> {
    must(archive_listing(archive), "list archive")
        .into_iter()
        .map(|(name, _, _)| name)
        .collect()
}

/// Unpacks `archive` under a fresh scratch directory named after `prefix`.
#[must_use]
#[inline]
pub fn unpack(archive: &Path, prefix: &str) -> Unpacked {
    let guard = must(dx_test_scratch::scratch(prefix), "scratch");
    let scratch = guard.path().to_path_buf();
    let dir = scratch.join("out");
    let _unused1 = must(archive_extract(archive, &dir), "extract archive");
    Unpacked {
        guard: Box::new(guard),
        dir,
        scratch,
    }
}

/// The `name version kind` triples of the `runtime:` lines in an IDENTITY file.
#[must_use]
#[expect(clippy::panic, reason = "test helper: a malformed line fails the test")]
#[inline]
pub fn identity_runtimes(identity: &str) -> Vec<[&str; 3]> {
    identity
        .lines()
        .filter_map(|line| line.strip_prefix("runtime:"))
        .map(|rest| {
            let fields: Vec<&str> = rest.split_whitespace().collect();
            <[&str; 3]>::try_from(fields.clone()).unwrap_or_else(|_| {
                panic!("IDENTITY runtime line is not name version kind: {fields:?}")
            })
        })
        .collect()
}

/// Checks that a GCC archive lists the expected members and runs on a clean environment.
#[inline]
pub fn assert_gcc_archive(archive: &Path, case: &GccArchive<'_>) {
    let mut names = listing(archive);
    names.sort();
    assert_eq!(names, case.members);

    let unpacked = unpack(archive, case.scratch_prefix);
    let dir = &unpacked.dir;
    let identity = must(
        fs::read_to_string(dir.join("IDENTITY.txt")),
        "read IDENTITY",
    );
    let runtimes = identity_runtimes(&identity);
    for want in case.runtimes {
        assert!(
            runtimes.contains(want),
            "IDENTITY lacks {want:?}: {identity}"
        );
    }

    let app = dir.join(case.app);
    let meta = must(fs::symlink_metadata(&app), "stat app");
    assert!(meta.is_file(), "app is not a regular file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(meta.permissions().mode() & 0o777, 0o755);
    }
    assert!(meta.len() > 1000, "app is {} bytes", meta.len());

    for file in iter::once(&case.app).chain(case.shipped_libs) {
        let bytes = must(fs::read(dir.join(file)), "read member");
        assert_eq!(
            machine(&bytes).as_deref(),
            Some(case.machine),
            "{file} is not {}",
            case.machine
        );
    }

    let bytes = must(fs::read(&app), "read app");
    let needed = must(needed_libraries(&bytes), "needed libraries");
    for lib in ["libstdc++.so.6", "libgcc_s.so.1"] {
        let shipped = case.shipped_libs.contains(&lib);
        assert_eq!(
            needed.iter().any(|name| name == lib),
            shipped,
            "app needs {lib} must be {shipped}: {needed:?}"
        );
    }
    let search = must(library_search_paths(&bytes), "library search paths");
    if !case.shipped_libs.is_empty() {
        assert!(
            search.iter().any(|path| path == "$ORIGIN"),
            "app does not load from its own directory: {search:?}"
        );
    }
    assert!(
        !search.iter().any(|path| path.contains("dx_gcc")),
        "app searches the toolchain: {search:?}"
    );
    for lib in case.shipped_libs {
        assert!(dir.join(lib).is_file(), "{lib} is not in the archive");
    }

    let out = must(
        Command::new(&app)
            .env_clear()
            .current_dir(&unpacked.scratch)
            .output(),
        "run app",
    );
    assert!(out.status.success(), "app failed: {out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), case.stdout);
}
