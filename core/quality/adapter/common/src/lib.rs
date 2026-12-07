//! Findings that quality tool parsers report, and the helpers the parsers share.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

pub mod common;

use quality_result::proto::Severity;

/// Column that stands for the end of a line.
pub const LINE_END: u64 = u64::MAX;

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSeverity {
    /// Error severity.
    Error,
    /// Informational severity.
    Info,
    /// Warning severity.
    Warning,
}

impl ToolSeverity {
    /// Returns the severity as its protobuf value.
    #[must_use]
    pub fn proto(self) -> i32 {
        match self {
            Self::Warning => Severity::Warning as i32,
            Self::Error => Severity::Error as i32,
            Self::Info => Severity::Info as i32,
        }
    }
}

/// A one-based line and column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPosition {
    /// One-based column, or `LINE_END`.
    pub column: u64,
    /// One-based line.
    pub line: u64,
}

/// A text replacement a tool proposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// Whether applying the replacement keeps the program's meaning.
    pub applicability: FixApplicability,
    /// Byte offset where the replaced text ends.
    pub end: u64,
    /// Bytes that replace the text.
    pub replacement: Vec<u8>,
    /// Byte offset where the replaced text starts.
    pub start: u64,
}

/// Whether applying a suggestion keeps the program's meaning. Unsafe ones apply only on request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixApplicability {
    /// Applying the replacement keeps the program's meaning.
    Safe,
    /// Applying the replacement may change the program's meaning.
    Unsafe,
}

/// A place in a file that a finding refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedLocation {
    /// Where the place ends, if it spans more than a point.
    pub end: Option<TextPosition>,
    /// Path of the file.
    pub file: String,
    /// Where the place starts.
    pub start: TextPosition,
}

/// Another place or fix that gives a finding context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// Whether applying the replacement keeps the program's meaning.
    pub applicability: String,
    /// Where the related item is, if it has a location.
    pub location: Option<RelatedLocation>,
    /// Message that explains the related item.
    pub message: String,
    /// Replacement text the related item proposes.
    pub replacement: Option<String>,
    /// What the related item is to the finding.
    pub role: String,
}

impl Related {
    /// Creates a related item with a role and a message and nothing else.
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

/// Units a tool reports columns in. Deliberately has no `Default`: every
/// parser must state the units its tool uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnEncoding {
    /// Columns count Unicode scalars.
    Scalars,
    /// Unicode scalars with tabs expanded to the next multiple of `width`.
    /// A width of 0 counts as 8.
    ScalarsTabs {
        /// Tab stop width in columns; 0 counts as 8.
        width: u32,
    },
    /// Columns count UTF-16 code units.
    Utf16,
    /// Columns count UTF-8 bytes.
    Utf8,
}

/// One problem a tool reports in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Units the tool counts columns in.
    pub encoding: ColumnEncoding,
    /// Where the finding ends, if it spans more than a point.
    pub end: Option<TextPosition>,
    /// What is wrong, in one sentence.
    pub message: String,
    /// Other places that give the finding context.
    pub related: Vec<Related>,
    /// Id of the rule that reported it.
    pub rule_id: String,
    /// How serious the finding is.
    pub severity: ToolSeverity,
    /// Where the finding starts.
    pub start: TextPosition,
    /// Fixes the tool proposes.
    pub suggestions: Vec<Suggestion>,
    /// Id of the tool that reported it.
    pub tool_id: String,
}
