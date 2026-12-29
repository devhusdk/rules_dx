pub mod check;
pub mod git_refs;
mod http;
mod marked;
mod model;
mod scratch;

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::strings;
    use std::sync::{Condvar, Mutex, PoisonError};

    struct Unreachable;

    impl Resolver for Unreachable {
        fn resolve(
            &self,
            _: &Scratch,
            _: Option<&Lock>,
            _: Option<&Lock>,
        ) -> Result<Resolution, Error> {
            Err(Error::new("resolve must not run".to_owned()))
        }

        fn sources(&self) -> Vec<String> {
            Vec::new()
        }
    }

    #[derive(Default)]
    struct Counting {
        asked: Mutex<Vec<String>>,
        changed: Condvar,
        flight: Mutex<Flight>,
        overlap: usize,
    }

    #[derive(Default)]
    struct Flight {
        now: usize,
        peak: usize,
    }

    impl Counting {
        fn overlapping(overlap: usize) -> Self {
            Self {
                overlap,
                ..Self::default()
            }
        }

        fn peak(&self) -> usize {
            self.flight
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .peak
        }
    }

    impl Download for Counting {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            Ok(url.as_bytes().to_vec())
        }
    }

    impl Fetch for Counting {
        fn sha256(&self, url: &str) -> Result<String, Error> {
            {
                let mut flight = self.flight.lock().unwrap_or_else(PoisonError::into_inner);
                flight.now = flight.now.saturating_add(1);
                flight.peak = flight.peak.max(flight.now);
            }
            self.changed.notify_all();
            let (mut settled, _) = self
                .changed
                .wait_timeout_while(
                    self.flight.lock().unwrap_or_else(PoisonError::into_inner),
                    dx_test_wait::time_left(),
                    |state| state.peak < self.overlap,
                )
                .unwrap_or_else(PoisonError::into_inner);
            settled.now = settled.now.saturating_sub(1);
            drop(settled);
            self.asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(url.to_owned());
            if url.ends_with("/missing") {
                return Err(Error::new("HTTP 404"));
            }
            Ok(dx_digest::sha256_hex(url.as_bytes()))
        }
    }

    #[test]
    fn tool_paths_splits_tool_flags_from_the_rest() {
        let scratch = dx_test_scratch::tempdir("dx-lock-tools-");
        let root = scratch.path();
        let java = root.join("java");
        let jar = root.join("r.jar");
        let args = vec![
            "--check".to_owned(),
            format!("--jar={}", jar.display()),
            format!("--java={}", java.display()),
            "--dir=/x".to_owned(),
        ];
        let (paths, rest) = tool_paths(&args, ["--java", "--jar"]).expect("tool paths");
        assert_eq!(paths, [java, jar]);
        assert_eq!(rest, strings(&["--check", "--dir=/x"]));
    }

    #[test]
    fn tool_paths_rejects_a_missing_flag() {
        let error = tool_paths(&strings(&["--check"]), ["--java"]).expect_err("missing");
        assert_eq!(error.to_string(), "--java is missing");
    }

    #[test]
    fn tool_paths_rejects_a_repeated_flag() {
        let scratch = dx_test_scratch::tempdir("dx-lock-repeat-");
        let java = format!("--java={}", scratch.path().join("java").display());
        let error = tool_paths(&[java.clone(), java], ["--java"]).expect_err("repeated");
        assert_eq!(error.to_string(), "--java is given twice");
    }

    #[test]
    fn tool_paths_rejects_a_relative_path() {
        let error = tool_paths(&strings(&["--java=bin/java"]), ["--java"]).expect_err("relative");
        assert_eq!(error.to_string(), "--java bin/java is not absolute");
    }

    fn dir_with(names: &[&str]) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-lock-");
        for name in names {
            fs::write(dir.path().join(name), "").expect("write");
        }
        dir
    }

    fn patterns(patterns: &[&str]) -> Vec<String> {
        patterns
            .iter()
            .map(|pattern| (*pattern).to_owned())
            .collect()
    }

    fn toy_spec() -> Spec {
        Spec {
            ecosystem: "toy".to_owned(),
            manifest: vec!["toy.json".to_owned()],
            state: Vec::new(),
        }
    }

    #[test]
    fn run_process_exits_2_on_bad_arguments() {
        assert_eq!(
            run_process(
                &toy_spec(),
                &Unreachable,
                &HttpFetch::new(),
                &["--bogus".to_owned()]
            ),
            2i32
        );
        assert_eq!(
            run_process(&toy_spec(), &Unreachable, &HttpFetch::new(), &[]),
            2i32
        );
    }

    #[test]
    fn a_locked_package_needs_the_same_name_version_and_only_url() {
        let mut two = package("two", "https://example.com/two");
        two.archives.push(two.archives[0].clone());
        let one = package("one", "https://example.com/one");
        let lock = lock_of(vec![one.clone(), two]);
        let url = "https://example.com/one";
        assert_eq!(lock.locked("one", "1.0.0", url), Some(&one));
        for (name, version, wanted) in [
            ("other", "1.0.0", url),
            ("one", "1.0.1", url),
            ("one", "1.0.0", "https://example.com/moved"),
            ("two", "1.0.0", "https://example.com/two"),
        ] {
            assert_eq!(lock.locked(name, version, wanted), None, "{name} {version}");
        }
    }

    #[test]
    fn warnings_go_to_the_file_that_the_caller_names() {
        let dir = dir_with(&[]);
        let path = dir.path().join("warnings");
        let warnings = strings(&["first", "second"]);
        assert_eq!(report_warnings(Some(&path), &warnings), Ok(()));
        assert_eq!(
            fs::read_to_string(&path).ok().as_deref(),
            Some("first\nsecond\n")
        );
    }

    #[test]
    fn run_hub_exits_2_for_an_ecosystem_with_no_hub() {
        let code = run_hub("demo", Spec::from, &[], |_, _, _| Box::new(Unreachable));
        assert_eq!(code, 2i32);
    }

    #[test]
    fn run_hub_gives_the_resolver_the_hub_and_its_spec() {
        let dir = dir_with(&["requirements.yml"]);
        let args = [
            "--check".to_owned(),
            format!("--dir={}", dir.path().display()),
        ];
        let mut seen = None;
        let code = run_hub("ansible", Spec::from, &args, |hub, spec, _| {
            seen = Some((hub.ecosystem.clone(), spec.clone()));
            Box::new(Unreachable)
        });
        let hub = dx_families::hub("ansible").expect("ansible is registered");
        assert_eq!(seen, Some(("ansible".to_owned(), Spec::from(hub))));
        assert_eq!(code, 1i32);
    }

    #[test]
    fn with_tools_exits_2_without_running_when_a_tool_is_missing() {
        let code = with_tools("toy_lock", ["--java"], &strings(&["--check"]), |_, _| 0i32);
        assert_eq!(code, 2i32);
    }

    #[test]
    fn with_tools_returns_the_exit_code_of_the_run() {
        let java = dx_test_scratch::tempdir("dx-lock-with-")
            .path()
            .join("java");
        let args = [format!("--java={}", java.display()), "--check".to_owned()];
        let code = with_tools("toy_lock", ["--java"], &args, |[found], rest| {
            assert_eq!(found, java);
            assert_eq!(rest, strings(&["--check"]));
            7i32
        });
        assert_eq!(code, 7i32);
    }

    #[test]
    fn run_process_exits_1_when_check_finds_the_lock_stale() {
        let dir = dir_with(&["toy.json"]);
        let args = [
            "--check".to_owned(),
            format!("--dir={}", dir.path().display()),
        ];
        assert_eq!(
            run_process(&toy_spec(), &Unreachable, &HttpFetch::new(), &args),
            1i32
        );
    }

    #[test]
    fn the_first_pattern_that_names_a_file_wins() {
        let dir = dir_with(&["b.opam", "a.opam", "a.opam.locked", "dune-project"]);
        assert_eq!(
            named_files(dir.path(), &patterns(&["missing.json", "*.opam", "*"])),
            Ok(vec!["a.opam".to_owned(), "b.opam".to_owned()])
        );
        assert_eq!(
            named_files(dir.path(), &patterns(&["*.json"])),
            Ok(Vec::new())
        );
    }

    #[test]
    fn every_pattern_adds_its_files() {
        let dir = dir_with(&["a.cabal", "b.cabal", "mix.lock", "README.md"]);
        assert_eq!(
            all_matches(
                &file_names(dir.path()).expect("list"),
                &patterns(&["*.cabal", "mix.lock"])
            ),
            Ok(vec![
                "a.cabal".to_owned(),
                "b.cabal".to_owned(),
                "mix.lock".to_owned()
            ])
        );
    }

    #[test]
    fn a_pattern_with_a_folder_finds_the_file_inside_it() {
        let dir = dir_with(&["libs.versions.toml", "other.toml"]);
        let wanted = patterns(&["gradle/libs.versions.toml"]);
        let found = || first_matches(&set_files(dir.path(), &wanted)?, &wanted);
        assert_eq!(found(), Ok(Vec::new()));
        let inner = dir.path().join("gradle");
        fs::create_dir_all(&inner).expect("folder");
        fs::write(inner.join("libs.versions.toml"), "").expect("file");
        assert_eq!(found(), Ok(wanted.clone()));
    }

    #[test]
    fn many_stars_match_in_linear_time() {
        let name = "a".repeat(64);
        let dir = dir_with(&[name.as_str()]);
        let no_match = format!("{}b", "*a".repeat(16));
        assert_eq!(named_files(dir.path(), &[no_match]), Ok(Vec::new()));
        let all = format!("{}*", "*a".repeat(16));
        assert_eq!(named_files(dir.path(), &[all]), Ok(vec![name]));
    }

    #[test]
    fn a_broken_pattern_is_an_error() {
        let dir = dir_with(&["a.opam"]);
        let error = named_files(dir.path(), &patterns(&["[.opam"]))
            .expect_err("an unclosed class is no glob");
        assert!(
            error.to_string().starts_with("file pattern [.opam: "),
            "{error}"
        );
        let second = all_matches(
            &file_names(dir.path()).expect("list"),
            &patterns(&["[.opam"]),
        )
        .expect_err("an unclosed class is no glob");
        assert!(!second.to_string().is_empty(), "{second}");
    }

    fn package(name: &str, url: &str) -> Package {
        Package {
            archives: vec![Archive {
                urls: vec![url.to_owned()],
                ..Archive::default()
            }],
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            ..Package::default()
        }
    }

    fn lock_of(packages: Vec<Package>) -> Lock {
        Lock {
            ecosystem: "fixture".to_owned(),
            inputs: BTreeMap::new(),
            packages,
            schema: SCHEMA,
        }
    }

    #[test]
    fn downloads_run_in_parallel_up_to_the_job_limit() {
        let packages = (0..3 * FETCH_JOBS)
            .map(|n| package(&format!("p{n}"), &format!("https://example.com/p{n}")))
            .collect();
        let mut lock = lock_of(packages);
        let fetch = Counting::overlapping(2);
        fill_all_digests(&mut lock, None, &fetch).expect("filled");
        let peak = fetch.peak();
        assert!((2..=FETCH_JOBS).contains(&peak), "peak {peak}");
        for entry in &lock.packages {
            for archive in &entry.archives {
                let url = archive.urls.first().expect("url");
                assert_eq!(archive.sha256, dx_digest::sha256_hex(url.as_bytes()));
            }
        }
    }

    #[test]
    fn a_download_counts_only_with_the_sha512_of_its_package() {
        let mirror = "https://example.com/mirror";
        let filled = |urls: &[&str]| {
            let mut wanted = package("a", mirror);
            wanted.archives = vec![Archive {
                sha512: dx_digest::sha512_hex(mirror.as_bytes()),
                urls: strings(urls),
                ..Archive::default()
            }];
            let mut lock = lock_of(vec![wanted]);
            fill_all_digests(&mut lock, None, &Counting::default())
                .map(|()| lock.packages.swap_remove(0).archives.swap_remove(0))
        };
        let urls = ["https://example.com/busy", mirror];
        assert_eq!(
            filled(&urls),
            Ok(Archive {
                sha256: dx_digest::sha256_hex(mirror.as_bytes()),
                urls: strings(&urls),
                ..Archive::default()
            })
        );
        assert_eq!(
            filled(&urls[..1]).map_err(|error| error.to_string()),
            Err(
                "package a 1.0.0 has no archive to read:\nhttps://example.com/busy: the download does not have the sha512 that the package names"
                    .to_owned()
            )
        );
    }

    #[test]
    fn the_same_urls_in_two_packages_are_fetched_once() {
        let shared = "https://example.com/shared";
        let mut lock = lock_of(vec![package("a", shared), package("b", shared)]);
        let fetch = Counting::default();
        fill_all_digests(&mut lock, None, &fetch).expect("filled");
        assert_eq!(*fetch.asked.lock().expect("asked"), vec![shared.to_owned()]);
        let digest = dx_digest::sha256_hex(shared.as_bytes());
        for entry in &lock.packages {
            assert_eq!(entry.archives.first().expect("archive").sha256, digest);
        }
    }

    #[test]
    fn digests_of_the_same_name_version_and_urls_come_from_the_old_lock() {
        let mut kept = package("a", "https://example.com/a");
        kept.archives[0].sha256 = "0".repeat(64);
        let mut other_version = package("a", "https://example.com/a2");
        other_version.version = "2.0.0".to_owned();
        other_version.archives[0].sha256 = "1".repeat(64);
        let old = lock_of(vec![kept, other_version]);
        let mut lock = lock_of(vec![
            package("a", "https://example.com/a"),
            package("a", "https://example.com/a2"),
        ]);
        let fetch = Counting::default();
        fill_all_digests(&mut lock, Some(&old), &fetch).expect("filled");
        assert_eq!(
            *fetch.asked.lock().expect("asked"),
            vec!["https://example.com/a2".to_owned()]
        );
        assert_eq!(lock.packages[0].archives[0].sha256, "0".repeat(64));
        assert_eq!(
            lock.packages[1].archives[0].sha256,
            dx_digest::sha256_hex(b"https://example.com/a2")
        );
    }

    #[test]
    fn one_missing_archive_among_many_fails_the_step() {
        let mut packages: Vec<Package> = (0..2 * FETCH_JOBS)
            .map(|n| package(&format!("p{n}"), &format!("https://example.com/p{n}")))
            .collect();
        packages.push(package("x", "https://example.com/missing"));
        let mut lock = lock_of(packages);
        let error =
            fill_all_digests(&mut lock, None, &Counting::default()).expect_err("a 404 fails");
        assert!(
            error
                .to_string()
                .contains("package x 1.0.0 has no archive to read"),
            "{error}"
        );
    }
}

