#[cfg(unix)]
#[path = "terminal.rs"]
mod terminal;

#[cfg(unix)]
#[path = "lifecycle_unix.rs"]
mod unix_backend;

#[cfg(windows)]
#[path = "lifecycle_windows.rs"]
mod windows_backend;

#[cfg(unix)]
use terminal::{TerminalJob, allow_background_tty_writes};
#[cfg(unix)]
use unix_backend as backend;
#[cfg(windows)]
use windows_backend as backend;
#[cfg(all(test, windows))]
pub(crate) use windows_backend::RecordStop;
#[cfg(windows)]
use windows_backend::{TerminalJob, allow_background_tty_writes};

use alloc::fmt;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use core::time::Duration;
use dx_error::stdio::eprint_line;
use dx_os_sys::console::CtrlEvent;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use crate::groups::{self, GroupLease};

#[cfg(windows)]
pub use backend::install_console_stop;

/// Signals that stop dx and are forwarded to the child.
pub const STOP_SIGNALS: [i32; 3] = dx_os_sys::STOP_SIGNALS;

const FIRST_POLL: Duration = Duration::from_millis(1);

const FORWARD_SLOTS: usize = 8;

const OS_TREE: Tree = Tree {
    alive: backend::tree_alive,
    kill: backend::send_kill,
    send: backend::send,
};

const POLL_INTERVAL: Duration = Duration::from_millis(10);

const WITHDRAW_SIGNAL: i32 = 15;

static FORWARDS: [Slot; FORWARD_SLOTS] = [const { Slot::new() }; FORWARD_SLOTS];
static REGISTER: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Join(i32),
    Own,
    Owned,
}

/// What a child may leave running when it exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Descendants {
    /// The caller may detach them.
    Detachable,
    /// They stay in the foreground group of the terminal.
    Foreground,
    /// They are stopped with the child.
    Owned,
}

/// How a child gets its environment.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvPolicy {
    /// Only `vars`.
    Controlled {
        /// The variables.
        vars: Vec<(OsString, OsString)>,
    },
    /// The environment of dx plus `extra`.
    Inherited {
        /// The added variables.
        extra: Vec<(OsString, OsString)>,
    },
}

/// How much output to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CapturePolicy {
    /// The most bytes kept per stream.
    pub max_bytes: usize,
}

impl CapturePolicy {
    /// Keeps at most `max_bytes` per stream.
    #[inline]
    #[must_use]
    pub const fn new(max_bytes: usize) -> Self {
        Self { max_bytes }
    }
}

/// A command to run and capture.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SpawnSpec {
    /// The program and its arguments.
    pub argv: Vec<OsString>,
    /// The output limits.
    pub capture: CapturePolicy,
    /// The working directory.
    pub cwd: PathBuf,
    /// What may outlive the child.
    pub descendants: Descendants,
    /// The environment.
    pub env: EnvPolicy,
    /// The time the child may run.
    pub timeout: Duration,
}

impl SpawnSpec {
    /// A command to run in `cwd` with the given limits.
    #[inline]
    #[must_use]
    pub const fn new(
        argv: Vec<OsString>,
        capture: CapturePolicy,
        cwd: PathBuf,
        descendants: Descendants,
        env: EnvPolicy,
        timeout: Duration,
    ) -> Self {
        Self {
            argv,
            capture,
            cwd,
            descendants,
            env,
            timeout,
        }
    }
}

/// How a child ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Exit {
    /// It exited with this code.
    Code(i32),
    /// A signal ended it.
    Signal(i32),
}

impl Exit {
    /// The exit code, or `None` for a signal.
    #[inline]
    #[must_use]
    pub const fn code(&self) -> Option<i32> {
        match *self {
            Self::Code(code) => Some(code),
            Self::Signal(_) => None,
        }
    }
}

/// What happened to a captured child.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChildOutcome {
    /// It ended and wrote what is kept here.
    Finished {
        /// How it ended.
        exit: Exit,
        /// What it wrote to stderr.
        stderr: Vec<u8>,
        /// What it wrote to stdout.
        stdout: Vec<u8>,
    },
    /// It wrote more than the limit.
    OutputTooLarge {
        /// The byte limit.
        limit: usize,
    },
    /// It ran past its timeout.
    TimedOut,
}

