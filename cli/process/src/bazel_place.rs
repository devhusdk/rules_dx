#[cfg(test)]
#[path = "bazel_place_tests.rs"]
mod tests;
use dx_error::Location;
use dx_path::without_verbatim;
use std::path::Path;

const ERROR: &str = "ERROR: ";

#[inline]
#[must_use]
pub fn first_error(stderr: &str, cwd: &Path) -> Option<Location> {
    let mut lines = stderr.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(problem) = without_colour(line).strip_prefix(ERROR) else {
            continue;
        };
        let problem = without_colour(problem);
        if problem.starts_with("Traceback ") {
            if let Some((file, at)) = lines.peek().and_then(|call| toplevel_call(call)) {
                return Some(place(file, at.split_once(',')?.0.parse().ok()?, cwd));
            }
        } else if let Some((file, line, message)) = file_and_line(problem) {
            let action_failed = message.contains(" failed: ");
            return (!action_failed).then(|| place(file, line, cwd));
        }
    }
    None
}

fn file_and_line(problem: &str) -> Option<(&str, usize, &str)> {
    let (at, message) = problem.split_once(": ")?;
    let (before, column) = at.rsplit_once(':')?;
    let (file, line) = before.rsplit_once(':')?;
    let _column: usize = column.parse().ok()?;
    Some((file, line.parse().ok()?, message))
}

fn place(file: &str, line: usize, cwd: &Path) -> Location {
    let path = Path::new(file);
    let real = cwd.canonicalize().map(|real| without_verbatim(&real));
    let root = real
        .as_deref()
        .ok()
        .filter(|real| path.starts_with(real))
        .unwrap_or(cwd);
    Location::within(root, path).with_line(Some(line))
}

#[inline]
#[must_use]
pub fn toplevel_call(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix("\tFile \"")?
        .strip_suffix(", in <toplevel>")?
        .split_once("\", line ")
}

#[inline]
#[must_use]
pub fn without_colour(line: &str) -> &str {
    let mut rest = line.trim_start_matches('\r');
    while let Some(sequence) = rest.strip_prefix("\u{1b}[") {
        let end = sequence
            .find(|ch: char| ('@'..='~').contains(&ch))
            .map_or(sequence.len(), |at| at + 1);
        rest = sequence
            .get(end..)
            .unwrap_or_default()
            .trim_start_matches('\r');
    }
    rest
}
