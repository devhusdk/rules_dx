//! Records the checked-in lock of every consumer fixture that runs on this host by running the
//! commands its tests run: `tools/dx run //tools/testing:consumer_locks -- [--out <dir>] [<name>...]`.
//! `--check` records offline from the cache sets the tests read and fails on a lock that differs.
//! `--from <dir>` takes the locks other hosts recorded and fails unless each one is byte-identical;
//! `--records <dir>` takes the locks no fixture records from the nested test records under `<dir>`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use dx_nested_fixtures::{FIXTURES, Fixture, find};

const LOCKS: &str = "tools/testing/nested_cache";
const LOCK_SUFFIX: &str = ".MODULE.bazel.lock";
const CACHES_ENV: &str = "DX_CONSUMER_LOCK_CACHES";

struct Args {
    check: bool,
    out: Option<PathBuf>,
    names: Vec<String>,
    from: Vec<PathBuf>,
    records: Vec<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        check: false,
        out: None,
        names: Vec::new(),
        from: Vec::new(),
        records: Vec::new(),
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => parsed.check = true,
            "--out" => {
                let dir = args.next().ok_or("--out needs a directory")?;
                parsed.out = Some(PathBuf::from(dir));
            }
            "--from" => parsed.from.push(PathBuf::from(
                args.next().ok_or("--from needs a directory")?,
            )),
            "--records" => parsed.records.push(PathBuf::from(
                args.next().ok_or("--records needs a directory")?,
            )),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            name => parsed.names.push(name.to_owned()),
        }
    }
    if parsed.check && parsed.out.is_some() {
        return Err("--check writes no lock; drop --out".to_owned());
    }
    let collects = !parsed.from.is_empty() || !parsed.records.is_empty();
    if collects && (parsed.check || !parsed.names.is_empty()) {
        return Err("--from and --records record nothing; drop --check and the names".to_owned());
    }
    Ok(parsed)
}

/// The named fixtures, or every fixture of this host.
fn selected(names: &[String]) -> Result<Vec<&'static Fixture>, String> {
    if names.is_empty() {
        return Ok(FIXTURES.iter().filter(|f| f.runs_here()).collect());
    }
    names
        .iter()
        .map(|name| {
            let fixture = find(name)?;
            match fixture.os {
                Some(os) if !fixture.runs_here() => Err(format!("{name} runs only on {os}")),
                _ => Ok(fixture),
            }
        })
        .collect()
}

