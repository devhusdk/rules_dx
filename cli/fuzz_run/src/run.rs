use core::hash::{BuildHasher as _, Hasher as _};
use core::time::Duration;
use dx_process_core::capture::{DEFAULT_TIMEOUT, run_checked};
use dx_process_core::lifecycle::run_command_streamed;
use dx_process_core::owned_dir::OwnedDir;
use std::collections::hash_map::RandomState;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{self, Path, PathBuf};
use std::process::{self, Command};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(crate) const USAGE: &str = "usage: bazel run <name>_run -- --out <dir> [--time <seconds> | --runs <n>] [--seed <n>] [--jobs <n>] [--corpus <dir>]\n       bazel run <name>_run -- --repro <file>";
const CRASH_EXIT: i32 = 77;
const CROWBAR_RUNS: u64 = 500;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Engine {
    Crowbar,
    Dotnet,
    Go,
    Jazzer,
    Libfuzzer,
}

impl Engine {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "libfuzzer" => Some(Self::Libfuzzer),
            "jazzer" => Some(Self::Jazzer),
            "go" => Some(Self::Go),
            "dotnet" => Some(Self::Dotnet),
            "crowbar" => Some(Self::Crowbar),
            _ => None,
        }
    }

    const fn takes_corpus(self) -> bool {
        matches!(self, Self::Libfuzzer | Self::Jazzer | Self::Dotnet)
    }

    const fn takes_target(self) -> bool {
        !matches!(self, Self::Libfuzzer | Self::Crowbar)
    }

    const fn keeps_corpus(self) -> bool {
        !matches!(self, Self::Crowbar)
    }

    const fn takes_seed(self) -> bool {
        !matches!(self, Self::Go)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) corpus: Option<String>,
    pub(crate) jobs: Option<String>,
    pub(crate) out: Option<String>,
    pub(crate) repro: Option<String>,
    pub(crate) runs: Option<String>,
    pub(crate) seconds: String,
    pub(crate) seed: Option<String>,
}

pub(crate) type Failure = (i32, String);

pub(crate) type Spawn<'spawn> = dyn Fn(Vec<String>, Option<&Path>) -> Result<i32, Failure> + 'spawn;

pub(crate) fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        corpus: None,
        jobs: None,
        out: None,
        repro: None,
        runs: None,
        seconds: "60".to_owned(),
        seed: None,
    };
    let mut timed = false;
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let slot = match flag.as_str() {
            "--time" => {
                timed = true;
                &mut options.seconds
            }
            "--runs" => options.runs.get_or_insert_with(String::new),
            "--seed" => options.seed.get_or_insert_with(String::new),
            "--out" => options.out.get_or_insert_with(String::new),
            "--jobs" => options.jobs.get_or_insert_with(String::new),
            "--corpus" => options.corpus.get_or_insert_with(String::new),
            "--repro" => options.repro.get_or_insert_with(String::new),
            _ => return Err(USAGE.to_owned()),
        };
        slot.clone_from(iter.next().ok_or_else(|| USAGE.to_owned())?);
    }
    if timed && options.runs.is_some() {
        return Err(USAGE.to_owned());
    }
    Ok(options)
}

pub(crate) fn crash_name(artifact: &OsStr) -> Option<OsString> {
    let bytes = artifact.as_encoded_bytes();
    if bytes.starts_with(b"slow-unit-") {
        return None;
    }
    if bytes.starts_with(b"crash-") {
        return Some(artifact.to_os_string());
    }
    let mut name = OsString::from("crash-");
    name.push(artifact);
    Some(name)
}