/// How long each step of stopping a child may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CleanupBudget {
    /// The time to read what is left of its output.
    pub drain: Duration,
    /// The time after the forced stop.
    pub forced: Duration,
    /// The time after the polite stop.
    pub graceful: Duration,
}

impl CleanupBudget {
    /// The budget most callers use.
    pub const STANDARD: Self = Self {
        drain: Duration::from_secs(5),
        forced: Duration::from_secs(2),
        graceful: Duration::from_secs(2),
    };

    /// A budget with the given time for each step.
    #[inline]
    #[must_use]
    pub const fn new(drain: Duration, forced: Duration, graceful: Duration) -> Self {
        Self {
            drain,
            forced,
            graceful,
        }
    }

    /// The sum of all three steps.
    #[inline]
    #[must_use]
    pub const fn total(&self) -> Duration {
        self.graceful
            .saturating_add(self.forced)
            .saturating_add(self.drain)
    }
}

/// A child and the processes it started.
pub struct ProcessTree {
    owned: backend::OwnedChild,
}

impl fmt::Debug for ProcessTree {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcessTree").finish_non_exhaustive()
    }
}

impl ProcessTree {
    /// Stops the child and everything it started.
    #[inline]
    pub fn kill(&mut self) {
        backend::terminate_forced(&self.owned);
        let _: Option<ExitStatus> = poll_exit(
            &mut self.owned,
            after(Instant::now(), CleanupBudget::STANDARD.forced),
        );
    }

    /// Starts `command` as the root of a tree.
    ///
    /// # Errors
    ///
    /// Returns the spawn error.
    #[inline]
    pub fn spawn(command: &mut Command, descendants: Descendants) -> io::Result<Self> {
        backend::spawn_owned(command, descendants).map(|owned| Self { owned })
    }

    /// Takes the stderr pipe.
    #[inline]
    pub const fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.owned.take_stderr()
    }

    /// Takes the stdout pipe.
    #[inline]
    pub const fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.owned.take_stdout()
    }

    /// Waits up to `limit` for the child to exit.
    #[inline]
    pub fn wait_within(&mut self, limit: Duration) -> Option<ExitStatus> {
        poll_exit(&mut self.owned, after(Instant::now(), limit))
    }
}

enum Drain {
    Late,
    Panicked,
    Ready(Vec<u8>),
}

/// Where a streamed child writes.
#[non_exhaustive]
pub enum StreamOutput {
    /// To the stream of dx.
    Forward(Box<dyn io::Write + Send>),
    /// Inherit it.
    Inherit,
}

impl fmt::Debug for StreamOutput {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Forward(_) => f.write_str("Forward"),
            Self::Inherit => f.write_str("Inherit"),
        }
    }
}

/// Where a streamed child reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StreamStdin {
    /// Inherit it.
    Inherit,
    /// Read nothing.
    Null,
}

/// The process group of a streamed child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StreamGroup {
    /// Its own group, stopped with the child.
    Owned,
    /// The foreground group of the terminal.
    Terminal,
}

/// A command to run with its output streamed.
#[non_exhaustive]
pub struct StreamSpec {
    /// The program and its arguments.
    pub argv: Vec<OsString>,
    /// The working directory.
    pub cwd: PathBuf,
    /// The environment.
    pub env: EnvPolicy,
    /// The process group.
    pub group: StreamGroup,
    /// Files kept open until the child ends.
    pub held: Vec<File>,
    /// Where stderr goes.
    pub stderr: StreamOutput,
    /// Where stdin comes from.
    pub stdin: StreamStdin,
    /// Where stdout goes.
    pub stdout: StreamOutput,
}

