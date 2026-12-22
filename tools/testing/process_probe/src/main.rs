extern crate alloc;

use alloc::collections::BTreeMap;
use core::fmt::Display;
use core::str::FromStr;
#[cfg(unix)]
use core::sync::atomic::AtomicI32;
#[cfg(unix)]
use core::sync::atomic::Ordering;
use core::time::Duration;
use dx_path::host::Os;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::{self, Read as _, Write};
use std::path::Path;
#[cfg(unix)]
use std::process;
use std::process::{Command, ExitCode, Stdio};
use std::thread;

const USAGE: &str = "\
process_probe: a deterministic child for process tests.

Usage: process_probe [options]

  --exit-code=N                 exit with N (0-255)
  --stdout-bytes=N              write N zero bytes to stdout after any text
  --stderr-bytes=N              write N zero bytes to stderr after any text
  --stdout-text=TEXT            write TEXT to stdout
  --stderr-text=TEXT            write TEXT to stderr
  --sleep-ms=N                  sleep N milliseconds before exiting
  --hold                        sleep until the test's time is up; for a probe the test ends
  --gate=PATH                   end the sleep early once PATH exists
  --require-env=NAME[=VALUE]    exit 70 unless NAME holds VALUE
  --forbid-env=NAME             exit 71 unless NAME is unset
  --print-env=NAME              write NAME's value or <unset> to stdout
  --print-env-all               write every variable to stdout as KEY=VALUE lines
  --print-argv                  write each argument to stdout, one per line
  --print-cwd                   write the working directory to stdout
  --print-exe                   write this probe's executable path to stdout
  --print-group                 write this probe's PID and process group to stdout (unix only)
  --count-stdin                 read stdin to its end and write its byte count to stdout
  --spawn-descendant            run a descendant probe and exit with its status
  --detached-descendant         start the descendant before sleeping; do not wait
  --descendant-own-group        detach the descendant like a daemon, with no output
  --descendant-quiet            give the descendant no output, in this probe's group
  --descendant-ignore-sigterm   the descendant ignores SIGTERM (unix only)
  --descendant-exit=N           exit code the descendant reports
  --descendant-sleep-ms=N       milliseconds the descendant sleeps
  --descendant-hold             make the descendant sleep until the test's time is up
  --descendant-stdout-bytes=N   zero bytes the descendant writes to stdout
  --descendant-marker=PATH      file the descendant creates when it finishes
  --marker=PATH                 file this probe creates when it finishes
  --started=PATH                file this probe creates once it is running, before it sleeps
  --alive-lock=PATH             hold a lock on PATH until this probe exits
  --descendant-alive-lock=PATH  lock the descendant holds; wait until it is held
  --nested-server-lock=PATH     descendant is a client that starts a detached server
                                holding PATH; wait until it is held
  --descendant-gate=PATH        end the descendant's sleep early once PATH exists
  --raise-signal=N              die by signal N (unix only)
  --signal-group-of=PID:N       after --started, send signal N to PID's process group (unix only)
  --descendant-count-sigint=PATH  the descendant appends one byte to PATH per SIGINT (unix only)
  --ignore-sigterm              ignore SIGTERM, from before the alive lock is taken (unix only)
  --count-sigint=PATH           append one byte to PATH per SIGINT instead of dying (unix only)
  --stop-marker=PATH            append one byte to PATH when SIGTSTP arrives, then stop (unix only)
  --ctrl-c-console=PID          send Ctrl-C to the console of process PID, then exit (windows only)
  --ignore-console-ctrl         ignore console Ctrl-C in this probe and its descendant (windows only)
  --require-foreground          exit 3 unless this probe's group holds the terminal (unix only)
  --help                        write this text and exit 0

With PROCESS_PROBE_BAZEL_DIR set, the probe acts as a fake bazel: for build and
run it writes start-N (its arguments) in that directory; run also keeps an app
child alive holding alive-N until the stop file appears, and waits for it.

With PROCESS_PROBE_CALL_LOG set, the probe ignores its arguments, writes the
working directory and then each argument to that file one per line, writes
PROCESS_PROBE_CALL_STDOUT to stdout and PROCESS_PROBE_CALL_STDERR to stderr, and
exits with PROCESS_PROBE_CALL_EXIT.
";

const CALL_LOG: &str = "PROCESS_PROBE_CALL_LOG";
const CALL_STDOUT: &str = "PROCESS_PROBE_CALL_STDOUT";
const CALL_STDERR: &str = "PROCESS_PROBE_CALL_STDERR";
const CALL_EXIT: &str = "PROCESS_PROBE_CALL_EXIT";
const BAZEL_DIR: &str = "PROCESS_PROBE_BAZEL_DIR";

const APP_ARGS: &str = "PROCESS_PROBE_APP_ARGS";

