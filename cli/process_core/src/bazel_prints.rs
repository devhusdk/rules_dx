#[cfg(test)]
#[path = "bazel_prints_tests.rs"]
mod bazel_prints_tests;
use crate::state_loss::without_escapes;
use core::fmt;
use dx_error::stdio;
use std::io::{self, Write};

pub const QUIET_EVENT_FILTERS: &str = "--ui_event_filters=-info,-debug";
const PRINTS_SHOWN: &str = "--ui_event_filters=-info";
const PRINT: &str = "DEBUG: ";
const WARNING: &str = "WARNING: ";
const LOCATED_WARNING: &str = ": WARNING: ";
const EVENT_STARTS: [&str; 35] = [
    "DEBUG: ",
    "INFO: ",
    "WARNING: ",
    "ERROR: ",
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

/// What a stderr line is to the print filter.
#[derive(Clone, Copy, Debug)]
enum Line {
    QuietPrint,
    WarningPrint,
    OtherEvent,
    Continuation,
}

/// Classifies one line, with escapes already removed, by how Bazel starts an event or status line.
fn classify(line: &str) -> Line {
    let line = line.trim_start();
    match line.strip_prefix(PRINT) {
        Some(message) if warns(message) => Line::WarningPrint,
        Some(_) => Line::QuietPrint,
        None if starts_event(line) => Line::OtherEvent,
        None => Line::Continuation,
    }
}

fn starts_event(line: &str) -> bool {
    EVENT_STARTS.iter().any(|start| line.starts_with(start))
        || line
            .strip_prefix('[')
            .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()))
}

fn show_prints(argv: &[String]) -> Option<Vec<String>> {
    let end = argv
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(argv.len());
    let (flags, rest) = argv.split_at(end);
    flags.iter().any(|arg| arg == QUIET_EVENT_FILTERS).then(|| {
        flags
            .iter()
            .map(|arg| {
                if arg == QUIET_EVENT_FILTERS {
                    PRINTS_SHOWN.to_owned()
                } else {
                    arg.clone()
                }
            })
            .chain(rest.iter().cloned())
            .collect()
    })
}

#[inline]
#[must_use]
pub fn print_filtered(
    argv: Vec<String>,
    stderr: Box<dyn Write + Send>,
) -> (Vec<String>, Box<dyn Write + Send>) {
    match show_prints(&argv) {
        Some(shown) => (shown, Box::new(PrintFilter::new(stderr))),
        None => (argv, stderr),
    }
}

fn print_warnings(stderr: &[u8]) -> Vec<String> {
    let raw = String::from_utf8_lossy(stderr);
    let text = without_escapes(&raw);
    let mut warnings = Vec::new();
    let mut in_warning = false;
    for line in text.lines() {
        match classify(line) {
            Line::WarningPrint => {
                in_warning = true;
                warnings.push(line.trim().to_owned());
            }
            Line::QuietPrint | Line::OtherEvent => in_warning = false,
            Line::Continuation if in_warning => warnings.push(line.trim_end().to_owned()),
            Line::Continuation => {}
        }
    }
    warnings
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

struct PrintFilter {
    inner: Box<dyn Write + Send>,
    partial: Vec<u8>,
    dropping: bool,
}

impl fmt::Debug for PrintFilter {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrintFilter")
            .field("partial", &self.partial)
            .field("dropping", &self.dropping)
            .finish_non_exhaustive()
    }
}

impl PrintFilter {
    fn new(inner: Box<dyn Write + Send>) -> Self {
        Self {
            inner,
            partial: Vec::new(),
            dropping: false,
        }
    }

    fn pass_partial(&mut self) -> io::Result<()> {
        let passed = pass(&mut *self.inner, &mut self.dropping, &self.partial);
        self.partial.clear();
        passed
    }
}

/// Writes `line` unless it belongs to a quiet print, whose message runs until the next event.
fn pass(inner: &mut dyn Write, dropping: &mut bool, line: &[u8]) -> io::Result<()> {
    if line.is_empty() {
        return Ok(());
    }
    match classify(&without_escapes(&String::from_utf8_lossy(line))) {
        Line::QuietPrint => *dropping = true,
        Line::WarningPrint | Line::OtherEvent => *dropping = false,
        Line::Continuation => {}
    }
    if *dropping {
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
                pass(&mut *self.inner, &mut self.dropping, piece)?;
            } else {
                self.partial.extend_from_slice(piece);
                self.pass_partial()?;
            }
        }
        Ok(buf.len())
    }
}