impl StreamSpec {
    /// A command to run in `cwd` that inherits stdin and writes to the streams of dx.
    #[inline]
    #[must_use]
    pub const fn new(
        argv: Vec<OsString>,
        cwd: PathBuf,
        env: EnvPolicy,
        group: StreamGroup,
    ) -> Self {
        Self {
            argv,
            cwd,
            env,
            group,
            held: Vec::new(),
            stderr: StreamOutput::Inherit,
            stdin: StreamStdin::Inherit,
            stdout: StreamOutput::Inherit,
        }
    }
}

impl fmt::Debug for StreamSpec {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSpec")
            .field("argv", &self.argv)
            .field("cwd", &self.cwd)
            .field("env", &self.env)
            .field("group", &self.group)
            .field("held", &self.held)
            .field("stderr", &self.stderr)
            .field("stdin", &self.stdin)
            .field("stdout", &self.stdout)
            .finish()
    }
}

/// How a streamed child ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StreamOutcome {
    /// A stop signal cancelled it.
    Cancelled {
        /// The signal.
        signal: i32,
    },
    /// It ended.
    Exited(Exit),
    /// The caller withdrew it.
    Withdrawn,
}

struct Slot {
    claimed: AtomicBool,
    target: AtomicI32,
}

impl Slot {
    const fn new() -> Self {
        Self {
            claimed: AtomicBool::new(false),
            target: AtomicI32::new(0),
        }
    }
}

struct Forwarding {
    slot: Option<&'static Slot>,
    target: i32,
}

impl Forwarding {
    fn claimed(&self) -> bool {
        self.slot
            .is_some_and(|slot| slot.claimed.load(Ordering::SeqCst))
    }

    fn clear(&mut self) {
        if let Some(slot) = self.slot.take() {
            let _: i32 = slot
                .target
                .compare_exchange(self.target, 0i32, Ordering::SeqCst, Ordering::SeqCst)
                .unwrap_or_else(|current| current);
        }
        self.target = 0i32;
    }

    fn register(target: i32) -> Self {
        Self::register_in(&FORWARDS, target)
    }

    fn register_in(slots: &'static [Slot], target: i32) -> Self {
        let mut slot = None;
        if target != 0i32 {
            let _guard = REGISTER.lock().unwrap_or_else(PoisonError::into_inner);
            for candidate in slots {
                if candidate.target.load(Ordering::SeqCst) == 0i32 {
                    candidate.claimed.store(false, Ordering::SeqCst);
                    candidate.target.store(target, Ordering::SeqCst);
                    slot = Some(candidate);
                    break;
                }
            }
        }
        Self { slot, target }
    }
}

impl Drop for Forwarding {
    fn drop(&mut self) {
        self.clear();
    }
}

struct Tree {
    alive: fn(i32) -> bool,
    kill: fn(i32),
    send: fn(i32, i32),
}

struct StreamWatch<'watch> {
    cleanup: CleanupBudget,
    owned: bool,
    stop: &'watch dyn Fn() -> Option<i32>,
    target: i32,
    withdraw: &'watch dyn Fn() -> bool,
}

struct StreamWaited {
    status: Option<ExitStatus>,
    stopped: Option<i32>,
    withdrawn: bool,
}

#[cfg(windows)]
fn attached_targets(own: u32, members: Option<&[u32]>, console: &[u32]) -> Option<Vec<u32>> {
    let members = members?;
    if console.is_empty() {
        return None;
    }
    Some(
        members
            .iter()
            .copied()
            .filter(|pid| *pid != own && console.contains(pid))
            .collect(),
    )
}

fn after(at: Instant, span: Duration) -> Instant {
    const CENTURY: Duration = Duration::from_hours(100 * 365 * 24);
    at.checked_add(span)
        .or_else(|| at.checked_add(CENTURY))
        .unwrap_or(at)
}

/// Runs the command in `spec` and captures its output.
///
/// # Errors
///
/// Returns the spawn error, or an error when `spec` has no program.
#[inline]
pub fn run(spec: &SpawnSpec) -> io::Result<ChildOutcome> {
    run_within(spec, CleanupBudget::STANDARD)
}