extern crate alloc;
use alloc::collections::{BTreeMap, BTreeSet};
use core::error;
use core::fmt;
use core::iter::repeat_n;
use core::mem;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::path::{Path, PathBuf};

use globset::{Glob, GlobSetBuilder};

use dx_atomic_fs::path_io::{if_exists, read_reason};
pub use dx_conflict::is_conflict_marker;
use dx_error::stdio;
use dx_families::Hub;
pub use http::HttpFetch;
pub use marked::{INPUTS_MARKER, MarkedSet, recorded, run_marked};
pub use model::{Archive, Lock, Package, Resolution, SCHEMA};
pub use scratch::{RESOLVER_TIMEOUT, Scratch};
use std::env;
use std::fs;
use std::thread;

pub const USAGE: &str = "\
--dir <path>  the absolute directory of the dependency set
--check       compare only; exit 1 when the lock is stale
--upgrade <name>  resolve this package afresh; repeatable
--upgrade-all  resolve every package afresh";

const FETCH_JOBS: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    message: String,
    missing: bool,
}

impl Error {
    #[must_use]
    #[inline]
    pub const fn is_missing(&self) -> bool {
        self.missing
    }

    #[must_use]
    #[inline]
    pub fn missing<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self {
            message: message.into(),
            missing: true,
        }
    }

    #[must_use]
    #[inline]
    pub fn new<M>(message: M) -> Self
    where
        M: Into<String>,
    {
        Self {
            message: message.into(),
            missing: false,
        }
    }
}

