use core::cell::RefCell;
use core::fmt::Write as _;
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use dx_path::host::Os;
use dx_path_resolve::lookup::find_command_in;
use dx_process::rc::sections::load_rc;

const WRAPPER_DIRECTORY: &str = "BAZELISK_WRAPPER_DIRECTORY";

const BUILD_EVENT_FILE: &str = "--build_event_binary_file=";

const EMPTY_QUERY: &str = "set()";

const INVALID_TARGET: &str = "//:";

pub const RUN_RESIDUE: &str = "--experimental_run_bep_event_include_residue";

const DX_VARS: [&str; 6] = [
    "DX_BUILD_MODE",
    "DX_CC_TOOLCHAINS",
    "DX_DOWNLOADER_CONFIG",
    "DX_QUALITY_SET",
    "DX_REMOTE_CACHE_READ_ONLY",
    "DX_RUST_SETTINGS",
];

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
    if !wrappers(workspace, host).is_empty() {
        return None;
    }
    keyed(String::new(), workspace, startup, host)
}

#[inline]
#[must_use]
pub fn wrapped_environment(
    workspace: &Path,
    startup: &[String],
    host: &Host,
    options: &str,
) -> Option<String> {
    let fingerprint = wrapper_fingerprint(workspace, host)?;
    keyed(
        format!("wrapped {fingerprint} {options}\n"),
        workspace,
        startup,
        host,
    )
}

