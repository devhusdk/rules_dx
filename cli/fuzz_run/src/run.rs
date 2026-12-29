use core::cell::Cell;
use core::hash::{BuildHasher as _, Hasher as _};
use core::num::NonZeroU64;
use core::time::Duration;
use dx_process_core::capture::{DEFAULT_TIMEOUT, run_checked};
use dx_process_core::lifecycle::{Exit, STOP_SIGNALS, run_command_streamed};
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
const CROWBAR_RUNS: NonZeroU64 = NonZeroU64::new(500).unwrap();
const PROGRAM_ARGS: &str = "--program-args";
const END_PROGRAM_ARGS: &str = "--end-program-args";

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

    const fn runs_in_work_dir(self) -> bool {
        matches!(self, Self::Go | Self::Jazzer)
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

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct End {
    pub(crate) code: i32,
    pub(crate) signal: Option<i32>,
}

const KILL_SIGNAL: i32 = 9;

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

pub(crate) fn split_program_args(args: &[String]) -> Result<(&[String], &[String]), String> {
    match args.split_first() {
        Some((first, tail)) if first == PROGRAM_ARGS => {
            let end = tail
                .iter()
                .position(|arg| arg == END_PROGRAM_ARGS)
                .ok_or_else(|| USAGE.to_owned())?;
            let (program, rest) = tail.split_at(end);
            Ok((program, rest.get(1..).unwrap_or_default()))
        }
        _ => Ok((&[], args)),
    }
}

pub(crate) fn resolve_file_arg(arg: &str, find: impl Fn(&str) -> Option<PathBuf>) -> String {
    let (flag, value) = match arg.split_once('=') {
        Some((flag, value)) if flag.starts_with('-') => (Some(flag), value),
        _ => (None, arg),
    };
    if value.is_empty() || value.starts_with('-') {
        return arg.to_owned();
    }
    let Some(file) = find(value) else {
        return arg.to_owned();
    };
    let file = file.display();
    flag.map_or_else(|| file.to_string(), |flag| format!("{flag}={file}"))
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
    program: &[String],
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
        Engine::Libfuzzer | Engine::Dotnet | Engine::Jazzer => {
            args.extend(target_flag(engine, target));
            args.push(corpus);
            args.extend_from_slice(program);
            args.push(budget);
            args.extend(seed);
            args.push(artifacts);
            args.extend(fork);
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
            return go_args(program, &args);
        }
    }
    args
}

fn target_flag(engine: Engine, target: &str) -> Option<String> {
    match engine {
        Engine::Dotnet => Some(format!("--target_path={target}")),
        Engine::Jazzer => Some(format!("--target_class={target}")),
        Engine::Libfuzzer | Engine::Go | Engine::Crowbar => None,
    }
}

fn go_args(program: &[String], overriding_flags: &[String]) -> Vec<String> {
    let separator = program
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(program.len());
    let (own_flags, after_separator) = program.split_at(separator);
    [own_flags, overriding_flags, after_separator].concat()
}

