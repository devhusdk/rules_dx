#[cfg(test)]
#[path = "bazel_prints_tests.rs"]
mod bazel_prints_tests;
use crate::state_loss::verb;
use core::fmt;
use dx_error::stdio;
use dx_tool_sys::text::strip_ansi;
use std::io::{self, Write};

pub const QUIET_EVENT_FILTERS: &str = "--ui_event_filters=-info,-debug";
pub const KEEP_ACTION_OUTPUT: &str = "--ui_keep_action_output";
const INFO_FILTER: &str = "--ui_event_filters=-info";
const RUN: &str = "run";
const EVENT_FILTERS: &str = "--ui_event_filters=";
const PRINT: &str = "DEBUG: ";
const PRINTING_FILES: [&str; 2] = [".bzl", ".bazel"];
const INFO: &str = "INFO: ";
const PROGRAM_START: &str = "INFO: Running command line:";
const OUTPUT_STARTS: [&str; 2] = ["INFO: From ", "ERROR: "];
const RESULT_STARTS: [&str; 2] = ["Target //", "Target @"];
const WARNING: &str = "WARNING: ";
const LOCATED_WARNING: &str = ": WARNING: ";
const EVENT_STARTS: [&str; 32] = [
    "WARNING: ",
    "FATAL: ",
    "FAIL: ",
    "CANCELLED: ",
    "SUBCOMMAND: ",
    "Target ",
    "Aspect ",
    "Loading:",
    "Analyzing:",
    "Computing main repo mapping:",
    "Starting local Bazel server",
    "Extracting Bazel installation",
    "Another command ",
    "Waiting for it to complete...",
    "Install base ('",
    "Corrupt installation: file '",
    "Cannot read '",
    "The install_base directory '",
    "Removing previous installation at '",
    "install base directory '",
    "Running host JVM under debugger",
    "... still trying to connect to local ",
    "Server crashed during startup.",
    "Killed non-responsive server process",
    "$TEST_TMPDIR defined, some defaults will be overridden",
    "Could not interrupt server: (",
    "Server returned messages after reporting exit code",
    "Server response cookie invalid, exiting",
    "Cannot write to ",
    "Server terminated abruptly (error code: ",
    "Server finished RPC without an explicit exit code",
    "Server requested exec() but did not pass a binary to execute",
];

#[inline]
#[must_use]
pub fn event_text(line: &str) -> String {
    let line = strip_ansi(line);
    let line = line.trim_start_matches('\r');
    after_timestamp(line).unwrap_or(line).to_owned()
}

fn after_timestamp(line: &str) -> Option<&str> {
    let (time, event) = line.strip_prefix('(')?.split_once(") ")?;
    let two_digits = |part: &str| part.len() == 2 && part.chars().all(|ch| ch.is_ascii_digit());
    (time.len() == "HH:mm:ss".len() && time.split(':').all(two_digits)).then_some(event)
}

#[inline]
#[must_use]
pub fn starts_entry(line: &str) -> bool {
    let line = event_text(line);
    starts_with_any(&line, &["ERROR: ", INFO, PRINT]) || starts_event(&line)
}

#[derive(Clone, Copy, Debug)]
enum Line {
    ActionOutput,
    Continuation,
    Info,
    OtherEvent,
    QuietPrint,
    WarningPrint,
}

fn classify(line: &str) -> Line {
    let line = line.trim_start();
    if let Some(message) = line.strip_prefix(PRINT) {
        if warns(message) {
            Line::WarningPrint
        } else {
            Line::QuietPrint
        }
    } else if starts_with_any(line, &OUTPUT_STARTS) {
        Line::ActionOutput
    } else if line.starts_with(INFO) {
        Line::Info
    } else if starts_event(line) {
        Line::OtherEvent
    } else {
        Line::Continuation
    }
}

fn starts_with_any(line: &str, starts: &[&str]) -> bool {
    starts.iter().any(|start| line.starts_with(start))
}

fn starts_event(line: &str) -> bool {
    starts_with_any(line, &EVENT_STARTS)
        || line
            .strip_prefix('[')
            .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()))
}

fn ends_output(line: &str) -> bool {
    let line = line.trim_start();
    starts_with_any(line, &RESULT_STARTS)
        || is_progress(line)
        || line.strip_prefix(PRINT).is_some_and(is_located)
}

fn is_progress(line: &str) -> bool {
    line.strip_prefix('[')
        .and_then(|rest| rest.split_once("] "))
        .and_then(|(counts, _)| counts.split_once(" / "))
        .is_some_and(|(done, total)| is_count(done) && is_count(total))
}

fn is_located(message: &str) -> bool {
    let mut parts = message
        .split_once(": ")
        .map_or("", |(location, _)| location)
        .rsplitn(3, ':');
    let (Some(column), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    is_count(column) && is_count(line) && PRINTING_FILES.iter().any(|end| path.ends_with(end))
}

fn is_count(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit() || ch == ',')
}

