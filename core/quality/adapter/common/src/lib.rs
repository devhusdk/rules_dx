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