pub(crate) fn fuzz_args(
    engine: Engine,
    target: &str,
    options: &Options,
    corpus: &Path,
    crashes: &Path,
) -> Vec<String> {
    let artifacts = format!("-artifact_prefix={}/", crashes.display());
    let fork = options.jobs.as_ref().map(|jobs| format!("-fork={jobs}"));
    let corpus = corpus.display().to_string();
    let seconds = &options.seconds;
    let budget = options.runs.as_ref().map_or_else(
        || format!("-max_total_time={seconds}"),
        |runs| format!("-runs={runs}"),
    );
    let seed = options.seed.as_ref().map(|seed| format!("-seed={seed}"));
    let mut args = Vec::new();
    match engine {
        Engine::Libfuzzer => {
            args.push(budget);
            args.extend(seed);
            args.push(artifacts);
            args.extend(fork);
            args.push(corpus);
        }
        Engine::Dotnet => {
            args.push(format!("--target_path={target}"));
            args.push(budget);
            args.extend(seed);
            args.push(artifacts);
            args.extend(fork);
            args.push(corpus);
        }
        Engine::Jazzer => {
            args.push(format!("--target_class={target}"));
            args.push(budget);
            args.extend(seed);
            args.push(artifacts);
            args.extend(fork);
            args.push(corpus);
        }
        Engine::Crowbar => {}
        Engine::Go => {
            args.push(format!("-test.fuzz=^{target}$"));
            args.push("-test.run=^$".to_owned());
            args.push(options.runs.as_ref().map_or_else(
                || format!("-test.fuzztime={seconds}s"),
                |runs| format!("-test.fuzztime={runs}x"),
            ));
            args.push(format!("-test.fuzzcachedir={corpus}"));
            args.extend(
                options
                    .jobs
                    .as_ref()
                    .map(|jobs| format!("-test.parallel={jobs}")),
            );
        }
    }
    args
}

pub(crate) fn repro_args(engine: Engine, target: &str, repro: &Path) -> io::Result<Vec<String>> {
    let text = repro.display().to_string();
    Ok(match engine {
        Engine::Libfuzzer => vec![text],
        Engine::Dotnet => vec![format!("--target_path={target}"), text],
        Engine::Jazzer => vec![format!("--target_class={target}"), text],
        Engine::Go => vec![format!("-test.run=^{target}$")],
        Engine::Crowbar => crowbar_args(&fs::read_to_string(repro)?),
    })
}

pub(crate) fn crowbar_args(seed: &str) -> Vec<String> {
    vec![
        "-s".to_owned(),
        seed.trim().to_owned(),
        "-r".to_owned(),
        CROWBAR_RUNS.to_string(),
    ]
}

fn random_seed() -> i64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(process::id());
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos()),
    );
    (hasher.finish() >> 1).cast_signed()
}

pub(crate) fn crowbar_rounds(
    spawn: &Spawn<'_>,
    options: &Options,
    crashes: &Path,
) -> Result<i32, Failure> {
    let seconds: u64 = options.seconds.parse().ok().ok_or_else(usage)?;
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(seconds))
        .ok_or_else(usage)?;
    let rounds: Option<u64> = options
        .runs
        .as_deref()
        .map(|runs| runs.parse::<u64>().map(|runs| runs.div_ceil(CROWBAR_RUNS)))
        .transpose()
        .ok()
        .ok_or_else(usage)?;
    let first: Option<i64> = options
        .seed
        .as_deref()
        .map(str::parse)
        .transpose()
        .ok()
        .ok_or_else(usage)?;
    let mut round: u64 = 0;
    loop {
        let seed = first.map_or_else(random_seed, |first| first.wrapping_add_unsigned(round));
        let status = spawn(crowbar_args(&seed.to_string()), None)?;
        if status != 0 {
            let name = format!("{:016x}", seed.unsigned_abs());
            dx_atomic_fs::write_scratch(&crashes.join(name), seed.to_string().as_bytes())
                .map_err(|error| (1i32, format!("fuzz runner: seed: {error}")))?;
            return Ok(status);
        }
        round = round.saturating_add(1);
        let done = rounds.map_or_else(|| Instant::now() >= deadline, |rounds| round >= rounds);
        if done {
            return Ok(0);
        }
    }
}

