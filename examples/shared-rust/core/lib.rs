//! Crate root.
use core::error::Error;
use core::fmt;
use core::num::ParseIntError;
use shared_tasks_model::{ParseError, Task, TitleError, format_board, parse_board};

/// Core version.
pub const CORE_VERSION: &str = "2.0.0";

/// Command error.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommandError {
    /// Already done.
    AlreadyDone(u32),
    /// Bad asset.
    BadAsset(String),
    /// Bad id.
    BadId(String, ParseIntError),
    /// Empty.
    Empty,
    /// Full.
    Full,
    /// Str.
    MissingArgument(&'static str),
    /// No such task.
    NoSuchTask(u32),
    /// Not done.
    NotDone(u32),
    /// Title.
    Title(TitleError),
    /// Unknown.
    Unknown(String),
}

impl CommandError {
    /// Kind.
    #[inline]
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match *self {
            Self::Empty => "empty_command",
            Self::Unknown(_) => "unknown_command",
            Self::MissingArgument(_) => "missing_argument",
            Self::BadId(..) => "bad_id",
            Self::NoSuchTask(_) => "no_such_task",
            Self::AlreadyDone(_) => "already_done",
            Self::NotDone(_) => "not_done",
            Self::Title(ref error) => error.kind(),
            Self::BadAsset(_) => "bad_asset",
            Self::Full => "board_full",
        }
    }
}

impl fmt::Display for CommandError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Empty => write!(f, "command is empty"),
            Self::Unknown(ref verb) => write!(f, "unknown command {verb:?}"),
            Self::MissingArgument(what) => write!(f, "missing {what}"),
            Self::BadId(ref raw, ref error) => write!(f, "{raw:?} is not a task id: {error}"),
            Self::NoSuchTask(id) => write!(f, "no task {id}"),
            Self::AlreadyDone(id) => write!(f, "task {id} is already done"),
            Self::NotDone(id) => write!(f, "task {id} is not done"),
            Self::Title(ref error) => write!(f, "invalid title: {}", error.kind()),
            Self::BadAsset(ref name) => write!(f, "{name:?} is not a flat asset name"),
            Self::Full => {
                write!(f, "board holds {} tasks", shared_tasks_model::MAX_TASKS)
            }
        }
    }
}

impl Error for CommandError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }
}

/// Event.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// Added.
    Added(u32),
    /// Attached.
    Attached(u32, String),
    /// Done.
    Done(u32),
    /// Removed.
    Removed(u32),
    /// Reopened.
    Reopened(u32),
}

impl fmt::Display for Event {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Added(id) => write!(f, "added {id}"),
            Self::Done(id) => write!(f, "done {id}"),
            Self::Reopened(id) => write!(f, "reopened {id}"),
            Self::Attached(id, ref asset) => write!(f, "attached {asset} to {id}"),
            Self::Removed(id) => write!(f, "removed {id}"),
        }
    }
}

/// Summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Summary {
    /// Assets.
    pub assets: usize,
    /// Done.
    pub done: usize,
    /// Total.
    pub total: usize,
}

impl fmt::Display for Summary {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "tasks={} done={} open={} assets={}",
            self.total,
            self.done,
            self.total.saturating_sub(self.done),
            self.assets
        )
    }
}

/// Board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Board {
    next_id: u32,
    tasks: Vec<Task>,
}

impl Board {
    fn add(&mut self, title: &str) -> Result<Event, CommandError> {
        if self.tasks.len() >= shared_tasks_model::MAX_TASKS {
            return Err(CommandError::Full);
        }
        let task = Task::new(self.next_id, title).map_err(CommandError::Title)?;
        let id = task.id;
        self.tasks.push(task);
        self.next_id = self.next_id.saturating_add(1);
        Ok(Event::Added(id))
    }

    /// Apply.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn apply(&mut self, command: &str) -> Result<Event, CommandError> {
        let trimmed = command.trim();
        let (verb, rest) = trimmed
            .split_once(char::is_whitespace)
            .map_or((trimmed, ""), |(verb, rest)| (verb, rest.trim()));
        match verb {
            "" => Err(CommandError::Empty),
            "add" => self.add(rest),
            "done" => {
                let task = self.find(rest)?;
                if task.done {
                    return Err(CommandError::AlreadyDone(task.id));
                }
                task.done = true;
                Ok(Event::Done(task.id))
            }
            "reopen" => {
                let task = self.find(rest)?;
                if !task.done {
                    return Err(CommandError::NotDone(task.id));
                }
                task.done = false;
                Ok(Event::Reopened(task.id))
            }
            "attach" => {
                let (id, asset) = rest
                    .split_once(char::is_whitespace)
                    .ok_or(CommandError::MissingArgument("asset name"))?;
                let name = asset.trim();
                if !shared_tasks_model::check_asset(name) {
                    return Err(CommandError::BadAsset(name.to_owned()));
                }
                let task = self.find(id)?;
                task.asset = Some(name.to_owned());
                Ok(Event::Attached(task.id, name.to_owned()))
            }
            "remove" => {
                let id = parse_id(rest)?;
                let index = self
                    .tasks
                    .iter()
                    .position(|task| task.id == id)
                    .ok_or(CommandError::NoSuchTask(id))?;
                drop(self.tasks.remove(index));
                Ok(Event::Removed(id))
            }
            other => Err(CommandError::Unknown(other.to_owned())),
        }
    }

    fn find(&mut self, raw: &str) -> Result<&mut Task, CommandError> {
        let id = parse_id(raw)?;
        self.tasks
            .iter_mut()
            .find(|task| task.id == id)
            .ok_or(CommandError::NoSuchTask(id))
    }
    /// Load.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn load(text: &str) -> Result<Self, ParseError> {
        let tasks = parse_board(text)?;
        let next_id = tasks
            .iter()
            .map(|task| task.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        Ok(Self { next_id, tasks })
    }

    /// Render.
    #[inline]
    #[must_use]
    pub fn render(&self) -> Vec<String> {
        self.tasks.iter().map(Task::to_string).collect()
    }

    /// Save.
    #[inline]
    #[must_use]
    pub fn save(&self) -> String {
        format_board(&self.tasks)
    }

    /// Summary.
    #[inline]
    #[must_use]
    pub fn summary(&self) -> Summary {
        Summary {
            total: self.tasks.len(),
            done: self.tasks.iter().filter(|task| task.done).count(),
            assets: self
                .tasks
                .iter()
                .filter(|task| task.asset.is_some())
                .count(),
        }
    }

    /// Tasks.
    #[inline]
    #[must_use]
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }
}