const APP_DESCENDANT: &str = "PROCESS_PROBE_APP_DESCENDANT";

const EXIT_USAGE: i32 = 64;
const EXIT_OUTPUT: i32 = 74;
const EXIT_ENV_MISSING: i32 = 70;
const EXIT_ENV_SET: i32 = 71;
#[cfg(unix)]
const EXIT_BACKGROUND: i32 = 3;

const VALUE_FLAGS: &[&str] = &[
    "--exit-code",
    "--stdout-bytes",
    "--stderr-bytes",
    "--stdout-text",
    "--stderr-text",
    "--sleep-ms",
    "--gate",
    "--require-env",
    "--forbid-env",
    "--print-env",
    "--descendant-exit",
    "--descendant-sleep-ms",
    "--descendant-stdout-bytes",
    "--descendant-marker",
    "--marker",
    "--started",
    "--alive-lock",
    "--descendant-alive-lock",
    "--nested-server-lock",
    "--descendant-gate",
    "--raise-signal",
    "--signal-group-of",
    "--count-sigint",
    "--descendant-count-sigint",
    "--stop-marker",
    "--ctrl-c-console",
];

const SWITCH_FLAGS: &[&str] = &[
    "--print-env-all",
    "--print-argv",
    "--print-cwd",
    "--print-exe",
    "--print-group",
    "--count-stdin",
    "--spawn-descendant",
    "--detached-descendant",
    "--descendant-own-group",
    "--descendant-quiet",
    "--descendant-ignore-sigterm",
    "--ignore-sigterm",
    "--descendant-hold",
    "--hold",
    "--require-foreground",
    "--ignore-console-ctrl",
];

#[cfg(unix)]
static SIGINT_LOG: AtomicI32 = AtomicI32::new(-1);

#[cfg(unix)]
static STOP_LOG: AtomicI32 = AtomicI32::new(-1);

struct Failure {
    code: i32,
    message: String,
}

#[derive(Debug, Default)]
struct Plan {
    alive_lock: Option<String>,
    count_sigint: Option<String>,
    count_stdin: bool,
    ctrl_c_console: Option<u32>,
    descendant_alive_lock: Option<String>,
    descendant_count_sigint: Option<String>,
    descendant_exit: i32,
    descendant_gate: Option<String>,
    descendant_hold: bool,
    descendant_ignore_sigterm: bool,
    descendant_marker: Option<String>,
    descendant_own_group: bool,
    descendant_quiet: bool,
    descendant_sleep_ms: u64,
    descendant_stdout_bytes: usize,
    detached_descendant: bool,
    exit_code: i32,
    forbidden: Vec<String>,
    gate: Option<String>,
    ignore_console_ctrl: bool,
    ignore_sigterm: bool,
    marker: Option<String>,
    nested_server_lock: Option<String>,
    print_argv: bool,
    print_cwd: bool,
    print_env: Vec<String>,
    print_env_all: bool,
    print_exe: bool,
    print_group: bool,
    raise_signal: Option<i32>,
    signal_group_of: Option<(i32, i32)>,
    require_foreground: bool,
    required: Vec<(String, Option<String>)>,
    sleep: Duration,
    spawn_descendant: bool,
    stop_marker: Option<String>,
    started: Option<String>,
    stderr_bytes: usize,
    stderr_text: Vec<u8>,
    stdout_bytes: usize,
    stdout_text: Vec<u8>,
}

fn count<T>(value: &str, flag: &str) -> Result<T, String>
where
    T::Err: Display,
    T: FromStr,
{
    value
        .parse::<T>()
        .map_err(|error| format!("{flag} needs a number, got {value}: {error}"))
}

fn non_empty(value: &str, flag: &str, what: &str) -> Result<String, String> {
    if value.is_empty() {
        return Err(format!("{flag} needs {what}"));
    }
    Ok(value.to_owned())
}

fn exit_status(value: &str, flag: &str) -> Result<i32, String> {
    let code: i32 = count(value, flag)?;
    if !(0i32..=255i32).contains(&code) {
        return Err(format!("{flag} needs 0-255, got {value}"));
    }
    Ok(code)
}

