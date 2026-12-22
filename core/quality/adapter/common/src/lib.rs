#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod common;

use quality_result::proto::Severity;

pub const LINE_END: u64 = u64::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSeverity {
    Error,
    Info,
    Warning,
}

impl ToolSeverity {
    #[must_use]
    pub fn proto(self) -> i32 {
        match self {
            Self::Warning => Severity::Warning as i32,
            Self::Error => Severity::Error as i32,
            Self::Info => Severity::Info as i32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPosition {
    pub column: u64,
    pub line: u64,
}

impl TextPosition {
    pub const FILE: Self = Self { column: 0, line: 0 };

    #[must_use]
    #[inline]
    pub fn reported<Number: TryInto<u64>>(line: Option<Number>, column: Option<Number>) -> Self {
        fn count<Number: TryInto<u64>>(given: Option<Number>) -> u64 {
            given
                .and_then(|number| number.try_into().ok())
                .unwrap_or_default()
        }
        Self {
            column: count(column),
            line: count(line),
        }
    }

    #[must_use]
    #[inline]
    pub fn shown_in(self, file: &str) -> String {
        match Place::of(self, None) {
            Place::File => file.to_owned(),
            Place::Range { start, .. } => format!("{file}:{}:{}", start.line, start.column),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    File,
    Range {
        end: Option<TextPosition>,
        start: TextPosition,
    },
}

impl Place {
    fn of(start: TextPosition, end: Option<TextPosition>) -> Self {
        let counted = |position: TextPosition| TextPosition {
            column: position.column.max(1),
            line: position.line,
        };
        if start.line == 0 {
            return Self::File;
        }
        let first = counted(start);
        Self::Range {
            end: end
                .filter(|last| last.line > 0 && (last.column > 0 || last.line != first.line))
                .map(counted),
            start: first,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub applicability: FixApplicability,
    pub end: u64,
    pub replacement: Vec<u8>,
    pub start: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixApplicability {
    Safe,
    Unsafe,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedLocation {
    pub end: Option<TextPosition>,
    pub file: String,
    pub start: TextPosition,
}

impl RelatedLocation {
    #[must_use]
    #[inline]
    pub fn place(&self) -> Place {
        Place::of(self.start, self.end)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    pub applicability: String,
    pub location: Option<RelatedLocation>,
    pub message: String,
    pub replacement: Option<String>,
    pub role: String,
}

impl Related {
    #[must_use]
    pub fn new(role: &str, message: &str) -> Self {
        Self {
            role: role.to_owned(),
            message: message.to_owned(),
            location: None,
            replacement: None,
            applicability: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnEncoding {
    Scalars,
    ScalarsTabs { width: u32 },
    Utf16,
    Utf8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub encoding: ColumnEncoding,
    pub end: Option<TextPosition>,
    pub message: String,
    pub related: Vec<Related>,
    pub rule_id: String,
    pub severity: ToolSeverity,
    pub start: TextPosition,
    pub suggestions: Vec<Suggestion>,
    pub tool_id: String,
}

impl Finding {
    #[must_use]
    #[inline]
    pub fn place(&self) -> Place {
        Place::of(self.start, self.end)
    }
}

#[cfg(test)]
mod tests {
    use super::{LINE_END, Place, TextPosition};

    const fn at(line: u64, column: u64) -> TextPosition {
        TextPosition { column, line }
    }

    #[test]
    fn missing_and_negative_numbers_are_no_position() {
        for (line, column, want) in [
            (Some(3i64), Some(7i64), at(3, 7)),
            (Some(3), None, at(3, 0)),
            (Some(3), Some(-1), at(3, 0)),
            (Some(0), Some(0), TextPosition::FILE),
            (Some(-1), Some(4), at(0, 4)),
            (None, None, TextPosition::FILE),
        ] {
            assert_eq!(
                TextPosition::reported(line, column),
                want,
                "{line:?}:{column:?}"
            );
        }
    }

    #[test]
    fn a_position_is_shown_after_its_file_unless_it_is_the_whole_file() {
        for (position, want) in [
            (TextPosition::FILE, "a.x"),
            (at(0, 4), "a.x"),
            (at(3, 0), "a.x:3:1"),
            (at(3, 7), "a.x:3:7"),
        ] {
            assert_eq!(position.shown_in("a.x"), want, "{position:?}");
        }
    }

    #[test]
    fn the_reported_numbers_decide_the_place() {
        let range = |start, end| Place::Range { end, start };
        for (start, end, want) in [
            (TextPosition::FILE, None, Place::File),
            (at(0, 4), Some(at(2, 1)), Place::File),
            (at(3, 0), None, range(at(3, 1), None)),
            (at(3, 7), None, range(at(3, 7), None)),
            (at(3, 7), Some(at(3, 7)), range(at(3, 7), Some(at(3, 7)))),
            (at(3, 7), Some(at(4, 0)), range(at(3, 7), Some(at(4, 1)))),
            (
                at(3, 7),
                Some(at(3, LINE_END)),
                range(at(3, 7), Some(at(3, LINE_END))),
            ),
            (at(3, 7), Some(TextPosition::FILE), range(at(3, 7), None)),
            (at(3, 7), Some(at(3, 0)), range(at(3, 7), None)),
            (at(3, 7), Some(at(3, 6)), range(at(3, 7), Some(at(3, 6)))),
            (at(3, 7), Some(at(2, 9)), range(at(3, 7), Some(at(2, 9)))),
        ] {
            assert_eq!(Place::of(start, end), want, "{start:?} to {end:?}");
        }
    }
}