fn parse_id(raw: &str) -> Result<u32, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CommandError::MissingArgument("task id"));
    }
    trimmed
        .parse()
        .map_err(|error| CommandError::BadId(trimmed.to_owned(), error))
}

/// Asset digest.
#[inline]
#[must_use]
pub fn asset_digest(bytes: &[u8]) -> String {
    format!("adler32:{:08x}", adler2::adler32_slice(bytes))
}

/// Asset report.
#[inline]
#[must_use]
pub fn asset_report(name: &str, bytes: &[u8]) -> String {
    format!("asset {name} bytes={} {}", bytes.len(), asset_digest(bytes))
}

/// Reply.
#[inline]
pub fn reply(board: &mut Board, command: &str) -> String {
    match board.apply(command) {
        Ok(event) => format!("ok:{event}"),
        Err(error) => format!("err:{}", error.kind()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = "[x] Pin toolchains\n[ ] Draft notes @notes.txt\n[ ] Record evidence\n";

    fn board() -> Board {
        Board::load(BOARD).expect("seed board loads")
    }

    #[test]
    fn summary_counts_state() {
        assert_eq!(
            board().summary().to_string(),
            "tasks=3 done=1 open=2 assets=1"
        );
    }

    #[test]
    fn commands_change_the_board() {
        let mut board = board();
        assert_eq!(board.apply("add Ship release"), Ok(Event::Added(4)));
        assert_eq!(board.apply("done 2"), Ok(Event::Done(2)));
        assert_eq!(
            board.apply("attach 4 build-log.txt"),
            Ok(Event::Attached(4, "build-log.txt".to_owned()))
        );
        assert_eq!(board.apply("reopen 1"), Ok(Event::Reopened(1)));
        assert_eq!(board.apply("remove 3"), Ok(Event::Removed(3)));
        assert_eq!(
            board.render(),
            vec![
                "[ ] 1 Pin toolchains",
                "[x] 2 Draft notes @notes.txt",
                "[ ] 4 Ship release @build-log.txt",
            ]
        );
        assert_eq!(
            board.summary().to_string(),
            "tasks=3 done=1 open=2 assets=2"
        );
    }

    #[test]
    fn ids_stay_unique_after_removal() {
        let mut board = board();
        assert_eq!(board.apply("remove 3"), Ok(Event::Removed(3)));
        assert_eq!(board.apply("add Again"), Ok(Event::Added(4)));
    }

    #[test]
    fn invalid_commands_report_kinds() {
        let mut board = board();
        let kinds: Vec<&str> = [
            "",
            "launch 1",
            "done",
            "done one",
            "done 9",
            "done 1",
            "reopen 2",
            "add   ",
            "add a @b",
            "attach 2",
            "attach 2 ../x",
        ]
        .iter()
        .map(|command| board.apply(command).expect_err("command is invalid").kind())
        .collect();
        assert_eq!(
            kinds,
            vec![
                "empty_command",
                "unknown_command",
                "missing_argument",
                "bad_id",
                "no_such_task",
                "already_done",
                "not_done",
                "empty_title",
                "reserved_character",
                "missing_argument",
                "bad_asset",
            ]
        );
        assert_eq!(
            board,
            self::board(),
            "failed commands leave the board alone"
        );
    }

    #[test]
    fn full_board_rejects_new_tasks() {
        let mut board = Board::load(&"[ ] task\n".repeat(shared_tasks_model::MAX_TASKS))
            .expect("full board loads");
        assert_eq!(board.apply("add one more"), Err(CommandError::Full));
    }

    #[test]
    fn save_round_trips() {
        let mut board = board();
        assert_eq!(board.apply("done 3"), Ok(Event::Done(3)));
        let reloaded = Board::load(&board.save()).expect("saved board loads");
        assert_eq!(reloaded.render(), board.render());
    }

    #[test]
    fn digest_uses_the_pinned_adler32() {
        assert_eq!(asset_digest(b""), "adler32:00000001");
        assert_eq!(asset_digest(b"Wikipedia"), "adler32:11e60398");
        assert_eq!(
            asset_report("a.txt", b"Wikipedia"),
            "asset a.txt bytes=9 adler32:11e60398"
        );
    }

    #[test]
    fn reply_formats_events_and_errors() {
        let mut board = board();
        assert_eq!(reply(&mut board, "add Ship"), "ok:added 4");
        assert_eq!(reply(&mut board, "done 7"), "err:no_such_task");
    }
}