fn take_quiet_filter(argv: Vec<String>) -> (Vec<String>, bool) {
    let end = argv
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(argv.len());
    let (flags, rest) = argv.split_at(end);
    if !flags.iter().any(|arg| arg == QUIET_EVENT_FILTERS) {
        return (argv, false);
    }
    let kept: Vec<String> = flags
        .iter()
        .filter(|arg| *arg != QUIET_EVENT_FILTERS)
        .cloned()
        .collect();
    let quiet = !kept.iter().any(|arg| arg.starts_with(EVENT_FILTERS));
    (
        kept.into_iter().chain(rest.iter().cloned()).collect(),
        quiet,
    )
}

#[inline]
#[must_use]
pub fn unfiltered(argv: Vec<String>) -> Vec<String> {
    take_quiet_filter(argv).0
}

#[inline]
#[must_use]
pub fn print_filtered(
    argv: Vec<String>,
    stderr: Box<dyn Write + Send>,
) -> (Vec<String>, Box<dyn Write + Send>) {
    let (shown, quiet) = take_quiet_filter(argv.clone());
    if !quiet {
        return (shown, stderr);
    }
    let launched = if verb(&argv) == Some(RUN) {
        shown
    } else {
        argv.into_iter().map(without_debug_filter).collect()
    };
    (launched, Box::new(PrintFilter::new(stderr)))
}

fn without_debug_filter(arg: String) -> String {
    if arg == QUIET_EVENT_FILTERS {
        INFO_FILTER.to_owned()
    } else {
        arg
    }
}

fn print_warnings(stderr: &[u8]) -> Vec<String> {
    let raw = String::from_utf8_lossy(stderr);
    let text = strip_ansi(&raw);
    let mut warnings = Vec::new();
    let mut in_warning = false;
    for line in text.lines() {
        match classify(line) {
            Line::WarningPrint => {
                in_warning = true;
                warnings.push(line.trim().to_owned());
            }
            Line::ActionOutput | Line::Info | Line::OtherEvent | Line::QuietPrint => {
                in_warning = false;
            }
            Line::Continuation if in_warning => warnings.push(line.trim_end().to_owned()),
            Line::Continuation => {}
        }
    }
    warnings
}

#[inline]
pub fn write_print_warnings(stderr: &[u8], shown: &mut dyn Write) -> io::Result<()> {
    print_warnings(stderr)
        .iter()
        .try_for_each(|line| writeln!(shown, "{line}"))
}

#[inline]
pub fn forward_print_warnings(stderr: &[u8]) {
    for line in print_warnings(stderr) {
        stdio::eprint_line(format_args!("{line}"));
    }
}

fn warns(message: &str) -> bool {
    message.starts_with(WARNING) || message.contains(LOCATED_WARNING)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    ActionOutput,
    Info,
    Passing,
    Program,
    ProgramStart,
    QuietPrint,
}

impl State {
    fn after(self, line: &str) -> Self {
        if matches!(self, Self::Program | Self::ProgramStart) {
            return Self::Program;
        }
        if line.trim_start().starts_with(PROGRAM_START) {
            return Self::ProgramStart;
        }
        if self == Self::ActionOutput && !ends_output(line) {
            return self;
        }
        match classify(line) {
            Line::ActionOutput => Self::ActionOutput,
            Line::Info => Self::Info,
            Line::QuietPrint => Self::QuietPrint,
            Line::OtherEvent | Line::WarningPrint => Self::Passing,
            Line::Continuation if self == Self::Info && !line.starts_with([' ', '\t']) => {
                Self::Passing
            }
            Line::Continuation => self,
        }
    }

    const fn is_hidden(self) -> bool {
        matches!(self, Self::Info | Self::ProgramStart | Self::QuietPrint)
    }
}

struct PrintFilter {
    inner: Box<dyn Write + Send>,
    partial: Vec<u8>,
    state: State,
}

impl fmt::Debug for PrintFilter {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrintFilter")
            .field("partial", &self.partial)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl PrintFilter {
    fn new(inner: Box<dyn Write + Send>) -> Self {
        Self {
            inner,
            partial: Vec::new(),
            state: State::Passing,
        }
    }

    fn pass_partial(&mut self) -> io::Result<()> {
        let passed = pass(&mut *self.inner, &mut self.state, &self.partial);
        self.partial.clear();
        passed
    }
}

fn pass(inner: &mut dyn Write, state: &mut State, line: &[u8]) -> io::Result<()> {
    if line.is_empty() {
        return Ok(());
    }
    *state = state.after(&strip_ansi(&String::from_utf8_lossy(line)));
    if state.is_hidden() {
        Ok(())
    } else {
        inner.write_all(line)
    }
}

impl Write for PrintFilter {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        self.pass_partial()?;
        self.inner.flush()
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for piece in buf.split_inclusive(|&byte| byte == b'\n') {
            if piece.last() != Some(&b'\n') {
                self.partial.extend_from_slice(piece);
            } else if self.partial.is_empty() {
                pass(&mut *self.inner, &mut self.state, piece)?;
            } else {
                self.partial.extend_from_slice(piece);
                self.pass_partial()?;
            }
        }
        Ok(buf.len())
    }
}