pub(crate) fn repro_args(
    engine: Engine,
    target: &str,
    program: &[String],
    repro: &Path,
) -> Result<Vec<String>, Failure> {
    let flags_without_corpus = program.iter().filter(|arg| arg.starts_with('-'));
    Ok(match engine {
        Engine::Libfuzzer | Engine::Dotnet | Engine::Jazzer => target_flag(engine, target)
            .into_iter()
            .chain(flags_without_corpus.cloned())
            .chain([repro.display().to_string()])
            .collect(),
        Engine::Go => go_args(program, &[format!("-test.run=^{target}$")]),
        Engine::Crowbar => {
            let seed = fs::read_to_string(repro).map_err(|error| {
                (
                    1i32,
                    format!("fuzz runner: repro {}: {error}", repro.display()),
                )
            })?;
            crowbar_program(program)?.args(&seed)
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CrowbarProgram {
    flags: Vec<String>,
    repeat: NonZeroU64,
}

impl CrowbarProgram {
    fn args(&self, seed: &str) -> Vec<String> {
        let mut args = vec![
            "-s".to_owned(),
            seed.trim().to_owned(),
            "-r".to_owned(),
            self.repeat.to_string(),
        ];
        args.extend_from_slice(&self.flags);
        args
    }
}

pub(crate) fn crowbar_program(args: &[String]) -> Result<CrowbarProgram, Failure> {
    let rejected = |arg: &str| {
        (
            2i32,
            format!(
                "fuzz runner: args: {arg}: the crowbar engine takes only -r <n>, --repeat=<n>, -s <n>, --seed=<n>, -v and --verbose"
            ),
        )
    };
    let mut program = CrowbarProgram {
        flags: Vec::new(),
        repeat: CROWBAR_RUNS,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let value = match arg.as_str() {
            "-v" | "--verbose" => {
                program.flags.push(arg.clone());
                continue;
            }
            "-s" | "--seed" => {
                let _replaced_by_runner: &String = iter.next().ok_or_else(|| rejected(arg))?;
                continue;
            }
            seed if seed.starts_with("-s") || seed.starts_with("--seed=") => continue,
            "-r" | "--repeat" => iter.next().map(String::as_str),
            _ => arg
                .strip_prefix("--repeat=")
                .or_else(|| arg.strip_prefix("-r")),
        };
        program.repeat = value
            .and_then(|count| count.parse().ok())
            .ok_or_else(|| rejected(arg))?;
    }
    Ok(program)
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
    program: &CrowbarProgram,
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
        .map(|runs| {
            runs.parse::<u64>()
                .map(|runs| runs.div_ceil(program.repeat.get()))
        })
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
        let status = spawn(program.args(&seed.to_string()), None)?;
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
    existing(arg).unwrap_or_else(|| absolute(Path::new(arg)))
}

fn existing(arg: &str) -> Option<PathBuf> {
    let given = Path::new(arg);
    if given.is_absolute() || given.exists() {
        return Some(absolute(given));
    }
    resolver()
        .and_then(|resolver| resolver.lookup(arg).ok())
        .filter(|found| found.exists())
        .map(|found| absolute(&found))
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

fn require_file(repro: &Path) -> Result<(), Failure> {
    let unreadable = |reason: String| {
        (
            1i32,
            format!("fuzz runner: repro {}: {reason}", repro.display()),
        )
    };
    let metadata = fs::File::open(repro)
        .and_then(|file| file.metadata())
        .map_err(|error| unreadable(error.to_string()))?;
    if metadata.is_file() {
        Ok(())
    } else {
        Err(unreadable("not a file".to_owned()))
    }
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
            fs::read(&path)
                .and_then(|bytes| {
                    dx_atomic_fs::write_scratch(&corpus.join(seed.file_name()), &bytes)
                })
                .map_err(|error| {
                    (
                        1i32,
                        format!("fuzz runner: corpus {}: {error}", path.display()),
                    )
                })?;
        }
    }
    Ok(())
}

pub(crate) fn main_end(args: &[String]) -> End {
    let stopped = Cell::new(None);
    let code = match run(args, &stopped) {
        Ok(code) => code,
        Err((code, message)) => {
            if !message.is_empty() {
                dx_error::stdio::eprint_line(format_args!("{message}"));
            }
            code
        }
    };
    End {
        code,
        signal: stopped.get(),
    }
}

pub(crate) fn stop_signal(interrupted: Option<i32>, exit: Exit) -> Option<i32> {
    interrupted.or_else(|| match exit {
        Exit::Signal(signal) if STOP_SIGNALS.contains(&signal) => Some(signal),
        _ => None,
    })
}

fn usage() -> Failure {
    (2, USAGE.to_owned())
}

fn run(args: &[String], stopped: &Cell<Option<i32>>) -> Result<i32, Failure> {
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
    let (declared_args, runner_args) =
        split_program_args(option_args).map_err(|message| (2i32, message))?;
    let program: Vec<String> = if engine.runs_in_work_dir() {
        declared_args
            .iter()
            .map(|arg| resolve_file_arg(arg, existing))
            .collect()
    } else {
        declared_args.to_vec()
    };
    let options = parse_options(runner_args).map_err(|message| (2i32, message))?;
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
    execute(
        engine,
        &bin,
        &target,
        &program,
        &options,
        work.path(),
        stopped,
    )
}

fn execute(
    engine: Engine,
    bin: &Path,
    target: &str,
    program: &[String],
    options: &Options,
    work: &Path,
    stopped: &Cell<Option<i32>>,
) -> Result<i32, Failure> {
    let io_error = |what: &str, error: io::Error| (1i32, format!("fuzz runner: {what}: {error}"));
    let crashes = if engine == Engine::Go {
        work.join("testdata").join("fuzz").join(target)
    } else {
        work.join("artifacts")
    };
    fs::create_dir_all(&crashes).map_err(|error| io_error("artifacts", error))?;

    let spawn = |args: Vec<String>, cwd: Option<&Path>| -> Result<i32, Failure> {
        let mut command = Command::new(bin);
        let _args: &mut Command = command.args(args);
        if engine == Engine::Go {
            let _wrap: &mut Command = command.env("GO_TEST_WRAP", "0");
        }
        if env::var_os("RUNFILES_DIR").is_none()
            && let Some(parent) = env::current_dir()
                .ok()
                .and_then(|dir| dir.parent().map(Path::to_path_buf))
        {
            let _runfiles: &mut Command = command.env("RUNFILES_DIR", parent);
        }
        if let Some(dir) = cwd {
            let _dir: &mut Command = command.current_dir(dir);
        }
        let exit = run_command_streamed(&command)
            .map_err(|error| (127i32, format!("fuzz runner: {}: {error}", bin.display())))?;
        if let Some(signal) = stop_signal(dx_process_core::interrupted(), exit) {
            stopped.set(Some(signal));
            return Err((Exit::Signal(signal).shell_code(), String::new()));
        }
        if engine == Engine::Crowbar && exit == Exit::Signal(KILL_SIGNAL) {
            return Err((
                exit.shell_code(),
                "fuzz runner: the fuzz program was killed with SIGKILL, often for lack of memory; no crash was recorded".to_owned(),
            ));
        }
        Ok(exit.shell_code())
    };

    if let Some(repro) = options.repro.as_deref() {
        let repro_path = from_user(repro);
        require_file(&repro_path)?;
        if engine == Engine::Go {
            let name = repro_path.file_name().unwrap_or_default();
            let _bytes = fs::copy(&repro_path, crashes.join(name))
                .map_err(|error| io_error("repro", error))?;
        }
        let cwd = (engine == Engine::Go).then_some(work);
        return spawn(repro_args(engine, target, program, &repro_path)?, cwd);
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
        crowbar_rounds(&spawn, &crowbar_program(program)?, options, &crashes)?
    } else {
        spawn(
            fuzz_args(engine, target, program, options, &corpus, &crashes),
            engine.runs_in_work_dir().then_some(work),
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