fn keyed(mut text: String, workspace: &Path, startup: &[String], host: &Host) -> Option<String> {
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
pub fn wrappers(workspace: &Path, host: &Host) -> Vec<PathBuf> {
    let mut dirs = BTreeSet::from([String::from("tools")]);
    dirs.extend(host.var(WRAPPER_DIRECTORY));
    for dir in [Some(workspace.to_path_buf()), host.home()]
        .into_iter()
        .flatten()
    {
        if let Ok(text) = fs::read_to_string(dir.join(".bazeliskrc")) {
            dirs.extend(text.lines().filter_map(|line| {
                let (name, value) = line.split_once('=')?;
                (!line.starts_with('#') && name.trim() == WRAPPER_DIRECTORY)
                    .then(|| value.trim().to_owned())
            }));
        }
    }
    let os = Os::host();
    let os_name = match os {
        Os::Macos => "darwin",
        other => other.as_str(),
    };
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    let ext = os.exe_suffix();
    let mut suffixes = vec![
        format!(".{os_name}-{arch}{ext}"),
        format!(".{arch}{ext}"),
        ext.to_owned(),
    ];
    if os == Os::Windows {
        suffixes.extend([".ps1", ".bat", ""].map(str::to_owned));
    }
    let mut found = Vec::new();
    for dir in dirs.iter().filter(|dir| !dir.is_empty()) {
        let base = workspace
            .join(dir.trim_start_matches(['/', '\\']))
            .join("bazel");
        for suffix in &suffixes {
            let mut name = base.clone().into_os_string();
            name.push(suffix);
            let candidate = PathBuf::from(name);
            let runnable = match fs::metadata(&candidate) {
                Ok(meta) => !meta.is_dir(),
                Err(error) => error.kind() != io::ErrorKind::NotFound,
            };
            if runnable && !found.contains(&candidate) {
                found.push(candidate);
            }
        }
    }
    found
}

#[inline]
#[must_use]
pub fn probe_argv(argv: &[String], verb: &str) -> Option<Vec<String>> {
    let program = argv.first()?;
    let options: &[&str] = match verb {
        "query" => &[EMPTY_QUERY],
        "fetch" => &["--repo=@bazel_tools"],
        "run" => &[
            "--nobuild",
            "--noallow_analysis_cache_discard",
            RUN_RESIDUE,
            INVALID_TARGET,
        ],
        _ => &[
            "--nobuild",
            "--noallow_analysis_cache_discard",
            INVALID_TARGET,
        ],
    };
    Some(
        iter::once(program)
            .chain(startup_of(argv))
            .cloned()
            .chain(
                iter::once(verb)
                    .chain(options.iter().copied())
                    .map(String::from),
            )
            .collect(),
    )
}

#[inline]
#[must_use]
pub fn with_build_events(argv: &[String], bep: &Path) -> Option<Vec<String>> {
    let verb = startup_of(argv).len().checked_add(1)?;
    if verb >= argv.len() {
        return None;
    }
    let mut recorded = argv.to_vec();
    recorded.insert(
        verb.checked_add(1)?,
        format!("{BUILD_EVENT_FILE}{}", bep.display()),
    );
    Some(recorded)
}

#[inline]
#[must_use]
pub fn with_run_residue(argv: &[String]) -> Vec<String> {
    let verb = startup_of(argv).len().saturating_add(1);
    let mut recorded = argv.to_vec();
    let options = argv.iter().take_while(|arg| *arg != "--");
    let mut given = options.skip(verb.saturating_add(1));
    if argv.get(verb).is_some_and(|name| name == "run") && !given.any(|arg| arg == RUN_RESIDUE) {
        recorded.insert(verb.saturating_add(1), RUN_RESIDUE.to_owned());
    }
    recorded
}

#[inline]
#[must_use]
pub fn wrapper_fingerprint(workspace: &Path, host: &Host) -> Option<String> {
    let wrappers = wrappers(workspace, host);
    if wrappers.is_empty() {
        return None;
    }
    fingerprint(workspace, &wrappers)
}

fn fingerprint(workspace: &Path, wrappers: &[PathBuf]) -> Option<String> {
    let mut text = String::new();
    for wrapper in wrappers {
        writeln!(text, "{} {}", content(wrapper)?, shown(workspace, wrapper)).ok()?;
    }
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

fn keyed_var(name: &str) -> bool {
    name.starts_with("BAZEL")
        || matches!(name, "REPIN" | "USE_BAZEL_VERSION")
        || DX_VARS.contains(&name)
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

    fn argv_of(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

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
            self.key_or_none(workspace, vars, exe).unwrap()
        }

        fn wrapped_key(&self) -> Option<String> {
            self.key_or_none(self.workspace.path(), &[], &self.bin.path().join("dx"))
        }

        fn host(&self, vars: &[(&str, &str)]) -> Host {
            self.host_running(vars, &self.bin.path().join("dx"))
        }

        fn host_running(&self, vars: &[(&str, &str)], exe: &Path) -> Host {
            let mut all: Vec<(String, String)> =
                [("HOME", self.home.path()), ("PATH", self.bin.path())]
                    .iter()
                    .map(|&(name, path)| (name.to_owned(), path.display().to_string()))
                    .collect();
            all.extend(
                vars.iter()
                    .map(|&(name, value)| (name.to_owned(), value.to_owned())),
            );
            Host::new(all, Some(exe.to_path_buf()))
        }

        fn key_or_none(
            &self,
            workspace: &Path,
            vars: &[(&str, &str)],
            exe: &Path,
        ) -> Option<String> {
            let startup = vec![format!(
                "--bazelrc={}",
                self.outside.path().join("extra.rc").display()
            )];
            environment(workspace, &startup, &self.host_running(vars, exe))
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
    fn the_key_moves_with_bazel_and_dx_variables_only() {
        let fixture = Fixture::new();
        let base = fixture.key(&[]);
        for (name, moves) in [
            ("BAZELISK_HOME", true),
            ("BAZEL_SH", true),
            ("CARGO_BAZEL_REPIN", false),
            ("REPIN", true),
            ("USE_BAZEL_VERSION", true),
            ("DX_CC_TOOLCHAINS", true),
            ("DX_QUALITY_SET", true),
            ("DX_RUST_SETTINGS", true),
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
        let other = dx_test_scratch::tempdir("dx-plan-stamp-key-");
        write(other.path(), ".bazelrc", WORKSPACE_RC).unwrap();
        assert_eq!(fixture.key_in(other.path(), &[]), fixture.key(&[]));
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

    #[test]
    fn wrappers_are_the_files_bazelisk_would_run_instead_of_bazel() {
        let os = match Os::host() {
            Os::Macos => "darwin",
            other => other.as_str(),
        };
        let arch = match env::consts::ARCH {
            "aarch64" => "arm64",
            other => other,
        };
        let ext = Os::host().exe_suffix();
        let windows = Os::host() == Os::Windows;
        let cases = [
            ("tools/bazel".to_owned(), &[][..], true),
            (format!("tools/bazel.{os}-{arch}{ext}"), &[][..], true),
            (format!("tools/bazel.{arch}{ext}"), &[][..], true),
            (format!("tools/bazel{ext}"), &[][..], true),
            ("tools/bazel.bat".to_owned(), &[][..], windows),
            ("tools/bazel.ps1".to_owned(), &[][..], windows),
            ("tools/bazel/BUILD.bazel".to_owned(), &[][..], false),
            ("tools/bazel.rc".to_owned(), &[][..], false),
            ("tools/bazel.bzl".to_owned(), &[][..], false),
            ("tools/bazel.freebsd-sparc".to_owned(), &[][..], false),
            ("ci/bazel".to_owned(), &[][..], false),
            (
                "ci/bazel".to_owned(),
                &[("BAZELISK_WRAPPER_DIRECTORY", "ci")][..],
                true,
            ),
            (
                "tools/bazel".to_owned(),
                &[("BAZELISK_WRAPPER_DIRECTORY", "ci")][..],
                true,
            ),
        ];
        for (rel, vars, found) in cases {
            let fixture = Fixture::new();
            write(
                fixture.workspace.path(),
                &rel,
                "exec \"$BAZEL_REAL\" \"$@\"\n",
            )
            .unwrap();
            assert_eq!(
                !wrappers(fixture.workspace.path(), &fixture.host(vars)).is_empty(),
                found,
                "{rel} {vars:?}"
            );
        }
        for dir in [Dir::Workspace, Dir::Home] {
            let fixture = Fixture::new();
            write(fixture.workspace.path(), "ci/bazel", "x\n").unwrap();
            write(
                fixture.dir(dir),
                ".bazeliskrc",
                "# BAZELISK_WRAPPER_DIRECTORY=no\nBAZELISK_WRAPPER_DIRECTORY = ci\n",
            )
            .unwrap();
            assert_eq!(
                wrappers(fixture.workspace.path(), &fixture.host(&[])),
                vec![fixture.workspace.path().join("ci/bazel")]
            );
        }
    }

    #[test]
    fn a_wrapper_keys_only_on_the_options_its_probe_reported_and_its_own_files() {
        let fixture = Fixture::new();
        let workspace = fixture.workspace.path();
        let startup = Vec::new();
        let host = fixture.host(&[]);
        assert_eq!(wrapped_environment(workspace, &startup, &host, "o"), None);
        write(workspace, "tools/bazel", "x\n").unwrap();
        assert_eq!(fixture.wrapped_key(), None);
        let first = wrapped_environment(workspace, &startup, &host, "o").expect("wrapped");
        assert_ne!(
            wrapped_environment(workspace, &startup, &host, "p").expect("wrapped"),
            first
        );
        write(workspace, "tools/bazel", "y\n").unwrap();
        assert_ne!(
            wrapped_environment(workspace, &startup, &host, "o").expect("wrapped"),
            first
        );
    }

    #[test]
    fn a_probe_keeps_the_program_and_startup_options_and_queries_nothing() {
        let argv = argv_of(&[
            "bazel",
            "--bazelrc=ci.rc",
            "cquery",
            "--keep_going",
            "//...",
        ]);
        assert_eq!(
            probe_argv(&argv, "query"),
            Some(argv_of(&["bazel", "--bazelrc=ci.rc", "query", "set()"]))
        );
        assert_eq!(probe_argv(&[], "query"), None);
    }

    #[test]
    fn a_verb_probe_loads_the_options_of_the_verb_and_stops_before_analysis() {
        let argv = argv_of(&["bazel", "--bazelrc=ci.rc", "query", "//..."]);
        for verb in ["build", "test", "coverage"] {
            assert_eq!(
                probe_argv(&argv, verb),
                Some(argv_of(&[
                    "bazel",
                    "--bazelrc=ci.rc",
                    verb,
                    "--nobuild",
                    "--noallow_analysis_cache_discard",
                    "//:",
                ]))
            );
        }
        assert_eq!(
            probe_argv(&argv, "run"),
            Some(argv_of(&[
                "bazel",
                "--bazelrc=ci.rc",
                "run",
                "--nobuild",
                "--noallow_analysis_cache_discard",
                "--experimental_run_bep_event_include_residue",
                "//:",
            ]))
        );
        assert_eq!(
            probe_argv(&argv, "fetch"),
            Some(argv_of(&[
                "bazel",
                "--bazelrc=ci.rc",
                "fetch",
                "--repo=@bazel_tools"
            ]))
        );
    }

    #[test]
    fn a_launch_writes_its_build_event_file_after_the_verb() {
        let bep = Path::new("/t/bep");
        assert_eq!(
            with_build_events(
                &argv_of(&["bazel", "--output_base=/o", "run", "--a", "--", "//x"]),
                bep
            ),
            Some(argv_of(&[
                "bazel",
                "--output_base=/o",
                "run",
                "--build_event_binary_file=/t/bep",
                "--a",
                "--",
                "//x"
            ]))
        );
        assert_eq!(with_build_events(&argv_of(&["bazel"]), bep), None);
    }

    #[test]
    fn a_run_reports_its_whole_command_line_to_its_build_event_file() {
        let run = argv_of(&["bazel", "--output_base=/o", "run", "//:a", "--", "--x"]);
        let shown = argv_of(&[
            "bazel",
            "--output_base=/o",
            "run",
            "--experimental_run_bep_event_include_residue",
            "//:a",
            "--",
            "--x",
        ]);
        assert_eq!(with_run_residue(&run), shown);
        assert_eq!(with_run_residue(&shown), shown);
        let passed_on = argv_of(&[
            "bazel",
            "run",
            "//:a",
            "--",
            "--experimental_run_bep_event_include_residue",
        ]);
        assert_eq!(
            with_run_residue(&passed_on),
            argv_of(&[
                "bazel",
                "run",
                "--experimental_run_bep_event_include_residue",
                "//:a",
                "--",
                "--experimental_run_bep_event_include_residue",
            ])
        );
        for other in [
            argv_of(&["bazel", "build", "//:a"]),
            argv_of(&["bazel", "query", "run"]),
            argv_of(&["bazel"]),
        ] {
            assert_eq!(with_run_residue(&other), other);
        }
    }
}
