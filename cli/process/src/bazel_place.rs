#[cfg(test)]
#[path = "bazel_place_tests.rs"]
mod tests;
use dx_error::Location;
use dx_path::without_verbatim;
use dx_tool_sys::text::strip_ansi;
use std::path::Path;

const ERROR: &str = "ERROR: ";

#[inline]
#[must_use]
pub fn first_error(stderr: &str, cwd: &Path) -> Option<Location> {
    let mut lines = stderr.lines().map(strip_ansi).peekable();
    while let Some(line) = lines.next() {
        let Some(problem) = line.trim_start_matches('\r').strip_prefix(ERROR) else {
            continue;
        };
        if problem.starts_with("Traceback ") {
            if let Some((file, at)) = lines.peek().and_then(|call| toplevel_call(call)) {
                return Some(place(file, at.split_once(',')?.0.parse().ok()?, cwd));
            }
        } else if let Some((file, at, message)) = file_and_line(problem) {
            let action_failed = message.contains(" failed: ");
            return (!action_failed).then(|| place(file, at, cwd));
        }
    }
    None
}

#[inline]
#[must_use]
pub fn error_around(stderr: &str, line: usize, cwd: &Path) -> Option<Location> {
    first_error(&entry_around(stderr, line)?, cwd)
}

#[inline]
#[must_use]
pub fn entry_around(stderr: &str, line: usize) -> Option<String> {
    let lines = stderr.lines().collect::<Vec<_>>();
    let (before, after) = lines.split_at_checked(line.checked_add(1)?)?;
    let start = before.iter().rposition(|text| starts_entry(text))?;
    let end = after
        .iter()
        .position(|text| starts_entry(text))
        .unwrap_or(after.len());
    Some(
        [before.get(start..)?, after.get(..end)?]
            .concat()
            .join("\n"),
    )
}

fn starts_entry(line: &str) -> bool {
    let line = strip_ansi(line);
    let line = line.trim_start_matches('\r');
    [ERROR, "WARNING: ", "INFO: ", "DEBUG: "]
        .iter()
        .any(|tag| line.starts_with(tag))
}

fn file_and_line(problem: &str) -> Option<(&str, usize, &str)> {
    let (at, message) = problem.split_once(": ")?;
    let (before, column) = at.rsplit_once(':')?;
    let (file, line) = before.rsplit_once(':')?;
    let _column: usize = column.parse().ok()?;
    Some((file, line.parse().ok()?, message))
}

#[inline]
#[must_use]
pub fn place(file: &str, line: usize, cwd: &Path) -> Location {
    let path = Path::new(file);
    let real = cwd.canonicalize().map(|real| without_verbatim(&real));
    let root = real
        .as_deref()
        .ok()
        .filter(|real| path.starts_with(real))
        .unwrap_or(cwd);
    Location::within(root, path).with_line((line > 0).then_some(line))
}

#[inline]
#[must_use]
pub fn toplevel_call(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix("\tFile \"")?
        .strip_suffix(", in <toplevel>")?
        .split_once("\", line ")
}