fn parse(args: &[String]) -> Result<Plan, String> {
    let mut plan = Plan::default();
    for arg in args {
        let (flag, value) = arg.split_once('=').unwrap_or((arg.as_str(), ""));
        if SWITCH_FLAGS.contains(&flag) {
            if arg.contains('=') {
                return Err(format!("{flag} takes no value"));
            }
            match flag {
                "--print-env-all" => plan.print_env_all = true,
                "--print-argv" => plan.print_argv = true,
                "--print-cwd" => plan.print_cwd = true,
                "--print-exe" => plan.print_exe = true,
                "--print-group" => plan.print_group = true,
                "--count-stdin" => plan.count_stdin = true,
                "--require-foreground" => plan.require_foreground = true,
                "--ignore-console-ctrl" => plan.ignore_console_ctrl = true,
                "--detached-descendant" => {
                    plan.detached_descendant = true;
                    plan.spawn_descendant = true;
                }
                "--descendant-own-group" => plan.descendant_own_group = true,
                "--descendant-quiet" => plan.descendant_quiet = true,
                "--descendant-ignore-sigterm" => plan.descendant_ignore_sigterm = true,
                "--ignore-sigterm" => plan.ignore_sigterm = true,
                "--descendant-hold" => plan.descendant_hold = true,
                "--hold" => plan.sleep = dx_test_wait::time_left(),
                _ => plan.spawn_descendant = true,
            }
            continue;
        }
        if !VALUE_FLAGS.contains(&flag) {
            return Err(format!("unknown flag {flag}"));
        }
        if !arg.contains('=') {
            return Err(format!("{flag} needs a value"));
        }
        match flag {
            "--exit-code" => plan.exit_code = exit_status(value, flag)?,
            "--stdout-bytes" => plan.stdout_bytes = count(value, flag)?,
            "--stderr-bytes" => plan.stderr_bytes = count(value, flag)?,
            "--stdout-text" => plan.stdout_text = value.as_bytes().to_vec(),
            "--stderr-text" => plan.stderr_text = value.as_bytes().to_vec(),
            "--sleep-ms" => plan.sleep = Duration::from_millis(count(value, flag)?),
            "--gate" => plan.gate = Some(non_empty(value, flag, "a path")?),
            "--require-env" => {
                let (name, expected) = match value.split_once('=') {
                    Some((name, expected)) => (name, Some(expected.to_owned())),
                    None => (value, None),
                };
                if name.is_empty() {
                    return Err(format!("{flag} needs a name"));
                }
                plan.required.push((name.to_owned(), expected));
            }
            "--forbid-env" => plan.forbidden.push(non_empty(value, flag, "a name")?),
            "--print-env" => plan.print_env.push(non_empty(value, flag, "a name")?),
            "--descendant-exit" => plan.descendant_exit = exit_status(value, flag)?,
            "--descendant-sleep-ms" => plan.descendant_sleep_ms = count(value, flag)?,
            "--marker" => plan.marker = Some(non_empty(value, flag, "a path")?),
            "--started" => plan.started = Some(non_empty(value, flag, "a path")?),
            "--descendant-marker" => {
                plan.descendant_marker = Some(non_empty(value, flag, "a path")?);
            }
            "--alive-lock" => plan.alive_lock = Some(non_empty(value, flag, "a path")?),
            "--descendant-alive-lock" => {
                plan.descendant_alive_lock = Some(non_empty(value, flag, "a path")?);
            }
            "--nested-server-lock" => {
                if value.is_empty() {
                    return Err(format!("{flag} needs a path"));
                }
                plan.nested_server_lock = Some(value.to_owned());
                plan.spawn_descendant = true;
                plan.detached_descendant = true;
            }
            "--descendant-gate" => plan.descendant_gate = Some(non_empty(value, flag, "a path")?),
            "--ctrl-c-console" => plan.ctrl_c_console = Some(count(value, flag)?),
            "--raise-signal" => plan.raise_signal = Some(count(value, flag)?),
            "--signal-group-of" => {
                let (pid, signo) = value
                    .split_once(':')
                    .ok_or_else(|| format!("{flag} needs PID:N, got {value}"))?;
                plan.signal_group_of = Some((count(pid, flag)?, count(signo, flag)?));
            }
            "--descendant-count-sigint" => {
                plan.descendant_count_sigint = Some(non_empty(value, flag, "a path")?);
            }
            "--count-sigint" => plan.count_sigint = Some(non_empty(value, flag, "a path")?),
            "--stop-marker" => plan.stop_marker = Some(non_empty(value, flag, "a path")?),
            _ => plan.descendant_stdout_bytes = count(value, flag)?,
        }
    }
    Ok(plan)
}

fn write_zeros(out: &mut impl Write, count: usize) -> io::Result<()> {
    let limit = u64::try_from(count).unwrap_or(u64::MAX);
    io::copy(&mut io::repeat(0).take(limit), out).map(drop)
}

fn env_value(name: &str) -> String {
    env::var_os(name).map_or_else(
        || "<unset>".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    )
}

