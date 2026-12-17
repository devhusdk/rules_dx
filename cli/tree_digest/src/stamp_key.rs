use core::cell::RefCell;
use core::fmt::Write as _;
use std::collections::HashMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use dx_path::host::Os;
use dx_path_resolve::lookup::find_command_in;
use dx_process::rc::sections::load_rc;

#[derive(Debug, Clone)]
pub struct Host {
    exe: Option<PathBuf>,
    vars: Vec<(String, String)>,
}

impl Host {
    #[inline]
    #[must_use]
    pub fn current() -> Self {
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

    #[inline]
    #[must_use]
    pub fn without_executable(self) -> Self {
        Self { exe: None, ..self }
    }

    fn home(&self) -> Option<PathBuf> {
        dx_host_env::home_path_with(|name| self.var(name))
    }

    #[inline]
    #[must_use]
    pub const fn new(vars: Vec<(String, String)>, exe: Option<PathBuf>) -> Self {
        Self { exe, vars }
    }

    #[inline]
    #[must_use]
    pub fn var(&self, name: &str) -> Option<String> {
        self.vars
            .iter()
            .find(|entry| entry.0 == name)
            .map(|entry| entry.1.clone())
    }
}

#[inline]
#[must_use]
pub fn environment(workspace: &Path, startup: &[String], host: &Host) -> Option<String> {
    let mut text = String::new();
    rc_lines(&mut text, workspace, startup, host)?;
    let own = escaped(&workspace.display().to_string());
    let mut vars: Vec<(&str, String)> = host
        .vars
        .iter()
        .map(|(name, value)| (name.as_str(), escaped(value).replace(&own, "%w")))
        .collect();
    vars.sort();
    for (name, value) in vars {
        writeln!(text, "env {name:?}={value:?}").ok()?;
    }
    let bazeliskrcs = [Some(workspace.to_path_buf()), host.home()];
    for dir in bazeliskrcs.into_iter().flatten() {
        let rc = dir.join(".bazeliskrc");
        writeln!(text, "{} {}", content(&rc)?, shown(workspace, &rc)).ok()?;
    }
    let bazel = host
        .var("PATH")
        .and_then(|path| find_command_in(OsStr::new(&path), "bazel", Os::host()));
    writeln!(
        text,
        "bazel {}",
        bazel.as_deref().map_or_else(String::new, stat)
    )
    .ok()?;
    writeln!(
        text,
        "dx {}",
        host.exe.as_deref().map_or_else(String::new, executable)
    )
    .ok()?;
    Some(dx_digest::sha256_hex(text.as_bytes()))
}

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

fn escaped(text: &str) -> String {
    text.replace('%', "%%")
}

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

fn executable(path: &Path) -> String {
    static DIGESTS: LazyLock<Mutex<HashMap<String, String>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let stamp = stat(path);
    if let Some(digest) = DIGESTS
        .lock()
        .ok()
        .and_then(|digests| digests.get(&stamp).cloned())
    {
        return digest;
    }
    let digest = dx_digest::blake3_file(path)
        .map_or_else(|_| String::from("?"), |raw| dx_digest::to_hex(&raw));
    if let Ok(mut digests) = DIGESTS.lock() {
        drop(digests.insert(stamp, digest.clone()));
    }
    digest
}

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
        bin: dx_test_scratch::TempDir,
        home: dx_test_scratch::TempDir,
        outside: dx_test_scratch::TempDir,
        workspace: dx_test_scratch::TempDir,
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
            self.key_running(workspace, vars, &self.bin.path().join("dx"))
        }

        fn key_running(&self, workspace: &Path, vars: &[(&str, &str)], exe: &Path) -> String {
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
            let host = Host::new(all, Some(exe.to_path_buf()));
            environment(workspace, &startup, &host).unwrap()
        }

        fn new() -> Self {
            let scratch = || dx_test_scratch::tempdir("dx-plan-stamp-key-");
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
    fn the_key_moves_with_every_variable() {
        let fixture = Fixture::new();
        let base = fixture.key(&[]);
        for name in ["BAZELISK_HOME", "CARGO_BAZEL_REPIN", "DX_OUTPUT", "EDITOR"] {
            let one = fixture.key(&[(name, "1")]);
            assert_ne!(one, base, "{name} is keyed");
            assert_ne!(fixture.key(&[(name, "2")]), one, "{name}'s value is keyed");
        }
        assert_eq!(
            fixture.key(&[("A", "1"), ("B", "2")]),
            fixture.key(&[("B", "2"), ("A", "1")]),
            "the order of the environment is not keyed"
        );
        assert_ne!(
            fixture.key(&[("A", "1\nenv B=2")]),
            fixture.key(&[("A", "1"), ("B", "2")]),
            "a value cannot forge another variable"
        );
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
        let other = dx_test_scratch::tempdir("dx-plan-stamp-key-");
        write(other.path(), ".bazelrc", WORKSPACE_RC).unwrap();
        assert_eq!(fixture.key_in(other.path(), &[]), fixture.key(&[]));
        let within = |workspace: &Path, value: &str| {
            let pwd = format!("{}{value}", workspace.display());
            fixture.key_in(workspace, &[("PWD", &pwd)])
        };
        assert_eq!(
            within(other.path(), "/sub"),
            within(fixture.workspace.path(), "/sub"),
            "a variable naming the workspace is keyed relative to it"
        );
        assert_ne!(
            within(other.path(), "/sub"),
            within(fixture.workspace.path(), "/other"),
        );
        assert_ne!(
            fixture.key(&[("PWD", "%w")]),
            within(fixture.workspace.path(), ""),
            "a literal %w is not the workspace"
        );
        write(other.path(), "user.bazelrc", "build -c opt\n").unwrap();
        assert_ne!(fixture.key_in(other.path(), &[]), fixture.key(&[]));
    }

    #[test]
    fn worktrees_running_the_same_dx_build_share_a_key() {
        let fixture = Fixture::new();
        let base = fixture.key(&[]);
        let workspace = fixture.workspace.path();
        let same = dx_test_scratch::tempdir("dx-plan-stamp-key-");
        write(same.path(), "dx", "dx 1\n").unwrap();
        assert_eq!(
            fixture.key_running(workspace, &[], &same.path().join("dx")),
            base
        );
        let other = dx_test_scratch::tempdir("dx-plan-stamp-key-");
        write(other.path(), "dx", "dx 2\n").unwrap();
        assert_ne!(
            fixture.key_running(workspace, &[], &other.path().join("dx")),
            base
        );
    }

    #[test]
    fn a_host_without_its_executable_keys_alike_for_every_dx_build() {
        let fixture = Fixture::new();
        let other = dx_test_scratch::tempdir("dx-plan-stamp-key-");
        write(other.path(), "dx", "dx 2\n").unwrap();
        let key = |exe: PathBuf| {
            let vars = vec![("PATH".to_owned(), fixture.bin.path().display().to_string())];
            let host = Host::new(vars, Some(exe)).without_executable();
            environment(fixture.workspace.path(), &[], &host).unwrap()
        };
        let base = key(fixture.bin.path().join("dx"));
        assert_eq!(key(other.path().join("dx")), base);
        write(fixture.bin.path(), "bazel", "bazel 2\n").unwrap();
        assert_ne!(key(other.path().join("dx")), base);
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