/// Every fixture that writes one of the locks of `fixtures`, grouped by lock.
fn by_lock(fixtures: &[&'static Fixture]) -> BTreeMap<&'static str, Vec<&'static Fixture>> {
    let mut locks: BTreeMap<&str, Vec<&Fixture>> = BTreeMap::new();
    for fixture in FIXTURES.iter().filter(|f| f.runs_here()) {
        if fixtures.iter().any(|chosen| chosen.lock == fixture.lock) {
            locks.entry(fixture.lock).or_default().push(fixture);
        }
    }
    locks
}

/// The `set=<rlocationpath>` pairs of `DX_CONSUMER_LOCK_CACHES`.
fn cache_manifests(text: &str) -> Result<BTreeMap<String, String>, String> {
    text.split_whitespace()
        .map(|pair| {
            pair.split_once('=')
                .map(|(set, path)| (set.to_owned(), path.to_owned()))
                .ok_or_else(|| format!("{CACHES_ENV}: `{pair}` is not set=path"))
        })
        .collect()
}

fn server_root(mode: &str, set: &str) -> Result<PathBuf, String> {
    let cache = dx_process::rc::user_cache_dir(&|name| std::env::var(name).ok())
        .ok_or("no cache directory: set XDG_CACHE_HOME or HOME")?;
    Ok(cache.join("dx").join("consumer_locks").join(mode).join(set))
}

/// Starts the nested server of `set`: offline from its cache set when `manifest` is given, else online.
fn configure(root: &Path, manifest: Option<&str>) -> Result<(), String> {
    let lookup = |name: &str| -> Option<OsString> {
        match name {
            dx_nested::TMPDIR_ENV => Some(root.as_os_str().to_owned()),
            "DX_NESTED_BAZEL_NETWORK" => manifest.is_none().then(|| "1".into()),
            dx_nested::cache::MANIFESTS_ENV => manifest.map(Into::into),
            dx_nested::CACHES_ENV => Some("private".into()),
            dx_nested::CACHE_SET_ENV | dx_nested::SHARED_ENV => None,
            other => std::env::var_os(other),
        }
    };
    let config = dx_nested::Config::from_parts(&lookup, &dx_nested::resolve_runfile)?;
    dx_nested::configure(config);
    Ok(())
}

/// Runs the fixture's commands with `--lockfile_mode=update` and returns the lock they wrote; the
/// command line wins over the `error` mode of the offline rc.
///
/// Online the workspace starts without a lock. Offline it starts from `seed`, the checked-in lock:
/// the repository cache finds registry files by the hashes the lock names, and the update still
/// drops what the commands no longer use and re-evaluates every changed extension.
fn record(fixture: &Fixture, seed: Option<&str>) -> Result<String, String> {
    let case = fixture.stage()?;
    let lock = case.root().join("MODULE.bazel.lock");
    match seed {
        Some(text) => write(&lock, text)?,
        None => dx_atomic_fs::discard_file(&lock),
    }
    let env = fixture.env()?;
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    for step in fixture.steps()? {
        let mut args: Vec<&str> = step.args.iter().map(String::as_str).collect();
        args.insert(1, "--lockfile_mode=update");
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            case.bazel_with(&args, &env)
        }))
        .map_err(|panic| {
            panic
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_else(|| "nested bazel panicked".to_owned())
        })?;
        if run.status.success() != step.succeeds {
            let want = if step.succeeds { "succeed" } else { "fail" };
            return Err(format!(
                "`bazel {}` should {want}:\n{}",
                step.args.join(" "),
                run.combined()
            ));
        }
    }
    read(&lock)
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// Records every lock of `fixtures`, one cache set and nested server at a time.
fn record_all(
    fixtures: &[&'static Fixture],
    checked_in: Option<&Path>,
) -> Result<BTreeMap<&'static str, (String, f64)>, String> {
    let check = checked_in.is_some();
    let manifests = if check {
        cache_manifests(&std::env::var(CACHES_ENV).unwrap_or_default())?
    } else {
        BTreeMap::new()
    };
    let mut sets: BTreeMap<&str, Vec<(&str, &Fixture)>> = BTreeMap::new();
    for (lock, writers) in by_lock(fixtures) {
        for fixture in writers {
            sets.entry(fixture.set).or_default().push((lock, fixture));
        }
    }
    let mut recorded: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    let mut seconds: BTreeMap<&str, f64> = BTreeMap::new();
    for (set, fixtures) in sets {
        let manifest = if check {
            Some(
                manifests
                    .get(set)
                    .ok_or_else(|| format!("{CACHES_ENV} names no cache for the set {set}"))?
                    .as_str(),
            )
        } else {
            None
        };
        let mode = if check { "check" } else { "record" };
        configure(&server_root(mode, set)?, manifest)?;
        for (lock, fixture) in fixtures {
            let started = Instant::now();
            let seed = checked_in
                .map(|dir| read(&dir.join(format!("{lock}{LOCK_SUFFIX}"))))
                .transpose()?;
            let text = record(fixture, seed.as_deref())
                .map_err(|error| format!("{}: {error}", fixture.name))?;
            *seconds.entry(lock).or_default() += started.elapsed().as_secs_f64();
            recorded
                .entry(lock)
                .or_default()
                .push((fixture.name.to_owned(), text));
        }
        dx_nested::release();
    }
    recorded
        .into_iter()
        .map(|(lock, texts)| {
            let merged =
                dx_nested_lock::merge(&texts).map_err(|error| format!("{lock}: {error}"))?;
            Ok((
                lock,
                (merged, seconds.get(lock).copied().unwrap_or_default()),
            ))
        })
        .collect()
}

fn lock_files(root: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries =
        std::fs::read_dir(root).map_err(|error| format!("{}: {error}", root.display()))?;
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            lock_files(&path, found)?;
        } else if path.to_string_lossy().ends_with(LOCK_SUFFIX) {
            found.push(path);
        }
    }
    Ok(())
}