fn write_report(plan: &Plan, out: &mut impl Write) -> io::Result<()> {
    for name in &plan.print_env {
        writeln!(out, "{}", env_value(name))?;
    }
    if plan.print_env_all {
        let mut vars: BTreeMap<String, String> = BTreeMap::new();
        vars.extend(env::vars_os().map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        }));
        for (key, value) in vars {
            writeln!(out, "{key}={value}")?;
        }
    }
    if plan.print_argv {
        for arg in env::args().skip(1) {
            writeln!(out, "{arg}")?;
        }
    }
    if plan.print_cwd {
        let cwd = env::current_dir().map_err(|err| io::Error::other(err.to_string()))?;
        writeln!(out, "{}", cwd.to_string_lossy())?;
    }
    if plan.print_exe {
        let exe = env::current_exe().map_err(|err| io::Error::other(err.to_string()))?;
        writeln!(out, "{}", exe.to_string_lossy())?;
    }
    #[cfg(unix)]
    if plan.print_group {
        writeln!(out, "{} {}", process::id(), dx_os_sys::process::own_group())?;
    }
    if plan.count_stdin {
        let size = io::copy(&mut io::stdin().lock(), &mut io::sink())?;
        writeln!(out, "{size}")?;
    }
    Ok(())
}

fn run_descendant(plan: &Plan) -> Result<i32, String> {
    let exe = env::current_exe().map_err(|err| format!("cannot name the probe: {err}"))?;
    let mut args = vec![
        format!("--exit-code={}", plan.descendant_exit),
        format!("--sleep-ms={}", plan.descendant_sleep_ms),
        format!("--stdout-bytes={}", plan.descendant_stdout_bytes),
    ];
    if plan.descendant_hold {
        args.push("--hold".to_owned());
    }
    if let Some(marker) = plan.descendant_marker.as_ref() {
        args.push(format!("--marker={marker}"));
    }
    if let Some(lock) = plan.descendant_alive_lock.as_ref() {
        args.push(format!("--alive-lock={lock}"));
    }
    if let Some(gate) = plan.descendant_gate.as_ref() {
        args.push(format!("--gate={gate}"));
    }
    if let Some(log) = plan.descendant_count_sigint.as_ref() {
        args.push(format!("--count-sigint={log}"));
    }
    if plan.descendant_ignore_sigterm {
        args.push("--ignore-sigterm".to_owned());
    }
    if plan.ignore_console_ctrl {
        args.push("--ignore-console-ctrl".to_owned());
    }
    if let Some(lock) = plan.nested_server_lock.as_ref() {
        args = vec![
            "--detached-descendant".to_owned(),
            "--descendant-own-group".to_owned(),
            "--descendant-hold".to_owned(),
            format!("--descendant-alive-lock={lock}"),
            "--hold".to_owned(),
        ];
    }
    let mut base = Command::new(exe);
    let staged = base.args(&args).stdin(Stdio::null());
    if let Some(lock) = plan.nested_server_lock.as_ref() {
        let _client = staged
            .spawn()
            .map_err(|err| format!("cannot spawn a client: {err}"))?;
        wait_for_lock(lock)?;
        return Ok(plan.exit_code);
    }
    if plan.descendant_quiet || plan.descendant_own_group {
        #[cfg(windows)]
        keep_handles_private()?;
        let _: &mut Command = staged.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let command = if plan.descendant_own_group {
        own_group(staged)
    } else {
        staged
    };
    let mut child = command
        .spawn()
        .map_err(|err| format!("cannot spawn a descendant: {err}"))?;
    if let Some(lock) = plan.descendant_alive_lock.as_ref() {
        wait_for_lock(lock)?;
    }
    if plan.detached_descendant {
        return Ok(plan.exit_code);
    }
    let status = child
        .wait()
        .map_err(|err| format!("cannot wait for the descendant: {err}"))?;
    Ok(status.code().unwrap_or(EXIT_USAGE))
}

fn wait_for_lock(path: &str) -> Result<(), String> {
    dx_test_wait::path_appears(Path::new(path), dx_test_wait::time_left())
        .map_err(|error| format!("the descendant never took {path}: {error}"))
}

fn hold_alive_lock(path: &str) -> io::Result<File> {
    let staging = format!("{path}.staging");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&staging)?;
    file.try_lock().map_err(io::Error::other)?;
    fs::rename(&staging, path)?;
    Ok(file)
}

fn start_descendant(plan: &Plan) -> Result<i32, Failure> {
    run_descendant(plan).map_err(|message| fail(EXIT_OUTPUT, &message))
}

#[cfg(unix)]
fn own_group(command: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt as _;
    command.process_group(0)
}

#[cfg(windows)]
fn own_group(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt as _;
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
}

#[cfg(windows)]
fn keep_handles_private() -> Result<(), String> {
    dx_os_sys::win32::disinherit_std_handles()
        .map_err(|error| format!("cannot keep the standard handles from the descendant: {error}"))
}

