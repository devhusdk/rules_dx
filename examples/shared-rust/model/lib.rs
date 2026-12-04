//! Task board model shared by the CLI, web and FFI front ends.

extern crate alloc;

use alloc::fmt;
use core::error::Error;

/// Most tasks a board may hold.
pub const MAX_TASKS: usize = 64;
/// Longest accepted task title in characters.
pub const MAX_TITLE_LEN: usize = 80;

/// Why a board text failed to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseError {
    /// The line names an invalid asset.
    BadAsset(usize),
    /// The line has no `[ ]` or `[x]` marker.
    MissingMarker(usize),
    /// The line holds an invalid title.
    Title(usize, TitleError),
    /// The board exceeds [`MAX_TASKS`].
    TooManyTasks,
}

/// Why a title was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TitleError {
    /// The title is blank.
    Empty,
    /// The title contains a reserved character.
    Reserved,
    /// The title exceeds [`MAX_TITLE_LEN`].
    TooLong,
}

/// One board entry.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Task {
    /// Optional attached asset file name.
    pub asset: Option<String>,
    /// Whether the task is finished.
    pub done: bool,
    /// Board-unique identifier.
    pub id: u32,
    /// Display title.
    pub title: String,
}

impl Task {
    /// Renders the task as one board line without its id.
    #[inline]
    #[must_use]
    pub fn line(&self) -> String {
        let mark = if self.done { 'x' } else { ' ' };
        self.asset.as_ref().map_or_else(
            || format!("[{mark}] {}", self.title),
            |asset| format!("[{mark}] {} @{asset}", self.title),
        )
    }

    /// Builds an open task from a raw title.
    ///
    /// # Errors
    ///
    /// Returns the [`TitleError`] when the title is blank, too long or reserved.
    #[inline]
    pub fn new(id: u32, title: &str) -> Result<Self, TitleError> {
        Ok(Self {
            asset: None,
            done: false,
            id,
            title: check_title(title)?,
        })
    }
}

impl fmt::Display for Task {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.done { 'x' } else { ' ' };
        write!(f, "[{mark}] {} {}", self.id, self.title)?;
        if let Some(asset) = self.asset.as_deref() {
            write!(f, " @{asset}")?;
        }
        Ok(())
    }
}

impl TitleError {
    /// Stable machine-readable error kind.
    #[inline]
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Empty => "empty_title",
            Self::Reserved => "reserved_character",
            Self::TooLong => "title_too_long",
        }
    }
}

impl ParseError {
    /// Stable machine-readable error kind.
    #[inline]
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::BadAsset(_) => "bad_asset",
            Self::MissingMarker(_) => "missing_marker",
            Self::Title(_, error) => error.kind(),
            Self::TooManyTasks => "too_many_tasks",
        }
    }
}

impl fmt::Display for ParseError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BadAsset(line) => write!(f, "line {line} names an invalid asset"),
            Self::MissingMarker(line) => {
                write!(f, "line {line} does not start with [ ] or [x]")
            }
            Self::Title(line, error) => write!(f, "line {line}: {}", error.kind()),
            Self::TooManyTasks => write!(f, "board holds more than {MAX_TASKS} tasks"),
        }
    }
}

impl Error for ParseError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        None
    }
}

/// Trims a title and validates it.
///
/// # Errors
///
/// Returns the [`TitleError`] when the title is blank, too long or reserved.
#[inline]
pub fn check_title(title: &str) -> Result<String, TitleError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(TitleError::Empty);
    }
    if trimmed.chars().count() > MAX_TITLE_LEN {
        return Err(TitleError::TooLong);
    }
    if trimmed.contains(['@', '\n', '\r']) {
        return Err(TitleError::Reserved);
    }
    Ok(trimmed.to_owned())
}

/// Reports whether an asset name is a flat, safe file name.
#[inline]
#[must_use]
pub fn check_asset(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// Parses board text into tasks numbered from one.
///
/// # Errors
///
/// Returns the [`ParseError`] of the first malformed line or an overfull board.
#[inline]
pub fn parse_board(text: &str) -> Result<Vec<Task>, ParseError> {
    let mut tasks = Vec::new();
    let mut id: u32 = 0;
    for (index, raw) in text.lines().enumerate() {
        let line = index.saturating_add(1);
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (done, rest) = if let Some(rest) = trimmed.strip_prefix("[ ]") {
            (false, rest)
        } else if let Some(rest) = trimmed.strip_prefix("[x]") {
            (true, rest)
        } else {
            return Err(ParseError::MissingMarker(line));
        };
        let (title, asset) = match rest.split_once('@') {
            Some((title, raw_asset)) => {
                let name = raw_asset.trim();
                if !check_asset(name) {
                    return Err(ParseError::BadAsset(line));
                }
                (title, Some(name.to_owned()))
            }
            None => (rest, None),
        };
        if tasks.len() == MAX_TASKS {
            return Err(ParseError::TooManyTasks);
        }
        id = id.checked_add(1).ok_or(ParseError::TooManyTasks)?;
        let mut task = Task::new(id, title).map_err(|error| ParseError::Title(line, error))?;
        task.done = done;
        task.asset = asset;
        tasks.push(task);
    }
    Ok(tasks)
}

/// Renders tasks as board text, one line each.
#[inline]
#[must_use]
pub fn format_board(tasks: &[Task]) -> String {
    let mut text = String::new();
    for task in tasks {
        text.push_str(&task.line());
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = "# release\n[x] Pin toolchains\n\n[ ] Draft notes @notes.txt\n";

    #[test]
    fn parses_markers_assets_and_ids() {
        let tasks = parse_board(BOARD).expect("board parses");
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].to_string(), "[x] 1 Pin toolchains");
        assert_eq!(tasks[1].to_string(), "[ ] 2 Draft notes @notes.txt");
        assert_eq!(tasks[1].asset.as_deref(), Some("notes.txt"));
    }

    #[test]
    fn format_round_trips() {
        let tasks = parse_board(BOARD).expect("board parses");
        let text = format_board(&tasks);
        assert_eq!(text, "[x] Pin toolchains\n[ ] Draft notes @notes.txt\n");
        assert_eq!(parse_board(&text), Ok(tasks));
    }

    #[test]
    fn rejects_malformed_lines() {
        assert_eq!(
            parse_board("[ ] ok\nnot a task"),
            Err(ParseError::MissingMarker(2))
        );
        assert_eq!(
            parse_board("[ ]   "),
            Err(ParseError::Title(1, TitleError::Empty))
        );
        assert_eq!(
            parse_board("[ ] notes @../secret"),
            Err(ParseError::BadAsset(1))
        );
        let long = format!("[ ] {}", "a".repeat(MAX_TITLE_LEN + 1));
        assert_eq!(
            parse_board(&long),
            Err(ParseError::Title(1, TitleError::TooLong))
        );
        let many = "[ ] task\n".repeat(MAX_TASKS + 1);
        assert_eq!(parse_board(&many), Err(ParseError::TooManyTasks));
    }

    #[test]
    fn titles_reject_reserved_characters() {
        assert_eq!(check_title("a @b"), Err(TitleError::Reserved));
        assert_eq!(check_title("  Ship  "), Ok("Ship".to_owned()));
        assert_eq!(TitleError::Reserved.kind(), "reserved_character");
    }

    #[test]
    fn asset_names_stay_flat() {
        assert!(check_asset("notes.txt"));
        assert!(check_asset("icon_2-x.png"));
        assert!(!check_asset(""));
        assert!(!check_asset(".."));
        assert!(!check_asset("dir/file"));
    }
}