pub(crate) fn only_fuzz_function(listing: &str) -> Result<String, String> {
    let names: Vec<&str> = listing
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Fuzz") && !line.contains(char::is_whitespace))
        .collect();
    match names.as_slice() {
        [] => Err("fuzz runner: the test has no Fuzz function; add one to srcs".to_owned()),
        [name] => Ok((*name).to_owned()),
        _ => Err(format!(
            "fuzz runner: the test has {} Fuzz functions; set target to one of {}",
            names.len(),
            names.join(", ")
        )),
    }
}

fn listed_go_target(bin: &Path, work: &Path) -> Result<String, Failure> {
    let mut command = Command::new(bin);
    let _list: &mut Command = command
        .arg("-test.list=^Fuzz")
        .env("GO_TEST_WRAP", "0")
        .current_dir(work);
    let listed = run_checked(&mut command, DEFAULT_TIMEOUT)
        .map_err(|error| (1i32, format!("fuzz runner: {error}")))?;
    only_fuzz_function(&listed.stdout_text()).map_err(|message| (2, message))
}

fn absolute(given: &Path) -> PathBuf {
    path::absolute(given).unwrap_or_else(|_err| given.to_path_buf())
}

fn locate(arg: &str) -> PathBuf {
    let given = Path::new(arg);
    if given.is_absolute() || given.exists() {
        return absolute(given);
    }
    resolver()
        .and_then(|resolver| resolver.lookup(arg).ok())
        .filter(|found| found.exists())
        .map_or_else(|| absolute(given), |found| absolute(&found))
}

fn resolver() -> Option<dx_path_resolve::Resolver> {
    dx_path_resolve::Resolver::for_process().ok()
}

fn from_user(arg: &str) -> PathBuf {
    let path = Path::new(arg);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let base = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_default();
    base.join(path)
}

fn seed_corpus(engine: Engine, seeds: &Path, corpus: &Path) -> Result<(), Failure> {
    if !engine.takes_corpus() {
        return Err((
            2,
            "fuzz runner: --corpus needs a libfuzzer, jazzer or dotnet engine".to_owned(),
        ));
    }
    let entries = fs::read_dir(seeds).map_err(|error| {
        (
            1i32,
            format!("fuzz runner: corpus {}: {error}", seeds.display()),
        )
    })?;
    for entry in entries {
        let seed = entry.map_err(|error| (1i32, format!("fuzz runner: corpus: {error}")))?;
        let path = seed.path();
        if path.is_file() {
            let _bytes = fs::copy(&path, corpus.join(seed.file_name())).map_err(|error| {
                (
                    1i32,
                    format!("fuzz runner: corpus {}: {error}", path.display()),
                )
            })?;
        }
    }
    Ok(())
}

pub(crate) fn main_code(args: &[String]) -> i32 {
    match run(args) {
        Ok(code) => code,
        Err((code, message)) => {
            dx_error::stdio::eprint_line(format_args!("{message}"));
            code
        }
    }
}

fn usage() -> Failure {
    (2, USAGE.to_owned())
}

fn run(args: &[String]) -> Result<i32, Failure> {
    let (engine_name, after_engine) = args.split_first().ok_or_else(usage)?;
    let (bin_arg, after_bin) = after_engine.split_first().ok_or_else(usage)?;
    let engine = Engine::parse(engine_name)
        .ok_or_else(|| (2i32, format!("unknown fuzz engine: {engine_name}")))?;
    let (target_arg, option_args) = match after_bin.split_first() {
        Some((first, tail)) if engine.takes_target() && !first.starts_with("--") => {
            (first.as_str(), tail)
        }
        _ if engine.takes_target() && engine != Engine::Go => return Err(usage()),
        _ => ("", after_bin),
    };
    let bin = locate(bin_arg);
    let mut target = if engine == Engine::Dotnet {
        locate(target_arg).display().to_string()
    } else {
        target_arg.to_owned()
    };
    let options = parse_options(option_args).map_err(|message| (2i32, message))?;
    if options.seed.is_some() && !engine.takes_seed() {
        return Err((
            2,
            "fuzz runner: the go engine takes no --seed; bound it with --runs".to_owned(),
        ));
    }

    let work = OwnedDir::create(&env::temp_dir(), "dx-fuzz")
        .map_err(|error| (1i32, format!("fuzz runner: temp dir: {error}")))?;
    if engine == Engine::Go && target.is_empty() {
        target = listed_go_target(&bin, work.path())?;
    }
    execute(engine, &bin, &target, &options, work.path())
}

