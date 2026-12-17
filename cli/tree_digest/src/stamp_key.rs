use core::cell::RefCell;
use core::fmt::Write as _;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use dx_path::host::Os;
use dx_path_resolve::lookup::find_command_in;
use dx_process::rc::sections::{load_rc, load_rc_files};

const WRAPPER_DIRECTORY: &str = "BAZELISK_WRAPPER_DIRECTORY";

const BUILD_EVENT_FILE: &str = "--build_event_binary_file=";

const WORKSPACE_PREFIX: &str = "%workspace%/";

const LEDGER_LOCK_WAIT: Duration = Duration::from_secs(30);

const EMPTY_QUERY: &str = "set()";

pub const QUERY_VERBS: [&str; 2] = ["query", "cquery"];

pub const PROBED_VERBS: [&str; 4] = ["build", "test", "coverage", "fetch"];

static OBSERVED: Mutex<BTreeMap<PathBuf, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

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

    fn var(&self, name: &str) -> Option<String> {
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
    match wrapped(workspace, host) {
        Wrapped::Absent => {}
        Wrapped::Unrecorded => return None,
        Wrapped::Recorded { ref digest, .. } => writeln!(text, "wrapped {digest}").ok()?,
    }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrapped {
    Absent,
    Unrecorded,
    Recorded { digest: String, files: Vec<PathBuf> },
}

#[inline]
#[must_use]
pub fn wrapped(workspace: &Path, host: &Host) -> Wrapped {
    let wrappers = wrappers(workspace, host);
    if wrappers.is_empty() {
        return Wrapped::Absent;
    }
    let recorded = fingerprint(workspace, &wrappers).and_then(|fingerprint| {
        let sources = ledger(workspace, &fingerprint)?;
        let reads = recorded_reads(|read_file| {
            drop(load_rc_files(workspace, read_file, &sources));
        })?;
        let mut text = format!("wrapper {fingerprint}\n");
        for (path, digest) in &reads {
            writeln!(text, "wrapped-rc {digest} {}", shown(workspace, path)).ok()?;
        }
        Some((dx_digest::sha256_hex(text.as_bytes()), reads))
    });
    match recorded {
        None => Wrapped::Unrecorded,
        Some((digest, reads)) => Wrapped::Recorded {
            digest,
            files: wrappers
                .into_iter()
                .chain(reads.into_iter().map(|(path, _)| path))
                .collect(),
        },
    }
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
pub fn stored_set(workspace: &Path, sources: &[PathBuf]) -> BTreeSet<String> {
    let canonical = fs::canonicalize(workspace).ok();
    let roots: Vec<&Path> = [Some(workspace), canonical.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    sources
        .iter()
        .map(|path| {
            roots
                .iter()
                .find_map(|root| path.strip_prefix(root).ok())
                .map_or_else(
                    || path.display().to_string(),
                    |rel| format!("{WORKSPACE_PREFIX}{}", dx_path::posix(rel)),
                )
        })
        .collect()
}

#[inline]
pub fn observe(workspace: &Path, sources: &[PathBuf]) {
    let set = stored_set(workspace, sources);
    OBSERVED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(workspace.to_path_buf())
        .or_default()
        .extend(set);
}

#[inline]
#[must_use]
pub fn observed(workspace: &Path) -> Option<String> {
    let held = OBSERVED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut text = String::new();
    for source in held.get(workspace)? {
        writeln!(text, "{source}").ok()?;
    }
    Some(dx_digest::sha256_hex(text.as_bytes()))
}

#[inline]
#[must_use]
pub fn probe_argv(argv: &[String], verb: &str) -> Option<Vec<String>> {
    let program = argv.first()?;
    let options: &[&str] = match verb {
        "query" => &[EMPTY_QUERY],
        "fetch" => &["--repo=@bazel_tools"],
        _ => &["--nobuild", "--noallow_analysis_cache_discard"],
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
pub fn record_rc_sources(workspace: &Path, host: &Host, sources: &[PathBuf]) -> io::Result<()> {
    let wrappers = wrappers(workspace, host);
    if wrappers.is_empty() {
        return Ok(());
    }
    let Some(fingerprint) = fingerprint(workspace, &wrappers) else {
        return Ok(());
    };
    let sources = stored_set(workspace, sources);
    let path = dx_path::state::rc_sources_path(workspace);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut lock = path.clone().into_os_string();
    lock.push(".lock");
    let _held = dx_atomic_fs::lease::acquire_exclusive_at(Path::new(&lock), LEDGER_LOCK_WAIT)?;
    let known: Option<BTreeSet<String>> = ledger_lines(workspace, &fingerprint);
    if known
        .as_ref()
        .is_some_and(|known| known.is_superset(&sources))
    {
        return Ok(());
    }
    let mut all = known.unwrap_or_default();
    all.extend(sources);
    let mut text = format!("{fingerprint}\n");
    for source in &all {
        writeln!(text, "{source}").map_err(io::Error::other)?;
    }
    dx_atomic_fs::write_scratch(&path, text.as_bytes())
}

#[inline]
#[must_use]
pub fn recorded_argv(argv: &[String], bep: &Path, verbs: &[&str]) -> Option<Vec<String>> {
    let verb = startup_of(argv).len().checked_add(1)?;
    if !verbs.contains(&argv.get(verb)?.as_str())
        || argv.iter().any(|arg| arg.starts_with("--build_event"))
    {
        return None;
    }
    let mut recorded = argv.to_vec();
    recorded.insert(
        verb.checked_add(1)?,
        format!("{BUILD_EVENT_FILE}{}", bep.display()),
    );
    Some(recorded)
}

fn fingerprint(workspace: &Path, wrappers: &[PathBuf]) -> Option<String> {
    let mut text = String::new();
    for wrapper in wrappers {
        writeln!(text, "{} {}", content(wrapper)?, shown(workspace, wrapper)).ok()?;
    }
    Some(dx_digest::sha256_hex(text.as_bytes()))
}

fn ledger_lines(workspace: &Path, fingerprint: &str) -> Option<BTreeSet<String>> {
    let text = fs::read_to_string(dx_path::state::rc_sources_path(workspace)).ok()?;
    let mut lines = text.lines();
    (lines.next()? == fingerprint).then(|| lines.map(str::to_owned).collect())
}

fn ledger(workspace: &Path, fingerprint: &str) -> Option<Vec<PathBuf>> {
    Some(
        ledger_lines(workspace, fingerprint)?
            .iter()
            .map(|line| {
                line.strip_prefix(WORKSPACE_PREFIX)
                    .map_or_else(|| PathBuf::from(line), |rel| workspace.join(rel))
            })
            .collect(),
    )
}

fn recorded_reads(
    load: impl FnOnce(&dyn Fn(&Path) -> Option<String>),
) -> Option<Vec<(PathBuf, String)>> {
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
    load(&read_file);
    read.into_inner()
        .into_iter()
        .map(|(path, digest)| Some((path, digest?)))
        .collect()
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
    let env_get = |name: &str| host.var(name);
    let reads = recorded_reads(|read_file| {
        drop(load_rc(&env_get, workspace, read_file, true, startup));
    })?;
    for (path, digest) in reads {
        writeln!(text, "rc {digest} {}", shown(workspace, &path)).ok()?;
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
            format!("{WORKSPACE_PREFIX}{}", parts.join("/"))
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

        fn record(&self, rels: &[&str]) {
            let sources: Vec<PathBuf> = rels
                .iter()
                .map(|rel| self.workspace.path().join(rel))
                .collect();
            record_rc_sources(self.workspace.path(), &self.host(&[]), &sources).unwrap();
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
    fn a_wrapper_without_recorded_rc_files_has_no_key() {
        let fixture = Fixture::new();
        write(fixture.workspace.path(), "tools/bazel", "x\n").unwrap();
        assert_eq!(fixture.wrapped_key(), None);
        assert_eq!(
            wrapped(fixture.workspace.path(), &fixture.host(&[])),
            Wrapped::Unrecorded
        );
    }

    #[test]
    fn the_key_moves_with_the_rc_files_a_wrapper_made_bazel_load() {
        let cases = [
            ("ci.rc", "build --jobs=9\n", true),
            ("shared.rc", "build --jobs=9\n", true),
            ("local.rc", "build --jobs=9\n", true),
            ("tools/bazel.bzl", "x = 1\n", false),
            ("other.rc", "build --jobs=9\n", false),
        ];
        for (rel, text, moves) in cases {
            let fixture = Fixture::new();
            let workspace = fixture.workspace.path();
            write(workspace, "tools/bazel", "x\n").unwrap();
            write(
                workspace,
                "ci.rc",
                "import %workspace%/shared.rc\ntry-import %workspace%/local.rc\n",
            )
            .unwrap();
            write(workspace, "shared.rc", "build -c opt\n").unwrap();
            fixture.record(&["ci.rc"]);
            let before = fixture.wrapped_key().expect("recorded");
            write(workspace, rel, text).unwrap();
            assert_eq!(fixture.wrapped_key().unwrap() != before, moves, "{rel}");
        }
    }

    #[test]
    fn concurrent_records_keep_every_rc_file() {
        let fixture = Fixture::new();
        let workspace = fixture.workspace.path();
        write(workspace, "tools/bazel", "x\n").unwrap();
        let host = fixture.host(&[]);
        let names: Vec<String> = (0..64).map(|index| format!("rc{index}.rc")).collect();
        std::thread::scope(|scope| {
            for chunk in names.chunks(4) {
                let host = &host;
                drop(scope.spawn(move || {
                    for name in chunk {
                        record_rc_sources(workspace, host, &[workspace.join(name)]).unwrap();
                    }
                }));
            }
        });
        let Wrapped::Recorded { files, .. } = wrapped(workspace, &host) else {
            panic!("recorded");
        };
        for name in &names {
            assert!(files.contains(&workspace.join(name)), "{name}");
        }
    }

    #[test]
    fn a_moved_workspace_keys_on_its_own_rc_files() {
        let fixture = Fixture::new();
        let scratch = dx_test_scratch::tempdir("dx-plan-stamp-key-move-");
        let before = scratch.path().join("w");
        let after = scratch.path().join("w2");
        write(&before, "tools/bazel", "x\n").unwrap();
        write(&before, "ci.rc", "build -c opt\n").unwrap();
        let host = fixture.host(&[]);
        record_rc_sources(&before, &host, &[before.join("ci.rc")]).unwrap();
        let Wrapped::Recorded { digest, .. } = wrapped(&before, &host) else {
            panic!("recorded");
        };
        fs::rename(&before, &after).unwrap();
        write(&after, "ci.rc", "build -c dbg\n").unwrap();
        let Wrapped::Recorded {
            digest: moved,
            files,
        } = wrapped(&after, &host)
        else {
            panic!("recorded after the move");
        };
        assert_ne!(moved, digest);
        assert_eq!(files, vec![after.join("tools/bazel"), after.join("ci.rc")]);
    }

    #[test]
    fn observations_key_on_the_rc_files_this_process_saw_bazel_load() {
        let scratch = dx_test_scratch::tempdir("dx-plan-stamp-key-observed-");
        let workspace = scratch.path();
        assert_eq!(observed(workspace), None);
        observe(workspace, &[workspace.join("a.rc")]);
        let first = observed(workspace).expect("observed");
        observe(workspace, &[workspace.join("a.rc")]);
        assert_eq!(observed(workspace).as_deref(), Some(first.as_str()));
        observe(workspace, &[workspace.join("ci.rc")]);
        assert_ne!(observed(workspace).expect("observed"), first);
        assert_eq!(observed(&workspace.join("other")), None);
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
    fn a_verb_probe_loads_the_rc_files_of_the_verb_and_builds_nothing() {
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
                ]))
            );
        }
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
    fn a_wrapper_edit_drops_the_record_and_the_same_wrapper_adds_to_it() {
        let fixture = Fixture::new();
        let workspace = fixture.workspace.path();
        write(workspace, "tools/bazel", "x\n").unwrap();
        write(workspace, "a.rc", "build -c opt\n").unwrap();
        write(workspace, "b.rc", "build -c dbg\n").unwrap();
        fixture.record(&["a.rc"]);
        fixture.record(&["b.rc"]);
        let both = fixture.wrapped_key().expect("recorded");
        write(workspace, "a.rc", "build -c fastbuild\n").unwrap();
        assert_ne!(fixture.wrapped_key().unwrap(), both, "the union keeps a.rc");
        write(workspace, "tools/bazel", "y\n").unwrap();
        assert_eq!(
            fixture.wrapped_key(),
            None,
            "an edited wrapper is unrecorded"
        );
        fixture.record(&["b.rc"]);
        let only_b = fixture.wrapped_key().expect("recorded again");
        write(workspace, "a.rc", "build -c opt\n").unwrap();
        assert_eq!(
            fixture.wrapped_key().unwrap(),
            only_b,
            "a.rc left the record"
        );
        let Wrapped::Recorded { files, .. } = wrapped(workspace, &fixture.host(&[])) else {
            panic!("recorded");
        };
        assert_eq!(
            files,
            vec![workspace.join("tools/bazel"), workspace.join("b.rc")]
        );
    }

    #[test]
    fn without_a_wrapper_a_record_changes_nothing() {
        let fixture = Fixture::new();
        let workspace = fixture.workspace.path();
        let before = fixture.key(&[]);
        write(workspace, "ci.rc", "build -c opt\n").unwrap();
        write(workspace, "tools/bazel", "x\n").unwrap();
        fixture.record(&["ci.rc"]);
        fs::remove_file(workspace.join("tools/bazel")).unwrap();
        assert_eq!(fixture.key(&[]), before);
        write(workspace, "ci.rc", "build -c dbg\n").unwrap();
        assert_eq!(fixture.key(&[]), before);
        assert_eq!(wrapped(workspace, &fixture.host(&[])), Wrapped::Absent);
    }

    #[test]
    fn queries_and_probed_verbs_write_their_build_event_file() {
        let bep = Path::new("/t/bep");
        assert_eq!(
            recorded_argv(
                &argv_of(&["bazel", "--output_base=/o", "cquery", "--a", "--", "//x"]),
                bep,
                &QUERY_VERBS
            ),
            Some(argv_of(&[
                "bazel",
                "--output_base=/o",
                "cquery",
                "--build_event_binary_file=/t/bep",
                "--a",
                "--",
                "//x"
            ]))
        );
        assert_eq!(
            recorded_argv(&argv_of(&["bazel", "query", "//x"]), bep, &QUERY_VERBS),
            Some(argv_of(&[
                "bazel",
                "query",
                "--build_event_binary_file=/t/bep",
                "//x"
            ]))
        );
        for verb in PROBED_VERBS {
            assert_eq!(
                recorded_argv(&argv_of(&["bazel", verb, "--nobuild"]), bep, &PROBED_VERBS),
                Some(argv_of(&[
                    "bazel",
                    verb,
                    "--build_event_binary_file=/t/bep",
                    "--nobuild"
                ]))
            );
        }
        assert_eq!(
            recorded_argv(&argv_of(&["bazel", "build", "//x"]), bep, &QUERY_VERBS),
            None
        );
        for words in [
            &["bazel", "run", "//x"][..],
            &["bazel", "info", "output_base"][..],
            &["bazel", "mod", "graph"][..],
            &["bazel", "query", "--build_event_json_file=/j", "//x"][..],
            &["bazel"][..],
        ] {
            assert_eq!(
                recorded_argv(&argv_of(words), bep, &QUERY_VERBS),
                None,
                "{words:?}"
            );
        }
    }
}