fn collect(
    roots: &[PathBuf],
    accept: &dyn Fn(&str) -> bool,
) -> Result<BTreeMap<String, (PathBuf, String)>, String> {
    let mut found = Vec::new();
    for root in roots {
        lock_files(root, &mut found)?;
    }
    let mut locks: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
    for path in found {
        let Some(lock) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(LOCK_SUFFIX))
            .filter(|lock| accept(lock))
        else {
            continue;
        };
        let text = read(&path)?;
        match locks.get(lock) {
            Some((first, seen)) if *seen != text => {
                return Err(format!(
                    "{lock}: {} differs from {}, so an extension's result depends on the host",
                    path.display(),
                    first.display()
                ));
            }
            Some(_) => {}
            None => {
                locks.insert(lock.to_owned(), (path, text));
            }
        }
    }
    Ok(locks)
}

fn checked_in_locks(dir: &Path) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    lock_files(dir, &mut found)?;
    Ok(found
        .iter()
        .filter_map(|path| path.file_name()?.to_str()?.strip_suffix(LOCK_SUFFIX))
        .map(str::to_owned)
        .collect())
}

fn take(args: &Args, checked_in: &Path) -> Result<bool, String> {
    let known = checked_in_locks(checked_in)?;
    let pending = |lock: &str| FIXTURES.iter().all(|fixture| fixture.lock != lock);
    let mut locks = collect(&args.from, &|lock| known.iter().any(|name| name == lock))?;
    for (lock, record) in collect(&args.records, &|lock| {
        pending(lock) && known.iter().any(|name| name == lock)
    })? {
        if locks.get(&lock).is_some_and(|(_, seen)| *seen != record.1) {
            return Err(format!(
                "{lock}: {} differs from the host records",
                record.0.display()
            ));
        }
        locks.insert(lock, record);
    }
    let out = args.out.clone().unwrap_or_else(|| checked_in.to_path_buf());
    std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    for (lock, (_, text)) in locks {
        write(&out.join(format!("{lock}{LOCK_SUFFIX}")), &text)?;
        println!("{lock}: taken");
    }
    Ok(true)
}