fn execute(
    engine: Engine,
    bin: &Path,
    target: &str,
    options: &Options,
    work: &Path,
) -> Result<i32, Failure> {
    let io_error = |what: &str, error: io::Error| (1i32, format!("fuzz runner: {what}: {error}"));
    let crashes = if engine == Engine::Go {
        work.join("testdata").join("fuzz").join(target)
    } else {
        work.join("artifacts")
    };
    fs::create_dir_all(&crashes).map_err(|error| io_error("artifacts", error))?;

    let in_work = matches!(engine, Engine::Go | Engine::Jazzer);
    let spawn = |args: Vec<String>, cwd: Option<&Path>| -> Result<i32, Failure> {
        let mut command = Command::new(bin);
        let _args: &mut Command = command.args(args);
        if engine == Engine::Go {
            let _wrap: &mut Command = command.env("GO_TEST_WRAP", "0");
        }
        if engine == Engine::Dotnet
            && env::var_os("RUNFILES_DIR").is_none()
            && let Some(parent) = env::current_dir()
                .ok()
                .and_then(|dir| dir.parent().map(Path::to_path_buf))
        {
            let _runfiles: &mut Command = command.env("RUNFILES_DIR", parent);
        }
        if let Some(dir) = cwd {
            let _dir: &mut Command = command.current_dir(dir);
        }
        match run_command_streamed(&command) {
            Ok(exit) => Ok(exit.shell_code()),
            Err(error) => Err((127i32, format!("fuzz runner: {}: {error}", bin.display()))),
        }
    };

    if let Some(repro) = options.repro.as_deref() {
        let repro_path = from_user(repro);
        if engine == Engine::Go {
            let name = repro_path.file_name().unwrap_or_default();
            let _bytes = fs::copy(&repro_path, crashes.join(name))
                .map_err(|error| io_error("repro", error))?;
        }
        let cwd = (engine == Engine::Go).then_some(work);
        let args = repro_args(engine, target, &repro_path)
            .map_err(|error| io_error(&format!("repro {}", repro_path.display()), error))?;
        return spawn(args, cwd);
    }

    let out_arg = options.out.as_deref().ok_or_else(usage)?;
    let out = from_user(out_arg);
    fs::create_dir_all(&out).map_err(|error| io_error("out", error))?;
    let corpus = out.join("corpus");
    if engine.keeps_corpus() {
        fs::create_dir_all(&corpus).map_err(|error| io_error("corpus", error))?;
    }
    if let Some(seeds) = options.corpus.as_deref() {
        seed_corpus(engine, &from_user(seeds), &corpus)?;
    }
    let status = if engine == Engine::Crowbar {
        crowbar_rounds(&spawn, options, &crashes)?
    } else {
        spawn(
            fuzz_args(engine, target, options, &corpus, &crashes),
            in_work.then_some(work),
        )?
    };

    let mut found = false;
    for entry in fs::read_dir(&crashes)
        .map_err(|error| io_error("artifacts", error))?
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = crash_name(&entry.file_name()) else {
            continue;
        };
        let _bytes =
            fs::copy(&path, out.join(name)).map_err(|error| io_error("crash copy", error))?;
        found = true;
    }
    Ok(if found { CRASH_EXIT } else { status })
}