/// Runs the command in `spec` with `cleanup` as the stop budget.
///
/// # Errors
///
/// Returns the spawn error, or an error when `spec` has no program.
#[inline]
pub fn run_within(spec: &SpawnSpec, cleanup: CleanupBudget) -> io::Result<ChildOutcome> {
    run_within_until(spec, cleanup, &|| None)
}

/// Runs the command in `spec` until it ends or `stop` returns a signal.
///
/// # Errors
///
/// Returns the spawn error, or an error when `spec` has no program.
#[inline]
pub fn run_within_until(
    spec: &SpawnSpec,
    cleanup: CleanupBudget,
    stop: &dyn Fn() -> Option<i32>,
) -> io::Result<ChildOutcome> {
    let (program, args) = spec
        .argv
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invocation needs a binary"))?;
    let mut command = Command::new(program);
    let _: &mut Command = command
        .args(args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_env(&mut command, &spec.env);
    run_command_until(
        &mut command,
        &spec.capture,
        spec.timeout,
        spec.descendants,
        cleanup,
        stop,
    )
}

/// Runs `command` until it ends or `stop` returns a signal.
///
/// # Errors
///
/// Returns the spawn error.
#[inline]
pub fn run_command_until(
    command: &mut Command,
    capture: &CapturePolicy,
    timeout: Duration,
    descendants: Descendants,
    cleanup: CleanupBudget,
    stop: &dyn Fn() -> Option<i32>,
) -> io::Result<ChildOutcome> {
    run_command_with_input(command, None, capture, timeout, descendants, cleanup, stop)
}

/// Runs `command` with `input` on stdin until it ends or `stop` returns a signal.
///
/// # Errors
///
/// Returns the spawn error.
#[inline]
pub fn run_command_with_input(
    command: &mut Command,
    input: Option<&[u8]>,
    capture: &CapturePolicy,
    timeout: Duration,
    descendants: Descendants,
    cleanup: CleanupBudget,
    stop: &dyn Fn() -> Option<i32>,
) -> io::Result<ChildOutcome> {
    let _: &mut Command = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::apply_bazel_env(command);
    let mut owned = backend::spawn_owned(command, descendants)?;
    if let (Some(bytes), Some(mut stdin)) = (input, owned.take_stdin()) {
        let payload = bytes.to_vec();
        drop(thread::spawn(move || {
            use std::io::Write as _;
            drop(stdin.write_all(&payload));
        }));
    }
    let limit = capture.max_bytes;
    let over = Arc::new(AtomicBool::new(false));
    let stdout_rx = drain_pipe(owned.take_stdout(), limit, Arc::clone(&over));
    let stderr_rx = drain_pipe(owned.take_stderr(), limit, Arc::clone(&over));
    let start = Instant::now();
    let soft = after(start, timeout);
    let mut hard = after(soft, cleanup.total());
    let mut status = None;
    let mut wait_error = None;
    let mut pause = FIRST_POLL;
    while Instant::now() < soft {
        if stop().is_some() || over.load(Ordering::SeqCst) {
            hard = after(Instant::now(), cleanup.total());
            break;
        }
        match owned.try_wait() {
            Ok(Some(exit)) => {
                status = Some(exit);
                break;
            }
            Ok(None) => {
                let remaining = soft.saturating_duration_since(Instant::now());
                thread::sleep(pause.min(remaining));
                pause = pause.saturating_mul(2).min(POLL_INTERVAL);
            }
            // LCOV_EXCL_START - reason: try_wait failing on a live child cannot be provoked, issue: 8104
            Err(err) => {
                wait_error = Some(err);
                break;
            } // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
        }
    }
    // LCOV_EXCL_START - reason: try_wait failing on a live child cannot be provoked, issue: 8104
    if let Some(err) = wait_error {
        backend::terminate_forced(&owned);
        let _: Option<ExitStatus> = poll_exit(&mut owned, hard);
        return Err(err);
    }
    // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    if let Some(exit) = status {
        backend::end_owned_descendants(&owned);
        let out_drain = collect(&stdout_rx, hard);
        let err_drain = collect(&stderr_rx, hard);
        if let (Drain::Ready(stdout), Drain::Ready(stderr)) = (out_drain, err_drain) {
            if stdout.len() > limit || stderr.len() > limit {
                backend::terminate_forced(&owned);
                Ok(ChildOutcome::OutputTooLarge { limit })
            } else {
                Ok(ChildOutcome::Finished {
                    exit: exit_of(exit),
                    stderr,
                    stdout,
                })
            }
        } else {
            backend::terminate_forced(&owned);
            Ok(ChildOutcome::TimedOut)
        }
    } else {
        backend::terminate_graceful(&owned);
        let _: Option<ExitStatus> = poll_exit(
            &mut owned,
            hard.min(after(Instant::now(), cleanup.graceful)),
        );
        backend::terminate_forced(&owned);
        let _: Option<ExitStatus> =
            poll_exit(&mut owned, hard.min(after(Instant::now(), cleanup.forced)));
        drop(collect(&stdout_rx, hard));
        drop(collect(&stderr_rx, hard));
        if over.load(Ordering::SeqCst) {
            Ok(ChildOutcome::OutputTooLarge { limit })
        } else {
            Ok(ChildOutcome::TimedOut)
        }
    }
}

