//! What a cached Bazel answer depends on outside the workspace walk.

use core::cell::RefCell;
use core::fmt::Write as _;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dx_path::lookup::find_command_in;
use dx_process::rc::sections::load_rc;

/// `DX_*` variables that reach a Bazel run dx caches the answer of.
const DX_VARS: [&str; 5] = [
    "DX_BUILD_MODE",
    "DX_CC_TOOLCHAINS",
    "DX_DOWNLOADER_CONFIG",
    "DX_QUALITY_SET",
    "DX_REMOTE_CACHE_READ_ONLY",
];

/// The process environment and executable a key is built for.
#[derive(Debug, Clone)]
pub struct Host {
    exe: Option<PathBuf>,
    vars: Vec<(String, String)>,
}

impl Host {
    /// This process.
    #[inline]
    #[must_use]
    pub fn current() -> Self {
        // `env::vars` panics on a variable that is not UTF-8.
        let vars = env::vars_os()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect();
        Self::new(vars, env::current_exe().ok())
    }

    fn home(&self) -> Option<PathBuf> {
        ["HOME", "USERPROFILE"]
            .iter()
            .find_map(|name| self.var(name).filter(|value| !value.is_empty()))
            .map(PathBuf::from)
    }

    /// A host with these variables, running `exe`.
    #[inline]
    #[must_use]
    pub const fn new(vars: Vec<(String, String)>, exe: Option<PathBuf>) -> Self {
        Self { exe, vars }
    }

    fn var(&self, name: &str) -> Option<String> {
        self.vars
            .iter()
            .find(|entry| entry.0 == name)
            .map(|entry| entry.1.clone())
    }
}

/// The digest of what a Bazel run reads besides the workspace; `None` on an unreadable file.
#[inline]
#[must_use]
pub fn environment(workspace: &Path, startup: &[String], host: &Host) -> Option<String> {
    let mut text = String::new();
    rc_lines(&mut text, workspace, startup, host)?;
    let mut vars: Vec<&(String, String)> = host
        .vars
        .iter()
        .filter(|entry| keyed_var(&entry.0))
        .collect();
    vars.sort();
    for entry in vars {
        writeln!(text, "env {}={}", entry.0, entry.1).ok()?;
    }
    let bazeliskrcs = [Some(workspace.to_path_buf()), host.home()];
    for dir in bazeliskrcs.into_iter().flatten() {
        let rc = dir.join(".bazeliskrc");
        writeln!(text, "{} {}", content(&rc)?, shown(workspace, &rc)).ok()?;
    }
    let bazel = host
        .var("PATH")
        .and_then(|path| find_command_in(OsStr::new(&path), "bazel"));
    for (name, binary) in [("bazel", bazel), ("dx", host.exe.clone())] {
        writeln!(
            text,
            "{name} {}",
            binary.as_deref().map_or_else(String::new, stat)
        )
        .ok()?;
    }
    Some(dx_digest::sha256_hex(text.as_bytes()))
}

/// The startup options of a Bazel `argv`: the flags between the launcher and the verb.
#[inline]
#[must_use]
pub fn startup_of(argv: &[String]) -> &[String] {
    let rest = argv.get(1..).unwrap_or_default();
    let verb = rest
        .iter()
        .position(|arg| !arg.starts_with('-'))
        .unwrap_or(rest.len());
    rest.get(..verb).unwrap_or_default()
}

fn keyed_var(name: &str) -> bool {
    name.starts_with("BAZEL")
        || name.starts_with("CARGO_BAZEL")
        || matches!(name, "REPIN" | "USE_BAZEL_VERSION")
        || DX_VARS.contains(&name)
}

/// One line per `bazelrc` the chain reads, found or not, in reading order.
fn rc_lines(text: &mut String, workspace: &Path, startup: &[String], host: &Host) -> Option<()> {
    let read: RefCell<Vec<(PathBuf, Option<String>)>> = RefCell::new(Vec::new());
    let read_file = |path: &Path| {
        let (digest, body) = match fs::read_to_string(path) {
            Ok(body) => (Some(dx_digest::sha256_hex(body.as_bytes())), Some(body)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (Some(String::from("absent")), None)
            }
            Err(_) => (None, None),
        };
        read.borrow_mut().push((path.to_path_buf(), digest));
        body
    };
    let env_get = |name: &str| host.var(name);
    drop(load_rc(&env_get, workspace, &read_file, true, startup));
    for (path, digest) in read.into_inner() {
        writeln!(text, "rc {} {}", digest?, shown(workspace, &path)).ok()?;
    }
    Some(())
}