impl fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl error::Error for Error {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Spec {
    pub ecosystem: String,
    pub manifest: Vec<String>,
    pub state: Vec<String>,
}

impl Spec {
    #[inline]
    pub fn digests(
        &self,
        sources: &[String],
        dir: &Path,
    ) -> Result<BTreeMap<String, String>, Error> {
        Inputs::of(self, sources, Vec::new(), dir)?.digests(dir, &[])
    }

    #[must_use]
    #[inline]
    pub fn lock_name(&self) -> String {
        format!("{}.lock.json", self.ecosystem)
    }
}

impl From<&Hub> for Spec {
    #[inline]
    fn from(hub: &Hub) -> Self {
        Self {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }
}

pub trait Resolver {
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        known: Option<&Lock>,
    ) -> Result<Resolution, Error>;

    #[inline]
    fn members(&self, _dir: &Path) -> Result<Vec<String>, Error> {
        Ok(Vec::new())
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }

    #[inline]
    fn toolchain_inputs(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    #[inline]
    fn warnings(&self, _lock: &Lock) -> Vec<String> {
        Vec::new()
    }

    #[inline]
    fn upgrade(&self, _scratch: &Scratch, _upgrade: &Upgrade<'_>) -> Result<(), Error> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Upgrade<'args> {
    All,
    Packages(&'args [String]),
}

impl Upgrade<'_> {
    #[inline]
    #[must_use]
    pub fn includes(&self, name: &str) -> bool {
        match *self {
            Self::All => true,
            Self::Packages(names) => names.iter().any(|wanted| wanted == name),
        }
    }
}

pub trait Download {
    fn bytes(&self, url: &str) -> Result<Vec<u8>, Error>;
}

pub trait Fetch: Download + Sync {
    fn sha256(&self, url: &str) -> Result<String, Error>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Fresh,
    Stale,
    Written,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Args {
    pub check: bool,
    pub dir: PathBuf,
    pub upgrade: Vec<String>,
    pub upgrade_all: bool,
}

impl Args {
    fn upgrade(&self) -> Option<Upgrade<'_>> {
        if self.upgrade_all {
            return Some(Upgrade::All);
        }
        (!self.upgrade.is_empty()).then_some(Upgrade::Packages(&self.upgrade))
    }

    #[inline]
    pub fn parse<I>(args: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = String>,
    {
        let mut dir_flag = None;
        let mut check = false;
        let mut upgrade = Vec::new();
        let mut upgrade_all = false;
        let mut items = args.into_iter();
        while let Some(arg) = items.next() {
            match arg.as_str() {
                "--check" => check = true,
                "--dir" => dir_flag = items.next(),
                "--upgrade" => upgrade.extend(items.next()),
                "--upgrade-all" => upgrade_all = true,
                other => match (
                    other.strip_prefix("--dir="),
                    other.strip_prefix("--upgrade="),
                ) {
                    (Some(value), _) => dir_flag = Some(value.to_owned()),
                    (_, Some(value)) => upgrade.push(value.to_owned()),
                    _ => return Err(Error::new(format!("unknown argument {other}\n{USAGE}"))),
                },
            }
        }
        let dir = PathBuf::from(
            dir_flag.ok_or_else(|| Error::new(format!("--dir is missing\n{USAGE}")))?,
        );
        if !dir.is_absolute() {
            return Err(Error::new(format!(
                "--dir {} is not absolute\n{USAGE}",
                dir.display()
            )));
        }
        if upgrade_all && !upgrade.is_empty() {
            return Err(Error::new("--upgrade-all and --upgrade cannot be combined"));
        }
        Ok(Self {
            check,
            dir,
            upgrade,
            upgrade_all,
        })
    }
}

struct Inputs {
    manifest: Vec<String>,
    members: Vec<String>,
    sources: Vec<String>,
    state: Vec<String>,
}

impl Inputs {
    fn copied(&self) -> impl Iterator<Item = &String> {
        self.in_set().chain(&self.members)
    }

    fn digests(
        &self,
        dir: &Path,
        toolchain: &[PathBuf],
    ) -> Result<BTreeMap<String, String>, Error> {
        let names: BTreeSet<&String> = self.in_set().collect();
        let paths: Vec<PathBuf> = names
            .into_iter()
            .map(|name| dir.join(name))
            .chain(toolchain.iter().cloned())
            .collect();
        let mut found = check::digests(&paths)?;
        for member in &self.members {
            let digest = dx_digest::sha256_hex(&read(&dir.join(member))?);
            drop(found.insert(member.clone(), digest));
        }
        Ok(found)
    }

    fn in_set(&self) -> impl Iterator<Item = &String> {
        self.manifest.iter().chain(&self.sources).chain(&self.state)
    }

    fn of(
        spec: &Spec,
        sources: &[String],
        members: Vec<String>,
        dir: &Path,
    ) -> Result<Self, Error> {
        let names = set_files(dir, &spec.manifest)?;
        let manifest = first_matches(&names, &spec.manifest)?;
        if manifest.is_empty() {
            return Err(Error::new(format!(
                "{} has no {}",
                dir.display(),
                spec.manifest.join(" or ")
            )));
        }
        let extra: Vec<String> = all_matches(&names, sources)?
            .into_iter()
            .filter(|name| !manifest.contains(name))
            .collect();
        let state = first_matches(&names, &spec.state)?;
        Ok(Self {
            manifest,
            members,
            sources: extra,
            state,
        })
    }
}

struct Job {
    name: String,
    sha512: String,
    urls: Vec<String>,
    version: String,
}

fn glob(pattern: &str) -> Result<Glob, Error> {
    Glob::new(pattern).map_err(|error| Error::new(format!("file pattern {pattern}: {error}")))
}

fn file_names(dir: &Path) -> Result<Vec<String>, Error> {
    let mut names = Vec::new();
    let entries =
        fs::read_dir(dir).map_err(|error| Error::new(format!("{}: {error}", dir.display())))?;
    for entry in entries {
        let item = entry.map_err(|error| Error::new(format!("{}: {error}", dir.display())))?;
        if item.path().is_file() {
            names.push(item.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

fn set_files(dir: &Path, patterns: &[String]) -> Result<Vec<String>, Error> {
    let mut names = file_names(dir)?;
    let folders: BTreeSet<&str> = patterns
        .iter()
        .filter_map(|pattern| Some(pattern.rsplit_once('/')?.0))
        .collect();
    for folder in folders {
        let inner = dir.join(folder);
        if inner.is_dir() {
            names.extend(
                file_names(&inner)?
                    .into_iter()
                    .map(|name| format!("{folder}/{name}")),
            );
        }
    }
    Ok(names)
}

fn named_files(dir: &Path, patterns: &[String]) -> Result<Vec<String>, Error> {
    first_matches(&file_names(dir)?, patterns)
}

fn first_matches(names: &[String], patterns: &[String]) -> Result<Vec<String>, Error> {
    for pattern in patterns {
        let matcher = glob(pattern)?.compile_matcher();
        let found: Vec<String> = names
            .iter()
            .filter(|name| matcher.is_match(name))
            .cloned()
            .collect();
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(Vec::new())
}

fn all_matches(names: &[String], patterns: &[String]) -> Result<Vec<String>, Error> {
    let mut builder = GlobSetBuilder::new();
    let mut adding = &mut builder;
    for pattern in patterns {
        adding = adding.add(glob(pattern)?);
    }
    let globs = builder
        .build()
        .map_err(|error| Error::new(format!("file patterns {patterns:?}: {error}")))?;
    Ok(names
        .iter()
        .filter(|name| globs.is_match(name))
        .cloned()
        .collect())
}

fn without_state(lock: &Lock, patterns: &[String]) -> Result<Lock, Error> {
    let recorded: Vec<String> = lock.inputs.keys().cloned().collect();
    let state = all_matches(&recorded, patterns)?;
    let mut bare = lock.clone();
    bare.inputs.retain(|name, _| !state.contains(name));
    Ok(bare)
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    dx_atomic_fs::write_user_file(path, bytes)
        .map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

fn queue_missing(
    packages: &mut [Package],
    previous: Option<&[Package]>,
    queued: &mut BTreeSet<Vec<String>>,
    jobs: &mut Vec<Job>,
) {
    let mut known: BTreeMap<(&str, &str), &[Archive]> = BTreeMap::new();
    for entry in previous.unwrap_or_default() {
        let _first = known
            .entry((entry.name.as_str(), entry.version.as_str()))
            .or_insert(entry.archives.as_slice());
    }
    for entry in packages {
        let Package {
            ref name,
            ref version,
            ref mut archives,
            ..
        } = *entry;
        let before = known
            .get(&(name.as_str(), version.as_str()))
            .copied()
            .unwrap_or_default();
        for wanted in archives {
            let sha512 = mem::take(&mut wanted.sha512);
            if !wanted.sha256.is_empty() {
                continue;
            }
            match before.iter().find(|archive| archive.urls == wanted.urls) {
                Some(archive) => archive.sha256.clone_into(&mut wanted.sha256),
                None if queued.insert(wanted.urls.clone()) => jobs.push(Job {
                    name: name.clone(),
                    sha512,
                    urls: wanted.urls.clone(),
                    version: version.clone(),
                }),
                None => {}
            }
        }
    }
}

fn fill_all_digests(lock: &mut Lock, old: Option<&Lock>, fetch: &dyn Fetch) -> Result<(), Error> {
    let mut jobs: Vec<Job> = Vec::new();
    let mut queued = BTreeSet::new();
    queue_missing(
        &mut lock.packages,
        old.map(|prior| prior.packages.as_slice()),
        &mut queued,
        &mut jobs,
    );
    let digests = fetched_all(&jobs, fetch)?;
    for entry in &mut lock.packages {
        for wanted in &mut entry.archives {
            if wanted.sha256.is_empty()
                && let Some(digest) = digests.get(&wanted.urls)
            {
                digest.clone_into(&mut wanted.sha256);
            }
        }
    }
    Ok(())
}

fn fetched_all(jobs: &[Job], fetch: &dyn Fetch) -> Result<BTreeMap<Vec<String>, String>, Error> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let worker = || {
        let mut found = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(index) else {
                break;
            };
            let result = fetched(fetch, job);
            if result.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            found.push((index, &job.urls, result));
        }
        found
    };
    let mut results = thread::scope(|scope| {
        let workers: Vec<_> = repeat_n(worker, jobs.len().min(FETCH_JOBS))
            .map(|work| scope.spawn(work))
            .collect();
        let mut joined = Vec::new();
        for handle in workers {
            joined.extend(
                handle
                    .join()
                    .ok()
                    .ok_or_else(|| Error::new("an archive download thread panicked"))?,
            );
        }
        Ok::<_, Error>(joined)
    })?;
    results.sort_by_key(|entry| entry.0);
    let mut digests = BTreeMap::new();
    let mut failures = Vec::new();
    for (_, urls, result) in results {
        match result {
            Ok(digest) => {
                drop(digests.insert(urls.clone(), digest));
            }
            Err(error) => failures.push(error.to_string()),
        }
    }
    if failures.is_empty() {
        Ok(digests)
    } else {
        Err(Error::new(failures.join("\n")))
    }
}

fn digest(fetch: &dyn Fetch, url: &str, sha512: &str) -> Result<String, Error> {
    if sha512.is_empty() {
        return fetch.sha256(url);
    }
    let body = fetch.bytes(url)?;
    if dx_digest::sha512_hex(&body) == sha512 {
        Ok(dx_digest::sha256_hex(&body))
    } else {
        Err(Error::new(
            "the download does not have the sha512 that the package names",
        ))
    }
}

fn fetched(fetch: &dyn Fetch, job: &Job) -> Result<String, Error> {
    let mut failures = Vec::new();
    for url in &job.urls {
        match digest(fetch, url, &job.sha512) {
            Ok(digest) if dx_digest::is_sha256_hex(&digest) => return Ok(digest),
            Ok(digest) => failures.push(format!("{url}: got the digest {digest:?}")),
            Err(error) => failures.push(format!("{url}: {error}")),
        }
    }
    Err(Error::new(format!(
        "package {} {} has no archive to read:\n{}",
        job.name,
        job.version,
        failures.join("\n")
    )))
}

fn previous(spec: &Spec, bytes: &[u8]) -> Result<Lock, Error> {
    let name = spec.lock_name();
    if let Some(conflict) = dx_conflict::conflict_in(&String::from_utf8_lossy(bytes)) {
        return Err(Error::new(format!("{name} has a {conflict}")));
    }
    core::str::from_utf8(bytes)
        .map_err(|error| Error::new(error.to_string()))
        .and_then(Lock::from_json)
        .map_err(|error| {
            Error::new(format!(
                "{name}: cannot read the lock: {error}; restore it, or delete it to resolve every package again"
            ))
        })
}

#[inline]
pub fn run(
    spec: &Spec,
    args: &Args,
    resolver: &dyn Resolver,
    fetch: &dyn Fetch,
) -> Result<Outcome, Error> {
    let dir = &args.dir;
    let lock_path = dir.join(spec.lock_name());
    let inputs = Inputs::of(spec, &resolver.sources(), resolver.members(dir)?, dir)?;
    let toolchain = resolver.toolchain_inputs();
    let old_text = if_exists(fs::read(&lock_path)).map_err(|error| {
        let reason = read_reason(&lock_path, &error);
        Error::new(format!("{}: {reason}", spec.lock_name()))
    })?;
    let old = match old_text.as_deref().map(|bytes| previous(spec, bytes)) {
        Some(Err(error)) if !args.upgrade_all => return Err(error),
        Some(found) => found.ok(),
        None => None,
    }
    .filter(|lock| lock.ecosystem == spec.ecosystem);
    let upgrade = args.upgrade();
    if upgrade.is_none()
        && old.as_ref().is_some_and(|lock| {
            inputs.digests(dir, &toolchain).is_ok_and(|now| {
                lock.is_fresh(&spec.ecosystem, &now)
                    || args.check
                        && inputs.state.is_empty()
                        && without_state(lock, &spec.state)
                            .is_ok_and(|bare| bare.is_fresh(&spec.ecosystem, &now))
            })
        })
    {
        return Ok(Outcome::Fresh);
    }
    if args.check {
        return Ok(Outcome::Stale);
    }
    let scratch = Scratch::new()?;
    for name in inputs.copied() {
        let bytes = read(&dir.join(name))?;
        if let Some(conflict) = dx_conflict::conflict_in(&String::from_utf8_lossy(&bytes)) {
            return Err(Error::new(format!("{name} has a {conflict}")));
        }
        dx_atomic_fs::write_scratch(&scratch.set().join(name), &bytes)
            .map_err(|error| Error::new(format!("{name}: {error}")))?;
    }
    let mut recorded = Inputs {
        manifest: inputs.manifest.clone(),
        members: inputs.members.clone(),
        sources: inputs.sources.clone(),
        state: Vec::new(),
    }
    .digests(scratch.set(), &toolchain)?;
    if let Some(wanted) = &upgrade {
        resolver.upgrade(&scratch, wanted)?;
    }
    let upgraded = old
        .as_ref()
        .zip(upgrade)
        .map(|(lock, wanted)| without(lock, &wanted));
    let resolution =
        resolver.resolve(&scratch, upgraded.as_ref().or(old.as_ref()), old.as_ref())?;
    let mut lock = Lock {
        ecosystem: spec.ecosystem.clone(),
        inputs: BTreeMap::new(),
        packages: resolution.packages,
        schema: SCHEMA,
    };
    lock.normalize();
    let problems = lock.shape_problems();
    if !problems.is_empty() {
        return Err(Error::new(format!(
            "the resolver returned an unusable closure:\n{}",
            problems.join("\n")
        )));
    }
    fill_all_digests(&mut lock, old.as_ref(), fetch)?;
    let state = named_files(scratch.set(), &spec.state)?;
    let dropped = dropped_state(spec, dir, &inputs.state, scratch.set(), old.as_ref())?;
    for name in &state {
        let bytes = read(&scratch.set().join(name))?;
        if fs::read(dir.join(name)).ok().as_ref() != Some(&bytes) {
            write(&dir.join(name), &bytes)?;
        }
    }
    for name in &dropped {
        let path = dir.join(name);
        fs::remove_file(&path)
            .map_err(|error| Error::new(format!("{}: {error}", path.display())))?;
    }
    let written: Vec<PathBuf> = state.iter().map(|name| dir.join(name)).collect();
    for (name, digest) in check::digests(&written)? {
        if recorded.insert(name.clone(), digest).is_some() {
            return Err(Error::new(format!("{name} is given twice")));
        }
    }
    lock.inputs = recorded;
    let text = lock.to_bytes();
    if old_text.as_deref() != Some(text.as_bytes()) {
        write(&lock_path, text.as_bytes())?;
    }
    let sink = env::var_os(WARNINGS_ENV).map(PathBuf::from);
    report_warnings(sink.as_deref(), &resolver.warnings(&lock))?;
    Ok(Outcome::Written)
}

pub const WARNINGS_ENV: &str = "DX_LOCK_WARNINGS";

fn report_warnings(sink: Option<&Path>, warnings: &[String]) -> Result<(), Error> {
    let Some(path) = sink else {
        for warning in warnings {
            stdio::eprint_line(format_args!("warning: {warning}"));
        }
        return Ok(());
    };
    let mut text = warnings.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    write(path, text.as_bytes())
}

fn without(lock: &Lock, upgrade: &Upgrade<'_>) -> Lock {
    Lock {
        ecosystem: lock.ecosystem.clone(),
        inputs: lock.inputs.clone(),
        packages: lock
            .packages
            .iter()
            .filter(|package| !upgrade.includes(&package.name))
            .cloned()
            .collect(),
        schema: lock.schema,
    }
}

fn dropped_state(
    spec: &Spec,
    dir: &Path,
    before: &[String],
    resolved: &Path,
    old: Option<&Lock>,
) -> Result<Vec<String>, Error> {
    let mut dropped = Vec::new();
    for name in before {
        if resolved.join(name).is_file() {
            continue;
        }
        let path = dir.join(name);
        let digest = dx_digest::sha256_hex(&read(&path)?);
        if old.and_then(|lock| lock.inputs.get(name)) != Some(&digest) {
            return Err(Error::new(format!(
                "{}: the resolver deleted this file, but {} does not record this copy; \
                 delete it if the set no longer needs it, then run `dx generate --apply`",
                path.display(),
                spec.lock_name()
            )));
        }
        dropped.push(name.clone());
    }
    Ok(dropped)
}

#[must_use]
#[inline]
pub fn missing_hub(ecosystem: &str) -> i32 {
    stdio::eprint_line(format_args!("{ecosystem} has no registry entry"));
    2
}

#[must_use]
#[inline]
pub fn run_hub(
    ecosystem: &str,
    spec_of: fn(&'static Hub) -> Spec,
    args: &[String],
    build: impl for<'a> FnOnce(&Hub, &Spec, &'a HttpFetch) -> Box<dyn Resolver + 'a>,
) -> i32 {
    let Some(hub) = dx_families::hub(ecosystem) else {
        return missing_hub(ecosystem);
    };
    let spec = spec_of(hub);
    let http = HttpFetch::new();
    run_process(&spec, &*build(hub, &spec, &http), &http, args)
}

fn run_process(spec: &Spec, resolver: &dyn Resolver, fetch: &dyn Fetch, args: &[String]) -> i32 {
    let outcome = Args::parse(args.iter().cloned())
        .and_then(|parsed| run(spec, &parsed, resolver, fetch).map(|outcome| (outcome, parsed)));
    match outcome {
        Ok((Outcome::Stale, parsed)) => {
            stdio::eprint_line(format_args!(
                "{} is stale; run `dx generate --apply`",
                parsed.dir.join(spec.lock_name()).display()
            ));
            1
        }
        Ok(_) => 0,
        Err(error) => {
            stdio::eprint_line(format_args!("{}: {error}", spec.lock_name()));
            2
        }
    }
}

#[inline]
pub fn tool_paths<const N: usize>(
    args: &[String],
    flags: [&str; N],
) -> Result<([PathBuf; N], Vec<String>), Error> {
    let mut paths = [const { None::<PathBuf> }; N];
    let mut rest = Vec::new();
    for arg in args {
        let found = flags.iter().zip(paths.iter_mut()).find_map(|(flag, slot)| {
            arg.strip_prefix(flag)
                .and_then(|value| value.strip_prefix('='))
                .map(|value| (*flag, slot, value))
        });
        let Some((flag, slot, value)) = found else {
            rest.push(arg.clone());
            continue;
        };
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(Error::new(format!("{flag} {value} is not absolute")));
        }
        if slot.replace(path).is_some() {
            return Err(Error::new(format!("{flag} is given twice")));
        }
    }
    if let Some((flag, _)) = flags.iter().zip(&paths).find(|(_, path)| path.is_none()) {
        return Err(Error::new(format!("{flag} is missing")));
    }
    Ok((paths.map(Option::unwrap_or_default), rest))
}

#[inline]
pub fn real_path(path: &Path) -> Result<PathBuf, Error> {
    fs::canonicalize(path)
        .map(|real| dx_path::without_verbatim(&real))
        .map_err(|error| Error::new(format!("read {}: {error}", path.display())))
}

#[must_use]
#[inline]
pub fn with_tools<const N: usize>(
    name: &str,
    flags: [&str; N],
    args: &[String],
    run_with: impl FnOnce([PathBuf; N], &[String]) -> i32,
) -> i32 {
    match tool_paths(args, flags) {
        Ok((paths, rest)) => run_with(paths, &rest),
        Err(error) => {
            stdio::eprint_line(format_args!("{name}: {error}"));
            2
        }
    }
}