fn run(args: &Args) -> Result<bool, String> {
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("BUILD_WORKSPACE_DIRECTORY is not set; run me with `tools/dx run`")?;
    let checked_in = workspace.join(LOCKS);
    if !args.from.is_empty() || !args.records.is_empty() {
        let in_workspace = |dirs: &[PathBuf]| dirs.iter().map(|dir| workspace.join(dir)).collect();
        let resolved = Args {
            from: in_workspace(&args.from),
            records: in_workspace(&args.records),
            out: args.out.as_ref().map(|dir| workspace.join(dir)),
            check: false,
            names: Vec::new(),
        };
        return take(&resolved, &checked_in);
    }
    let fixtures = selected(&args.names)?;
    let locks = record_all(&fixtures, args.check.then_some(checked_in.as_path()))?;
    let out = args.out.clone().unwrap_or_else(|| checked_in.clone());
    if !args.check {
        std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    }
    let mut fresh = true;
    for (lock, (text, seconds)) in locks {
        let file = format!("{lock}{LOCK_SUFFIX}");
        if !args.check {
            write(&out.join(&file), &text)?;
            println!("{lock}: recorded ({seconds:.1} s)");
            continue;
        }
        let path = checked_in.join(&file);
        let ours = dx_nested_lock::parse(&file, &text)?;
        let theirs = dx_nested_lock::parse(&path.display().to_string(), &read(&path)?)?;
        match dx_nested_lock::first_difference(&theirs, &ours) {
            None => println!("{lock}: up to date ({seconds:.1} s)"),
            Some(at) => {
                fresh = false;
                println!("{lock}: stale at {at} ({seconds:.1} s)");
            }
        }
    }
    if !fresh {
        eprintln!(
            "re-record the stale locks with `tools/dx run //tools/testing:consumer_locks -- <name>...`"
        );
    }
    Ok(fresh)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = parse_args(&args).and_then(|args| run(&args));
    dx_nested::release();
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("consumer_locks: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PENDING: &[&str] = &[
        "adopt_polyglot",
        "release_bcr",
        "release_candidate",
        "release_commands",
        "release_quickstart",
        "release_quickstart_go_patched",
        "release_quickstart_languages",
    ];

    #[test]
    fn every_checked_in_consumer_lock_has_a_fixture_and_back() {
        let mut locks: Vec<String> = dx_testing::env_files("DX_NESTED_LOCKS")
            .iter()
            .filter_map(|path| {
                path.file_name()?
                    .to_str()?
                    .strip_suffix(LOCK_SUFFIX)
                    .map(str::to_owned)
            })
            .collect();
        locks.sort();
        let mut names: Vec<String> = FIXTURES
            .iter()
            .map(|f| f.lock)
            .chain(PENDING.iter().copied())
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names, locks);
        assert!(
            PENDING
                .iter()
                .all(|name| FIXTURES.iter().all(|f| f.lock != *name))
        );
    }

    #[test]
    fn every_lock_has_one_cache_set_and_host() {
        for fixture in FIXTURES {
            let lock = find(fixture.lock).expect("a lock is named after one of its fixtures");
            assert_eq!(
                (fixture.set, fixture.os),
                (lock.set, lock.os),
                "{}",
                fixture.name
            );
        }
    }

    #[test]
    fn the_default_set_is_the_fixtures_of_this_host() {
        let names: Vec<&str> = selected(&[]).expect("all").iter().map(|f| f.name).collect();
        assert_eq!(names.contains(&"apple"), cfg!(target_os = "macos"));
        assert!(names.contains(&"harness"));
        if !cfg!(target_os = "macos") {
            assert!(selected(&["apple".to_owned()]).is_err());
        }
    }

    #[test]
    fn a_lock_records_every_fixture_that_shares_it() {
        let indirect = find("indirect").expect("indirect");
        let writers: Vec<&str> = by_lock(&[indirect])["indirect"]
            .iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(writers, ["bare", "indirect"]);
    }

    #[test]
    fn parses_check_out_and_names() {
        let parsed = parse_args(&["--check".to_owned(), "harness".to_owned()]).expect("args");
        assert!(parsed.check);
        assert_eq!(parsed.names, ["harness"]);
        let parsed = parse_args(&["--out".to_owned(), "dir".to_owned()]).expect("args");
        assert_eq!(parsed.out, Some(PathBuf::from("dir")));
        assert!(parse_args(&["--bogus".to_owned()]).is_err());
        assert!(parse_args(&["--out".to_owned()]).is_err());
        assert!(parse_args(&["--check".to_owned(), "--out".to_owned(), "d".to_owned()]).is_err());
        assert!(selected(&["nope".to_owned()]).is_err());
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::var_os("TEST_TMPDIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(name);
        drop(std::fs::remove_dir_all(&root));
        root
    }

    fn put(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, text).expect("write");
    }

    #[test]
    fn collect_takes_identical_host_locks_and_fails_on_a_host_that_differs() {
        let root = scratch("hosts");
        put(&root, "linux/harness.MODULE.bazel.lock", "{}\n");
        put(&root, "macos/harness.MODULE.bazel.lock", "{}\n");
        put(&root, "macos/other.txt", "https://a x\n");
        let locks = collect(&[root.clone()], &|_| true).expect("identical");
        assert_eq!(locks.keys().collect::<Vec<_>>(), ["harness"]);
        put(&root, "windows/harness.MODULE.bazel.lock", "{ }\n");
        let error = collect(&[root.clone()], &|_| true).expect_err("differs");
        assert!(error.starts_with("harness: "), "{error}");
        let skipped = collect(&[root.clone()], &|lock| lock != "harness").expect("skips");
        assert!(skipped.is_empty());
        std::fs::remove_dir_all(&root).expect("clean");
    }

    #[test]
    fn parses_from_and_records() {
        let parsed = parse_args(&[
            "--from".to_owned(),
            "a".to_owned(),
            "--records".to_owned(),
            "b".to_owned(),
        ])
        .expect("args");
        assert_eq!(parsed.from, [PathBuf::from("a")]);
        assert_eq!(parsed.records, [PathBuf::from("b")]);
        assert!(parse_args(&["--from".to_owned()]).is_err());
        assert!(parse_args(&["--from".to_owned(), "a".to_owned(), "harness".to_owned()]).is_err());
        assert!(
            parse_args(&["--records".to_owned(), "a".to_owned(), "--check".to_owned()]).is_err()
        );
    }

    #[test]
    fn reads_cache_manifests_by_set() {
        let manifests = cache_manifests("harness=a/cache cpp_rust=b/cache").expect("pairs");
        assert_eq!(manifests["harness"], "a/cache");
        assert_eq!(manifests["cpp_rust"], "b/cache");
        assert!(cache_manifests("harness").is_err());
    }
}