fn apply_env(command: &mut Command, env: &EnvPolicy) {
    match *env {
        EnvPolicy::Inherited { ref extra } => {
            let _: &mut Command = command.envs(extra.iter().map(|pair| (&pair.0, &pair.1)));
        }
        EnvPolicy::Controlled { ref vars } => {
            let _: &mut Command = command
                .env_clear()
                .envs(vars.iter().map(|pair| (&pair.0, &pair.1)));
        }
    }
}

pub(crate) fn exit_of(status: ExitStatus) -> Exit {
    exit_from(status.code(), backend::termination_signal(status))
}

fn exit_from(code: Option<i32>, signal: Option<i32>) -> Exit {
    code.map_or_else(|| Exit::Signal(signal.unwrap_or(0i32)), Exit::Code)
}

fn poll_exit(owned: &mut backend::OwnedChild, until: Instant) -> Option<ExitStatus> {
    loop {
        match owned.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                let now = Instant::now();
                if now >= until {
                    return None;
                }
                thread::sleep(POLL_INTERVAL.min(until.saturating_duration_since(now)));
            }
            Err(_) => return None, // LCOV_EXCL_LINE - reason: try_wait failing on a live child cannot be provoked, issue: 8104
        }
    }
}

fn collect(rx: &mpsc::Receiver<Vec<u8>>, until: Instant) -> Drain {
    let remaining = until.saturating_duration_since(Instant::now());
    match rx.recv_timeout(remaining) {
        Ok(buf) => Drain::Ready(buf),
        Err(RecvTimeoutError::Timeout) => Drain::Late,
        Err(RecvTimeoutError::Disconnected) => Drain::Panicked, // LCOV_EXCL_LINE - reason: the drain thread cannot panic, issue: 8104
    }
}

fn drain_pipe<R>(pipe: Option<R>, limit: usize, over: Arc<AtomicBool>) -> mpsc::Receiver<Vec<u8>>
where
    R: io::Read + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    match pipe {
        None => {
            drop(tx.send(Vec::new()));
        }
        Some(mut reader) => {
            drop(thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 0x4000];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            let room = limit.saturating_add(1).saturating_sub(buf.len());
                            buf.extend(chunk.iter().take(n.min(room)));
                            if buf.len() > limit {
                                over.store(true, Ordering::SeqCst);
                            }
                        }
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                drop(tx.send(buf));
            }));
        }
    }
    rx
}

/// The exit signal for a Windows console event, or `None` when dx keeps running.
#[inline]
#[must_use]
pub const fn console_stop_signal(event: CtrlEvent) -> Option<i32> {
    if matches!(event, CtrlEvent::Interrupt | CtrlEvent::Break) {
        Some(2)
    } else {
        None
    }
}

// LCOV_EXCL_START - reason: the signal handler entry records a process-wide interrupt, issue: 8104
/// Forwards a stop signal to the running children and records it.
#[inline]
pub fn forward_stop(signo: i32) {
    forward_from(&FORWARDS, signo, crate::record_interrupt, backend::send);
}
// LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104