#[cfg(unix)]
extern "C" fn count_sigint(_signo: i32) {
    use core::mem::ManuallyDrop;
    use std::os::fd::FromRawFd as _;
    let fd = SIGINT_LOG.load(Ordering::SeqCst);
    // SAFETY: fd is the open log descriptor stored at startup and ManuallyDrop keeps it open.
    let mut log = ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    log.write_all(b"I").unwrap_or_default();
}

#[cfg(unix)]
fn start_counting_sigint(path: &str) -> io::Result<()> {
    use std::os::fd::IntoRawFd as _;
    unsafe extern "C" {
        fn signal(signo: i32, handler: Option<extern "C" fn(i32)>) -> usize;
    }
    use dx_os_sys::process::SIGINT;
    const SIG_ERR: usize = usize::MAX;
    let staging = format!("{path}.staging");
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&staging)?;
    SIGINT_LOG.store(log.into_raw_fd(), Ordering::SeqCst);
    // SAFETY: count_sigint is an extern C handler that only calls write.
    let previous = unsafe { signal(SIGINT, Some(count_sigint)) };
    if previous == SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    fs::rename(&staging, path)
}

#[cfg(unix)]
extern "C" fn mark_stop(signo: i32) {
    use core::mem::ManuallyDrop;
    use std::os::fd::FromRawFd as _;
    unsafe extern "C" {
        fn signal(signo: i32, handler: Option<extern "C" fn(i32)>) -> usize;
        fn raise(signo: i32) -> i32;
    }
    let fd = STOP_LOG.load(Ordering::SeqCst);
    // SAFETY: fd is the open log descriptor stored at startup and ManuallyDrop keeps it open.
    let mut log = ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    // SAFETY: signal takes a null handler to restore the default action and is async-signal-safe.
    let _unused = unsafe { signal(signo, None) };
    // SAFETY: raise takes a plain integer and is async-signal-safe.
    let _unused_2 = unsafe { raise(signo) };
    // Why: the raised stop is pending until this handler returns, so a SIGCONT sent after the byte always cancels or ends it.
    log.write_all(b"T").unwrap_or_default();
}

#[cfg(unix)]
fn start_marking_stop(path: &str) -> io::Result<()> {
    use std::os::fd::IntoRawFd as _;
    unsafe extern "C" {
        fn signal(signo: i32, handler: Option<extern "C" fn(i32)>) -> usize;
    }
    use dx_os_sys::process::SIGTSTP;
    const SIG_ERR: usize = usize::MAX;
    let staging = format!("{path}.staging");
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&staging)?;
    STOP_LOG.store(log.into_raw_fd(), Ordering::SeqCst);
    // SAFETY: mark_stop is an extern C handler that only calls async-signal-safe functions.
    let previous = unsafe { signal(SIGTSTP, Some(mark_stop)) };
    if previous == SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    fs::rename(&staging, path)
}

#[cfg(unix)]
fn holds_terminal() -> bool {
    use std::os::fd::AsRawFd as _;
    unsafe extern "C" {
        fn tcgetpgrp(fd: i32) -> i32;
        fn getpgrp() -> i32;
    }
    let Ok(tty) = File::open("/dev/tty") else {
        return false;
    };
    // SAFETY: tty is an open descriptor for the duration of the call.
    let foreground = unsafe { tcgetpgrp(tty.as_raw_fd()) };
    // SAFETY: getpgrp has no preconditions.
    foreground > 0 && foreground == unsafe { getpgrp() }
}

