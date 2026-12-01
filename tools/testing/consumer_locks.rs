use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use dx_nested_fixtures::{FIXTURES, Fixture, find};

const LOCKS: &str = "tools/testing/nested_cache";
const LOCK_SUFFIX: &str = ".MODULE.bazel.lock";
const RECORD: &[&str] = &[
    "mod",
    "deps",
    "--color=no",
    "--curses=no",
    "--lockfile_mode=update",
];

struct Args {
    check: bool,
    names: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        check: false,
        names: Vec::new(),
    };
    for arg in args {
        match arg.as_str() {
            "--check" => parsed.check = true,
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            name => parsed.names.push(name.to_owned()),
        }
    }
    Ok(parsed)
}

fn selected(names: &[String]) -> Result<Vec<&'static Fixture>, String> {
    if names.is_empty() {
        return Ok(FIXTURES.iter().collect());
    }
    names.iter().map(|name| find(name)).collect()
}

fn server_root() -> Result<PathBuf, String> {
    let cache = dx_process::rc::user_cache_dir(&|name| std::env::var(name).ok())
        .ok_or("no cache directory: set XDG_CACHE_HOME or HOME")?;
    Ok(cache.join("dx").join("consumer_locks"))
}

fn configure(root: &Path) -> Result<(), String> {
    let lookup = |name: &str| -> Option<OsString> {
        match name {
            dx_nested::TMPDIR_ENV => Some(root.as_os_str().to_owned()),
            "DX_NESTED_BAZEL_NETWORK" => Some("1".into()),
            dx_nested::CACHES_ENV => Some("private".into()),
            dx_nested::CACHE_SET_ENV | dx_nested::SHARED_ENV => None,
            other => std::env::var_os(other),
        }
    };
    let config = dx_nested::Config::from_parts(&lookup, &dx_nested::resolve_runfile)?;
    dx_nested::configure(config);
    Ok(())
}

fn record(fixture: &Fixture) -> Result<String, String> {
    let case = fixture.stage()?;
    let lock = case.root().join("MODULE.bazel.lock");
    dx_atomic_fs::discard_file(&lock);
    let env = fixture.env()?;
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    let run = case.bazel_with(RECORD, &env);
    if !run.status.success() {
        return Err(format!("mod deps failed:\n{}", run.combined()));
    }
    std::fs::read_to_string(&lock).map_err(|error| format!("{}: {error}", lock.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

fn run(args: &Args) -> Result<bool, String> {
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("BUILD_WORKSPACE_DIRECTORY is not set; run me with `tools/dx run`")?;
    let fixtures = selected(&args.names)?;
    configure(&server_root()?)?;
    let checked_in = workspace.join(LOCKS);
    let scratch = tempfile::tempdir().map_err(|error| format!("temporary directory: {error}"))?;
    let out = if args.check {
        scratch.path()
    } else {
        checked_in.as_path()
    };
    let mut fresh = true;
    for fixture in fixtures {
        let started = Instant::now();
        let lock = record(fixture).map_err(|error| format!("{}: {error}", fixture.name))?;
        let file = format!("{}{LOCK_SUFFIX}", fixture.name);
        write(&out.join(&file), &lock)?;
        let seconds = started.elapsed().as_secs_f64();
        if args.check {
            let same = std::fs::read(checked_in.join(&file)).ok() == Some(lock.into_bytes());
            fresh &= same;
            let verdict = if same { "up to date" } else { "stale" };
            println!("{}: {verdict} ({seconds:.1} s)", fixture.name);
        } else {
            println!("{}: recorded ({seconds:.1} s)", fixture.name);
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
            .map(|f| f.name)
            .chain(PENDING.iter().copied())
            .map(str::to_owned)
            .collect();
        names.sort();
        assert_eq!(names, locks);
        assert!(PENDING.iter().all(|name| find(name).is_err()));
    }

    #[test]
    fn parses_check_and_names() {
        let parsed = parse_args(&["--check".to_owned(), "harness".to_owned()]).expect("args");
        assert!(parsed.check);
        assert_eq!(parsed.names, ["harness"]);
        assert!(parse_args(&["--bogus".to_owned()]).is_err());
    }

    #[test]
    fn rejects_an_unknown_fixture() {
        assert!(selected(&["nope".to_owned()]).is_err());
        assert_eq!(selected(&[]).expect("all").len(), FIXTURES.len());
    }
}