fn forward_from(slots: &[Slot], signo: i32, record: fn(i32), send: fn(i32, i32)) {
    let mut targets = [0i32; FORWARD_SLOTS];
    for (copy, slot) in targets.iter_mut().zip(slots) {
        let target = slot.target.load(Ordering::SeqCst);
        if target != 0i32 {
            slot.claimed.store(true, Ordering::SeqCst);
            *copy = target;
        }
    }
    record(signo);
    for target in targets {
        if target != 0i32 {
            send(target, signo);
        }
    }
}

/// True when dx runs in the foreground group of its terminal.
#[inline]
#[must_use]
pub fn terminal_foreground() -> bool {
    backend::terminal_foreground()
}

/// The group a streamed child should join.
#[inline]
#[must_use]
pub fn stream_group() -> StreamGroup {
    stream_group_for(terminal_foreground())
}

const fn stream_group_for(foreground: bool) -> StreamGroup {
    if foreground {
        StreamGroup::Terminal
    } else {
        StreamGroup::Owned
    }
}

const fn stream_stdin(requested: StreamStdin, own_group: bool, stdin_tty: bool) -> StreamStdin {
    if matches!(requested, StreamStdin::Inherit) && own_group && stdin_tty {
        StreamStdin::Null
    } else {
        requested
    }
}

/// Runs `spec` with its output streamed until it ends or `stop` returns a signal.
///
/// # Errors
///
/// Returns the spawn error, or an error when `spec` has no program.
#[inline]
pub fn run_streamed(
    spec: StreamSpec,
    cleanup: CleanupBudget,
    stop: &dyn Fn() -> Option<i32>,
) -> io::Result<StreamOutcome> {
    run_streamed_until(spec, cleanup, stop, &|| false)
}

/// Runs `spec` with its output streamed until it ends, `stop` returns a signal, or `withdraw` is true.
///
/// # Errors
///
/// Returns the spawn error, or an error when `spec` has no program.
#[inline]
pub fn run_streamed_until(
    spec: StreamSpec,
    cleanup: CleanupBudget,
    stop: &dyn Fn() -> Option<i32>,
    withdraw: &dyn Fn() -> bool,
) -> io::Result<StreamOutcome> {
    run_streamed_in(spec, cleanup, stop, withdraw, groups::lease_dir())
}