#[cfg(unix)]
fn raise_signal(signo: i32) -> io::Result<()> {
    unsafe extern "C" {
        fn raise(sig: i32) -> i32;
    }
    // SAFETY: raise takes a plain signal number and has no memory preconditions.
    if unsafe { raise(signo) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn write_started(plan: &Plan) -> Result<(), Failure> {
    match plan
        .started
        .as_ref()
        .map(|started| fs::write(started, b"started\n"))
    {
        Some(Err(error)) => Err(fail(
            EXIT_OUTPUT,
            &format!("cannot write the started file: {error}"),
        )),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn signal_group_of(plan: &Plan) -> Result<(), Failure> {
    use dx_os_sys::process;
    let Some((pid, signo)) = plan.signal_group_of else {
        return Ok(());
    };
    process::group_of(pid)
        .and_then(|group| process::signal(group.saturating_neg(), signo))
        .map_err(|error| {
            fail(
                EXIT_OUTPUT,
                &format!("cannot signal the group of {pid}: {error}"),
            )
        })
}

// Why: a test that fails neither opens the gate nor kills a detached probe, but its scratch directory goes away.
fn sleep_until_gate(plan: &Plan) {
    let gate = plan.gate.as_ref().map(Path::new);
    let Some(scratch_file) = gate.or_else(|| plan.alive_lock.as_ref().map(Path::new)) else {
        thread::sleep(plan.sleep);
        return;
    };
    let abandoned = || {
        scratch_file
            .parent()
            .is_some_and(|dir| dir != Path::new("") && !dir.exists())
    };
    drop(dx_test_wait::watch_until(
        scratch_file,
        "the gate opening",
        plan.sleep,
        || gate.is_some_and(Path::exists) || abandoned(),
    ));
}

fn fail(code: i32, message: &str) -> Failure {
    Failure {
        code,
        message: message.to_owned(),
    }
}

fn report_output_error(error: &io::Error) -> Failure {
    fail(EXIT_OUTPUT, &format!("cannot write the report: {error}"))
}

fn plain_cwd() -> io::Result<String> {
    let cwd = dx_path::without_verbatim(&env::current_dir()?);
    Ok(cwd.to_string_lossy().into_owned())
}

fn run_logged_call(log: &OsStr) -> Result<i32, Failure> {
    let mut record = String::new();
    let written = plain_cwd().and_then(|cwd| {
        record.push_str(&cwd);
        record.push('\n');
        for arg in env::args_os().skip(1) {
            record.push_str(&arg.to_string_lossy());
            record.push('\n');
        }
        fs::write(log, record.as_bytes())?;
        let mut out = io::stdout().lock();
        out.write_all(env_value_or_empty(CALL_STDOUT).as_bytes())?;
        out.flush()?;
        let mut err = io::stderr().lock();
        err.write_all(env_value_or_empty(CALL_STDERR).as_bytes())?;
        err.flush()
    });
    if let Err(error) = written {
        return Err(fail(
            EXIT_OUTPUT,
            &format!("cannot record the logged call: {error}"),
        ));
    }
    let raw_code = env_value_or_empty(CALL_EXIT);
    if raw_code.is_empty() {
        return Ok(0);
    }
    match count::<i32>(&raw_code, CALL_EXIT) {
        Ok(code) if (0..=255).contains(&code) => Ok(code),
        _ => Err(fail(
            EXIT_USAGE,
            &format!("{CALL_EXIT} needs 0-255, got {raw_code}"),
        )),
    }
}

fn env_value_or_empty(name: &str) -> String {
    env::var_os(name)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn run_fake_bazel(dir: &Path) -> Result<i32, Failure> {
    let args: Vec<String> = env::args().skip(1).collect();
    let found = args.iter().find(|arg| *arg == "build" || *arg == "run");
    let Some(verb) = found else {
        return Ok(0);
    };
    fake_bazel_launch(dir, verb == "run", &args.join(" "))
        .map_err(|message| fail(EXIT_OUTPUT, &message))
}

fn fake_bazel_launch(dir: &Path, app: bool, args: &str) -> Result<i32, String> {
    let launches = fs::read_dir(dir)
        .map_err(|err| format!("cannot read {}: {err}", dir.display()))?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("start-"))
        .count();
    let n = launches.saturating_add(1);
    fs::write(dir.join(format!("start-{n}")), args)
        .map_err(|err| format!("cannot record the launch: {err}"))?;
    if !app {
        return Ok(0);
    }
    let exe = env::current_exe().map_err(|err| format!("cannot name the probe: {err}"))?;
    let lock = dir.join(format!("alive-{n}"));
    let extra = env_value_or_empty(APP_ARGS);
    let mut base = Command::new(exe);
    let configured = base
        .env_remove(BAZEL_DIR)
        .env_remove(APP_ARGS)
        .env_remove(APP_DESCENDANT)
        .args(extra.split_whitespace());
    let command = if env_value_or_empty(APP_DESCENDANT).is_empty() {
        configured
    } else {
        configured
            .arg("--detached-descendant")
            .arg("--descendant-hold")
            .arg(format!(
                "--descendant-alive-lock={}",
                dir.join(format!("child-{n}")).display()
            ))
    };
    let mut child = command
        .arg("--hold")
        .arg(format!("--gate={}", dir.join("stop").display()))
        .arg(format!("--alive-lock={}", lock.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot start the app: {err}"))?;
    let status = child
        .wait()
        .map_err(|err| format!("cannot wait for the app: {err}"))?;
    Ok(status.code().unwrap_or(EXIT_USAGE))
}

fn check_environment(plan: &Plan) -> Result<(), Failure> {
    for name in &plan.forbidden {
        if env::var_os(name).is_some() {
            return Err(fail(EXIT_ENV_SET, &format!("{name} is set")));
        }
    }
    for entry in &plan.required {
        let (name, expected) = (&entry.0, &entry.1);
        let holds = match (env::var(name), expected.as_ref()) {
            (Ok(_), None) => true,
            (Ok(have), Some(want)) => have == *want,
            (Err(_), _) => false,
        };
        if !holds {
            let wanted = expected.clone().unwrap_or_else(|| "<any>".to_owned());
            return Err(fail(
                EXIT_ENV_MISSING,
                &format!("{name} must hold {wanted}, holds {}", env_value(name)),
            ));
        }
    }
    Ok(())
}

// Why: a test may signal the probe as soon as its alive lock exists, so SIGTERM is ignored before the lock is taken.
fn ignore_sigterm(plan: &Plan) -> Result<(), Failure> {
    #[cfg(unix)]
    if plan.ignore_sigterm
        && let Err(error) = dx_os_sys::signals::ignore(dx_os_sys::process::SIGTERM)
    {
        return Err(fail(
            EXIT_OUTPUT,
            &format!("cannot ignore SIGTERM: {error}"),
        ));
    }
    #[cfg(not(unix))]
    if plan.ignore_sigterm {
        return Err(fail(EXIT_USAGE, "--ignore-sigterm needs unix"));
    }
    Ok(())
}

fn apply_signal_flags(plan: &Plan) -> Result<(), Failure> {
    #[cfg(unix)]
    if plan.require_foreground && !holds_terminal() {
        return Err(fail(
            EXIT_BACKGROUND,
            "this probe's group does not hold the terminal",
        ));
    }
    #[cfg(not(unix))]
    if plan.require_foreground {
        return Err(fail(EXIT_USAGE, "--require-foreground needs unix"));
    }
    #[cfg(unix)]
    if let Some(path) = plan.count_sigint.as_ref()
        && let Err(error) = start_counting_sigint(path)
    {
        return Err(fail(EXIT_OUTPUT, &format!("cannot count SIGINT: {error}")));
    }
    #[cfg(not(unix))]
    if plan.count_sigint.is_some() {
        return Err(fail(EXIT_USAGE, "--count-sigint needs unix"));
    }
    #[cfg(unix)]
    if let Some(path) = plan.stop_marker.as_ref()
        && let Err(error) = start_marking_stop(path)
    {
        return Err(fail(EXIT_OUTPUT, &format!("cannot mark SIGTSTP: {error}")));
    }
    #[cfg(not(unix))]
    if plan.stop_marker.is_some() {
        return Err(fail(EXIT_USAGE, "--stop-marker needs unix"));
    }
    #[cfg(unix)]
    if let Some(signo) = plan.raise_signal
        && let Err(error) = raise_signal(signo)
    {
        return Err(fail(
            EXIT_OUTPUT,
            &format!("cannot raise the signal: {error}"),
        ));
    }
    #[cfg(not(unix))]
    if plan.raise_signal.is_some() {
        return Err(fail(EXIT_USAGE, "--raise-signal needs unix"));
    }
    #[cfg(not(unix))]
    if plan.signal_group_of.is_some() {
        return Err(fail(EXIT_USAGE, "--signal-group-of needs unix"));
    }
    #[cfg(not(unix))]
    if plan.print_group {
        return Err(fail(EXIT_USAGE, "--print-group needs unix"));
    }
    Ok(())
}

fn main() -> ExitCode {
    let code = run().unwrap_or_else(|failure| {
        dx_output::write_stderr(
            &mut io::stderr(),
            format_args!("process_probe: {}\n", failure.message),
        );
        failure.code
    });
    u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from)
}

fn require_windows_for_console_flags(plan: &Plan, os: Os) -> Result<(), Failure> {
    if os != Os::Windows && (plan.ctrl_c_console.is_some() || plan.ignore_console_ctrl) {
        return Err(fail(EXIT_USAGE, "the console Ctrl-C flags need windows"));
    }
    Ok(())
}

fn run() -> Result<i32, Failure> {
    if let Some(dir) = env::var_os(BAZEL_DIR).filter(|dir| !dir.is_empty()) {
        return run_fake_bazel(Path::new(&dir));
    }
    if let Some(log) = env::var_os(CALL_LOG).filter(|log| !log.is_empty()) {
        return run_logged_call(&log);
    }
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        if let Err(error) = write!(io::stdout().lock(), "{USAGE}") {
            return Err(report_output_error(&error));
        }
        return Ok(0);
    }
    let plan = match parse(&args) {
        Ok(plan) => plan,
        Err(message) => {
            dx_output::write_stderr(
                &mut io::stderr(),
                format_args!("process_probe: {message}\n{USAGE}"),
            );
            return Ok(EXIT_USAGE);
        }
    };
    #[cfg(windows)]
    {
        if let Some(pid) = plan.ctrl_c_console {
            return dx_os_sys::console::send_ctrl_c(pid)
                .map(|()| 0)
                .map_err(|error| fail(EXIT_OUTPUT, &error.to_string()));
        }
        if plan.ignore_console_ctrl {
            dx_os_sys::console::ignore_ctrl_c().map_err(|error| {
                fail(
                    EXIT_OUTPUT,
                    &format!("cannot ignore console Ctrl-C: {error}"),
                )
            })?;
        }
    }
    require_windows_for_console_flags(&plan, Os::host())?;
    check_environment(&plan)?;
    ignore_sigterm(&plan)?;
    let _alive = match plan.alive_lock.as_deref().map(hold_alive_lock) {
        Some(Err(error)) => {
            return Err(fail(
                EXIT_OUTPUT,
                &format!("cannot hold the alive lock: {error}"),
            ));
        }
        held => held,
    };
    apply_signal_flags(&plan)?;
    let stdout = io::stdout();
    let stderr = io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    if let Err(error) = out
        .write_all(&plan.stdout_text)
        .and_then(|()| write_zeros(&mut out, plan.stdout_bytes))
        .and_then(|()| write_report(&plan, &mut out))
        .and_then(|()| out.flush())
    {
        return Err(report_output_error(&error));
    }
    if let Err(error) = err
        .write_all(&plan.stderr_text)
        .and_then(|()| write_zeros(&mut err, plan.stderr_bytes))
        .and_then(|()| err.flush())
    {
        return Err(report_output_error(&error));
    }
    drop(out);
    drop(err);
    let mut exit_code = if plan.detached_descendant {
        start_descendant(&plan)?
    } else {
        plan.exit_code
    };
    write_started(&plan)?;
    #[cfg(unix)]
    signal_group_of(&plan)?;
    if !plan.sleep.is_zero() {
        sleep_until_gate(&plan);
    }
    if plan.spawn_descendant && !plan.detached_descendant {
        exit_code = start_descendant(&plan)?;
    }
    if let Some(marker) = plan.marker.as_ref()
        && let Err(error) = fs::write(marker, b"finished\n")
    {
        return Err(fail(
            EXIT_OUTPUT,
            &format!("cannot write the marker: {error}"),
        ));
    }
    Ok(exit_code)
}

#[cfg(test)]
mod tests {
    use super::{EXIT_USAGE, Os, parse, require_windows_for_console_flags};

    fn rejected(arg: &str) -> String {
        parse(&[arg.to_owned()]).expect_err(arg)
    }

    #[test]
    fn a_missing_value_is_rejected() {
        for arg in [
            "--exit-code",
            "--stdout-bytes",
            "--require-env",
            "--forbid-env",
            "--print-env",
            "--marker",
            "--descendant-marker",
            "--alive-lock",
            "--descendant-alive-lock",
            "--ctrl-c-console",
        ] {
            assert!(rejected(arg).contains("needs a value"), "{arg}");
        }
        for arg in ["--alive-lock=", "--descendant-alive-lock="] {
            assert!(rejected(arg).contains("needs a path"), "{arg}");
        }
    }

    #[test]
    fn a_malformed_value_is_rejected() {
        for arg in [
            "--exit-code=abc",
            "--exit-code=256",
            "--sleep-ms=-1",
            "--signal-group-of=7",
            "--signal-group-of=7:x",
        ] {
            assert!(!rejected(arg).is_empty(), "{arg}");
        }
        assert!(rejected("--nope=1").contains("unknown flag --nope"));
        assert!(rejected("--ctrl-c-console=abc").contains("needs a number"));
    }

    #[test]
    fn a_switch_with_a_value_is_rejected() {
        for arg in [
            "--print-cwd=1",
            "--print-argv=",
            "--spawn-descendant=yes",
            "--hold=1",
            "--detached-descendant=1",
            "--ignore-console-ctrl=1",
        ] {
            assert!(rejected(arg).contains("takes no value"), "{arg}");
        }
    }

    #[test]
    fn the_console_ctrl_flags_parse() {
        let plan = parse(&[
            "--ctrl-c-console=7".to_owned(),
            "--ignore-console-ctrl".to_owned(),
        ])
        .expect("valid flags");
        assert_eq!(plan.ctrl_c_console, Some(7));
        assert!(plan.ignore_console_ctrl);
    }

    #[test]
    fn the_console_ctrl_flags_need_windows() {
        for arg in ["--ctrl-c-console=1", "--ignore-console-ctrl"] {
            let plan = parse(&[arg.to_owned()]).expect(arg);
            for (os, allowed) in [(Os::Linux, false), (Os::Macos, false), (Os::Windows, true)] {
                let result = require_windows_for_console_flags(&plan, os);
                assert_eq!(result.is_ok(), allowed, "{arg} on {os:?}");
                if let Err(failure) = result {
                    assert_eq!(failure.code, EXIT_USAGE, "{arg} on {os:?}");
                    assert!(failure.message.contains("need windows"), "{arg}");
                }
            }
        }
        let plain = parse(&[]).expect("no flags");
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert!(
                require_windows_for_console_flags(&plain, os).is_ok(),
                "{os:?}"
            );
        }
    }
}