fn content(path: &Path) -> Option<String> {
    match fs::read(path) {
        Ok(bytes) => Some(dx_digest::sha256_hex(&bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(String::from("absent")),
        Err(_) => None,
    }
}

fn stat(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        return String::from("?");
    };
    let nanos = meta
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    format!("{} {} {nanos}", path.display(), meta.len())
}

/// A workspace path as `%workspace%/<rel>`, so every worktree of a checkout gets one key.
fn shown(workspace: &Path, path: &Path) -> String {
    path.strip_prefix(workspace).map_or_else(
        |_| path.display().to_string(),
        |rel| {
            let parts: Vec<_> = rel
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            format!("%workspace%/{}", parts.join("/"))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;

    const WORKSPACE_RC: &str = "try-import %workspace%/user.bazelrc\n";

    #[derive(Clone, Copy)]
    enum Dir {
        Bin,
        Home,
        Outside,
        Workspace,
    }

    struct Fixture {
        bin: tempfile::TempDir,
        home: tempfile::TempDir,
        outside: tempfile::TempDir,
        workspace: tempfile::TempDir,
    }

    impl Fixture {
        fn dir(&self, dir: Dir) -> &Path {
            match dir {
                Dir::Bin => self.bin.path(),
                Dir::Home => self.home.path(),
                Dir::Outside => self.outside.path(),
                Dir::Workspace => self.workspace.path(),
            }
        }

        fn key(&self, vars: &[(&str, &str)]) -> String {
            self.key_in(self.workspace.path(), vars)
        }

        fn key_in(&self, workspace: &Path, vars: &[(&str, &str)]) -> String {
            let mut all: Vec<(String, String)> =
                [("HOME", self.home.path()), ("PATH", self.bin.path())]
                    .iter()
                    .map(|&(name, path)| (name.to_owned(), path.display().to_string()))
                    .collect();
            all.extend(
                vars.iter()
                    .map(|&(name, value)| (name.to_owned(), value.to_owned())),
            );
            let startup = vec![format!(
                "--bazelrc={}",
                self.outside.path().join("extra.rc").display()
            )];
            let host = Host::new(all, Some(self.bin.path().join("dx")));
            environment(workspace, &startup, &host).unwrap()
        }

        fn new() -> Self {
            let scratch = || dx_test_scratch::scratch("dx-plan-stamp-key-").unwrap();
            let fixture = Self {
                bin: scratch(),
                home: scratch(),
                outside: scratch(),
                workspace: scratch(),
            };
            write(fixture.workspace.path(), ".bazelrc", WORKSPACE_RC).unwrap();
            write(fixture.outside.path(), "extra.rc", "build --jobs=1\n").unwrap();
            write(fixture.bin.path(), "bazel", "bazel 1\n").unwrap();
            write(fixture.bin.path(), "dx", "dx 1\n").unwrap();
            fixture
        }
    }

    #[test]
    fn the_key_moves_with_what_bazel_reads_and_nothing_else() {
        let cases = [
            (Dir::Workspace, ".bazelrc", "build --jobs=2\n", true),
            (Dir::Workspace, "user.bazelrc", "build -c opt\n", true),
            (Dir::Home, ".bazelrc", "build --jobs=3\n", true),
            (Dir::Outside, "extra.rc", "build --jobs=4\n", true),
            (Dir::Workspace, ".bazeliskrc", "BAZELISK_X=1\n", true),
            (Dir::Home, ".bazeliskrc", "BAZELISK_X=1\n", true),
            (Dir::Bin, "bazel", "bazel 2.0\n", true),
            (Dir::Bin, "dx", "dx 2.0\n", true),
            (Dir::Workspace, ".bazelrc", WORKSPACE_RC, false),
            (Dir::Workspace, "other.bazelrc", "build -c dbg\n", false),
            (
                Dir::Workspace,
                "MODULE.bazel",
                "module(name = \"w\")\n",
                false,
            ),
        ];
        for (dir, rel, text, moves) in cases {
            let fixture = Fixture::new();
            let before = fixture.key(&[]);
            write(fixture.dir(dir), rel, text).unwrap();
            assert_eq!(fixture.key(&[]) != before, moves, "{rel}: {text}");
        }
    }

    #[test]
    fn the_key_moves_with_bazel_and_dx_variables_only() {
        let fixture = Fixture::new();
        let base = fixture.key(&[]);
        for (name, moves) in [
            ("BAZELISK_HOME", true),
            ("BAZEL_SH", true),
            ("CARGO_BAZEL_REPIN", true),
            ("REPIN", true),
            ("USE_BAZEL_VERSION", true),
            ("DX_CC_TOOLCHAINS", true),
            ("DX_QUALITY_SET", true),
            ("DX_OUTPUT", false),
            ("EDITOR", false),
        ] {
            assert_eq!(fixture.key(&[(name, "1")]) != base, moves, "{name}");
        }
        let rc = fixture.home.path().join("other.rc");
        write(fixture.home.path(), "other.rc", "build --jobs=5\n").unwrap();
        let path = rc.display().to_string();
        let named = fixture.key(&[("BAZELRC", &path)]);
        write(fixture.home.path(), "other.rc", "build --jobs=6\n").unwrap();
        assert_ne!(fixture.key(&[("BAZELRC", &path)]), named, "a BAZELRC file");
    }

    #[test]
    fn worktrees_with_the_same_rc_files_share_a_key() {
        let fixture = Fixture::new();
        let other = dx_test_scratch::scratch("dx-plan-stamp-key-").unwrap();
        write(other.path(), ".bazelrc", WORKSPACE_RC).unwrap();
        assert_eq!(fixture.key_in(other.path(), &[]), fixture.key(&[]));
        write(other.path(), "user.bazelrc", "build -c opt\n").unwrap();
        assert_ne!(fixture.key_in(other.path(), &[]), fixture.key(&[]));
    }

    #[test]
    fn startup_options_end_at_the_verb() {
        let argv: Vec<String> = ["bazel", "--output_base=/o", "--nohome_rc", "query", "--a"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(startup_of(&argv), &argv[1..3]);
        let none: &[String] = &[];
        assert_eq!(startup_of(none), none);
    }
}