pub(crate) fn run_streamed_in(
    spec: StreamSpec,
    cleanup: CleanupBudget,
    stop: &dyn Fn() -> Option<i32>,
    withdraw: &dyn Fn() -> bool,
    lease_dir: Option<&Path>,
) -> io::Result<StreamOutcome> {
    if let Some(signal) = stop() {
        return Ok(StreamOutcome::Cancelled { signal });
    }
    if withdraw() {
        return Ok(StreamOutcome::Withdrawn);
    }
    let mut command = streamed_command(&spec)?;
    let owned = spec.group == StreamGroup::Owned;
    let lease = lease_dir.filter(|_| owned).and_then(GroupLease::acquire_in);
    let held = spec.held;
    let mut job = if owned { None } else { TerminalJob::start() };
    let terminal = job.is_some();
    let group = match (job.as_ref(), owned) {
        (_, true) => Group::Owned,
        (Some(started), false) => Group::Join(started.pgid()), // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        (None, false) => Group::Own,
    };
    let own_group = matches!(group, Group::Own);
    let _: &mut Command = command.stdin(
        match stream_stdin(spec.stdin, own_group, io::stdin().is_terminal()) {
            StreamStdin::Inherit => Stdio::inherit(),
            StreamStdin::Null => Stdio::null(),
        },
    );
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(recorder) = lease.as_ref() {
        recorder.record_from_child(&mut command);
    }
    let (mut child, _tree) = backend::spawn_streamed(&mut command, group, &held)?;
    drop(command);
    if let Some(recorder) = lease.as_ref()
        && let Err(error) = recorder.record_unwritten(child.id().cast_signed())
    {
        eprint_line(format_args!(
            "dx: cannot record process group lease {}: {error}",
            recorder.path().display()
        ));
    }
    let watch = StreamWatch {
        cleanup,
        owned,
        stop,
        target: backend::stream_target(&child, group),
        withdraw,
    };
    let mut forwarding = Forwarding::register(watch.target);
    let initial = stop();
    if let Some(signal) = initial.filter(|_| !forwarding.claimed()) {
        backend::send(watch.target, signal);
    }
    let mut drained = Vec::new();
    if let (StreamOutput::Forward(sink), Some(stdout)) = (spec.stdout, child.stdout.take()) {
        drained.push(copy_out(stdout, sink));
    }
    if let (StreamOutput::Forward(sink), Some(stderr)) = (spec.stderr, child.stderr.take()) {
        drained.push(copy_out(stderr, sink));
    }
    let waited = match wait_streamed(&mut child, job.as_ref(), &watch, initial) {
        Ok(waited) => waited,
        Err(err) => {
            let _taken = job.take();
            return Err(err);
        }
    };
    if !owned {
        forwarding.clear();
        if let Some(tty_job) = job.take() {
            settle_reported(&tty_job); // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        }
    }
    let mut stopped = waited.stopped;
    if stopped.is_none()
        && let Some(signo) = group_stop(terminal, waited.status.map(exit_of))
    {
        // LCOV_EXCL_START - reason: needs a controlling terminal, issue: 8104
        crate::record_interrupt(signo);
        stopped = Some(signo);
    } // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
    let settled = settle_streamed(&mut drained, &watch, stopped, waited.withdrawn);
    drop(forwarding);
    drop(lease);
    Ok(match (settled, waited.status) {
        (Some(signal), _) => StreamOutcome::Cancelled { signal },
        (None, Some(status)) if !waited.withdrawn => StreamOutcome::Exited(exit_of(status)),
        (None, _) => StreamOutcome::Withdrawn,
    })
}

fn streamed_command(spec: &StreamSpec) -> io::Result<Command> {
    let (program, args) = spec
        .argv
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invocation needs a binary"))?;
    let mut command = Command::new(program);
    let _: &mut Command = command
        .args(args)
        .current_dir(&spec.cwd)
        .stdout(output_stdio(&spec.stdout))
        .stderr(output_stdio(&spec.stderr));
    apply_env(&mut command, &spec.env);
    crate::apply_bazel_env(&mut command);
    Ok(command)
}

fn wait_streamed(
    child: &mut Child,
    job: Option<&TerminalJob>,
    watch: &StreamWatch<'_>,
    initial: Option<i32>,
) -> io::Result<StreamWaited> {
    let cleanup = watch.cleanup;
    let mut stopped = initial;
    let mut withdrawn = false;
    let mut escalate_at = stopped
        .filter(|_| watch.owned)
        .map(|_| after(Instant::now(), cleanup.graceful));
    let mut abandon_at = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            // LCOV_EXCL_START - reason: try_wait failing on a live child cannot be provoked, issue: 8104
            Err(err) => {
                backend::force_stream(child, watch.target);
                return Err(err);
            } // LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104
        }
        if let Some(tty_job) = job {
            record_reported(tty_job); // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
            tty_job.tend(child.id().cast_signed()); // LCOV_EXCL_LINE - reason: needs a controlling terminal, issue: 8104
        }
        if stopped.is_none() {
            stopped = (watch.stop)();
            if stopped.is_some() && watch.owned && escalate_at.is_none() && abandon_at.is_none() {
                escalate_at = Some(after(Instant::now(), cleanup.graceful));
            }
        }
        if stopped.is_none() && !withdrawn && (watch.withdraw)() {
            withdrawn = true;
            backend::send(watch.target, WITHDRAW_SIGNAL);
            escalate_at = Some(after(Instant::now(), cleanup.graceful));
        }
        let now = Instant::now();
        if escalate_at.is_some_and(|at| now >= at) {
            backend::force_stream(child, watch.target);
            escalate_at = None;
            abandon_at = Some(after(now, cleanup.forced));
        }
        if abandon_at.is_some_and(|at| now >= at) {
            break None; // LCOV_EXCL_LINE - reason: a child that survives SIGKILL cannot be provoked, issue: 8104
        }
        thread::sleep(POLL_INTERVAL);
    };
    Ok(StreamWaited {
        status,
        stopped,
        withdrawn,
    })
}

