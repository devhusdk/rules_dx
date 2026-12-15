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
    without_escapes(&String::from_utf8_lossy(stderr))
        .lines()
        .map(str::trim)
        .filter(|line| line.strip_prefix(PRINT).is_some_and(warns))
        .map(str::to_owned)
        .collect()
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

fn quiet_print(line: &[u8]) -> bool {
    without_escapes(&String::from_utf8_lossy(line))
        .trim_start()
        .strip_prefix(PRINT)
        .is_some_and(|message| !warns(message))
}

struct PrintFilter {
    inner: Box<dyn Write + Send>,
    partial: Vec<u8>,
}

impl fmt::Debug for PrintFilter {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrintFilter")
            .field("partial", &self.partial)
            .finish_non_exhaustive()
    }
}

impl PrintFilter {
    fn new(inner: Box<dyn Write + Send>) -> Self {
        Self {
            inner,
            partial: Vec::new(),
        }
    }

    fn pass_partial(&mut self) -> io::Result<()> {
        let passed = pass(&mut *self.inner, &self.partial);
        self.partial.clear();
        passed
    }
}

fn pass(inner: &mut dyn Write, line: &[u8]) -> io::Result<()> {
    if line.is_empty() || quiet_print(line) {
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
                pass(&mut *self.inner, piece)?;
            } else {
                self.partial.extend_from_slice(piece);
                self.pass_partial()?;
            }
        }
        Ok(buf.len())
    }
}