fn settle_streamed(
    drained: &mut Vec<mpsc::Receiver<()>>,
    watch: &StreamWatch<'_>,
    initial: Option<i32>,
    withdrawn: bool,
) -> Option<i32> {
    let mut stopped = initial;
    let deadline = after(Instant::now(), watch.cleanup.drain);
    while !drained.is_empty() {
        if stopped.is_none() {
            stopped = (watch.stop)();
        }
        if stopped.is_some() || withdrawn || Instant::now() >= deadline {
            break;
        }
        await_drained(drained, after(Instant::now(), POLL_INTERVAL));
    }
    if stopped.is_none() {
        stopped = (watch.stop)();
    }
    let settle = stopped.is_some()
        || withdrawn
        || (watch.owned && withdraw_leftover(&OS_TREE, watch.target));
    if settle {
        if watch.owned {
            settle_owned_tree(&OS_TREE, watch.target, watch.cleanup);
        }
        let until = after(Instant::now(), watch.cleanup.forced);
        while !drained.is_empty() && Instant::now() < until {
            await_drained(drained, until);
        }
    }
    stopped
}

fn group_stop(terminal: bool, exit: Option<Exit>) -> Option<i32> {
    match exit {
        Some(Exit::Signal(signo)) if terminal && STOP_SIGNALS.contains(&signo) => Some(signo),
        _ => None,
    }
}

// LCOV_EXCL_START - reason: needs a controlling terminal, issue: 8104
fn record_reported(job: &TerminalJob) {
    while let Some(signo) = job.take_reported() {
        crate::record_interrupt(signo);
    }
}

fn settle_reported(job: &TerminalJob) {
    for signo in job.settle() {
        crate::record_interrupt(signo);
    }
    record_reported(job);
}
// LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104

fn withdraw_leftover(tree: &Tree, target: i32) -> bool {
    let alive = (tree.alive)(target);
    if alive {
        (tree.send)(target, WITHDRAW_SIGNAL);
    }
    alive
}

fn settle_owned_tree(tree: &Tree, target: i32, cleanup: CleanupBudget) {
    if !wait_tree_gone(tree, target, after(Instant::now(), cleanup.graceful)) {
        (tree.kill)(target);
        let _gone = wait_tree_gone(tree, target, after(Instant::now(), cleanup.forced));
    }
}

fn wait_tree_gone(tree: &Tree, target: i32, until: Instant) -> bool {
    loop {
        if !(tree.alive)(target) {
            return true;
        }
        let now = Instant::now();
        if now >= until {
            return false;
        }
        thread::sleep(POLL_INTERVAL.min(until.saturating_duration_since(now)));
    }
}

fn output_stdio(output: &StreamOutput) -> Stdio {
    match *output {
        StreamOutput::Inherit => Stdio::inherit(),
        StreamOutput::Forward(_) => Stdio::piped(),
    }
}

fn await_drained(pending: &mut Vec<mpsc::Receiver<()>>, until: Instant) {
    let wait = until.saturating_duration_since(Instant::now());
    if let Some(first) = pending.first()
        && !matches!(first.recv_timeout(wait), Err(RecvTimeoutError::Timeout))
    {
        drop(pending.remove(0));
    }
    pending.retain(|rx| matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}

fn copy_out<R>(mut pipe: R, mut sink: Box<dyn io::Write + Send>) -> mpsc::Receiver<()>
where
    R: io::Read + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    drop(thread::spawn(move || {
        allow_background_tty_writes();
        drop(io::copy(&mut pipe, &mut sink));
        drop(sink.flush());
        drop(pipe);
        tx.send(()).unwrap_or_default();
    }));
    rx
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod lifecycle_tests;
