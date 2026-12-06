//! Adapters that turn quality tool output into findings placed in source files.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

/// Preflight for API spec documents.
pub mod api_spec_preflight;
/// Preflight for buf config.
pub mod buf_preflight;
/// Preflight for cfn-lint templates and config.
pub mod cloudformation_preflight;
/// Builds the command line that runs each tool.
pub mod commands;
/// Guard that checks Dockerfiles for unsafe patterns.
pub mod dockerfile_guard;
/// Scratch directories and hermetic process spawns for tool runs.
pub mod exec;
/// Offline stand-in for check-jsonschema.
pub mod json_schema;
/// Preflight for Kubernetes manifests.
pub mod kubernetes_preflight;
/// Resolves a tool to the program that runs it.
pub mod launch;
pub mod parsers;
/// Line and column index of the nodes in YAML, JSON and TOML documents.
pub mod pointer_index;
/// Preflight for regal config.
pub mod regal_preflight;
pub mod severity;
mod severity_gen {
    include!(env!("DX_SEVERITY_GEN"));
}
/// Reads and merges sqlfluff config files.
pub mod sqlfluff_config;
/// Preflight for sqlfluff config and dialects.
pub mod sqlfluff_preflight;
/// Preflight for Terraform module sources.
pub mod terraform_preflight;
/// Guard that checks zig code for dropped errors, panics and unchecked casts.
pub mod zig_guard;

use line_index::LineIndex;
use quality_result::proto::{self, Diagnostic, Severity};

/// Column that stands for the end of a line.
pub const LINE_END: u64 = u64::MAX;

/// Largest text, in bytes, whose positions can be placed.
pub const PLACEMENT_LIMIT: u64 = u32::MAX as u64 - 1;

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

/// Why a finding cannot be placed in the file text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlaceError {
    /// The end precedes the start.
    #[error("end position precedes start position")]
    InvertedRange,
    /// The text is longer than the placement limit.
    #[error("text of {bytes} bytes is too large to place: the limit is {PLACEMENT_LIMIT} bytes")]
    TextTooLarge {
        /// Size of the text in bytes.
        bytes: u64,
    },
    /// The line and column are not inside the checked bytes.
    #[error("position {line}:{column} is outside the checked bytes")]
    UnmappablePosition {
        /// One-based line that was requested.
        line: u64,
        /// One-based column that was requested.
        column: u64,
    },
}

/// Text with its line index built once, for placing many positions.
pub struct PlacementText<'a> {
    index: LineIndex,
    text: &'a str,
}

impl<'a> PlacementText<'a> {
    /// Returns the byte offset of a one-based line and column, or `None` when it is outside the text.
    #[must_use]
    pub fn line_col_to_byte(
        &self,
        line: u64,
        column: u64,
        encoding: ColumnEncoding,
    ) -> Option<u64> {
        if line == 0 || column == 0 {
            return None;
        }
        let (start, end) = self.line_range(line)?;
        let line_text = self.text.get(start..end)?;
        let body = line_text.strip_suffix('\n').unwrap_or(line_text);
        Some((start + column_to_offset(body, column - 1, encoding)?) as u64)
    }

    /// Returns the byte offset of the end of `line`, or `None` when the line does not exist.
    #[must_use]
    pub fn line_end_to_byte(&self, line: u64) -> Option<u64> {
        if line == 1 && self.text.is_empty() {
            return Some(0);
        }
        let (start, end) = self.line_range(line)?;
        if start == self.text.len() {
            return None;
        }
        let body = self.text.get(start..end)?;
        let body = body.strip_suffix('\n').unwrap_or(body);
        let body = body.strip_suffix('\r').unwrap_or(body);
        Some((start + body.len()) as u64)
    }

    fn line_range(&self, line: u64) -> Option<(usize, usize)> {
        let range = self.index.line(u32::try_from(line.checked_sub(1)?).ok()?)?;
        Some((
            u32::from(range.start()) as usize,
            u32::from(range.end()) as usize,
        ))
    }

    /// # Errors
    ///
    /// Returns [`PlaceError`] when the diagnostic cannot be placed.
    pub fn new(text: &'a str) -> Result<Self, PlaceError> {
        check_placeable(text.len() as u64)?;
        Ok(PlacementText {
            text,
            index: LineIndex::new(text),
        })
    }
}

fn check_placeable(bytes: u64) -> Result<(), PlaceError> {
    if bytes > PLACEMENT_LIMIT {
        return Err(PlaceError::TextTooLarge { bytes });
    }
    Ok(())
}

/// Returns the byte offset of a one-based line and column in `text`, or `None` when it is outside the text.
#[must_use]
pub fn line_col_to_byte(
    text: &str,
    line: u64,
    column: u64,
    encoding: ColumnEncoding,
) -> Option<u64> {
    PlacementText::new(text)
        .ok()?
        .line_col_to_byte(line, column, encoding)
}

/// Column units occupied after `ch`, given `seen` units before it.
fn column_step(seen: u64, ch: char, encoding: ColumnEncoding) -> u64 {
    match encoding {
        ColumnEncoding::Utf8 => seen + ch.len_utf8() as u64,
        ColumnEncoding::Utf16 => seen + ch.len_utf16() as u64,
        ColumnEncoding::ScalarsTabs { width } if ch == '\t' => {
            let w = if width == 0 { 8 } else { u64::from(width) };
            (seen / w + 1) * w
        }
        ColumnEncoding::Scalars | ColumnEncoding::ScalarsTabs { .. } => seen + 1,
    }
}

/// Width of `body` in `encoding` units, so `width + 1` is the column just
/// past its last character.
#[must_use]
pub fn column_width(body: &str, encoding: ColumnEncoding) -> u64 {
    body.chars()
        .fold(0, |seen, ch| column_step(seen, ch, encoding))
}

fn column_to_offset(body: &str, units: u64, encoding: ColumnEncoding) -> Option<usize> {
    let mut seen = 0u64;
    for (offset, ch) in body.char_indices() {
        if seen == units {
            return Some(offset);
        }
        if seen > units {
            return None;
        }
        seen = column_step(seen, ch, encoding);
    }
    (seen == units).then_some(body.len())
}

/// Returns the byte offset of the end of `line` in `text`, or `None` when the line does not exist.
#[must_use]
pub fn line_end_to_byte(text: &str, line: u64) -> Option<u64> {
    PlacementText::new(text).ok()?.line_end_to_byte(line)
}

/// # Errors
///
/// Returns [`PlaceError`] when the diagnostic cannot be placed.
pub fn place_finding(finding: &Finding, path: &str, text: &str) -> Result<Diagnostic, PlaceError> {
    place_finding_with(finding, path, &PlacementText::new(text)?, |_| None)
}

/// # Errors
///
/// Returns [`PlaceError`] when the diagnostic cannot be placed.
pub fn place_finding_with<'t>(
    finding: &Finding,
    path: &str,
    text: &PlacementText<'_>,
    lookup: impl Fn(&str) -> Option<(String, &'t PlacementText<'t>)>,
) -> Result<Diagnostic, PlaceError> {
    let start = text
        .line_col_to_byte(finding.start.line, finding.start.column, finding.encoding)
        .ok_or(PlaceError::UnmappablePosition {
            line: finding.start.line,
            column: finding.start.column,
        })?;
    let end = match finding.end {
        Some(position) => {
            let byte = if position.column == LINE_END {
                text.line_end_to_byte(position.line)
            } else {
                text.line_col_to_byte(position.line, position.column, finding.encoding)
            };
            byte.ok_or(PlaceError::UnmappablePosition {
                line: position.line,
                column: position.column,
            })?
        }
        None => start,
    };
    if end < start {
        return Err(PlaceError::InvertedRange);
    }
    let related = finding
        .related
        .iter()
        .map(|item| place_related(item, finding.encoding, &lookup))
        .collect();
    Ok(Diagnostic {
        severity: severity::resolve(
            severity_gen::TOOL_SEVERITIES,
            &finding.tool_id,
            &finding.rule_id,
            finding.severity,
        )
        .proto(),
        message: finding.message.clone(),
        tool_id: finding.tool_id.clone(),
        rule_id: finding.rule_id.clone(),
        path: path.to_owned(),
        start_byte: Some(start),
        end_byte: Some(end),
        fixable: false,
        unfixable_reason: String::new(),
        build_dep: None,
        related,
    })
}

fn place_related<'t>(
    item: &Related,
    encoding: ColumnEncoding,
    lookup: &impl Fn(&str) -> Option<(String, &'t PlacementText<'t>)>,
) -> proto::Related {
    let mut placed = proto::Related {
        role: item.role.clone(),
        message: item.message.clone(),
        path: String::new(),
        start_byte: None,
        end_byte: None,
        replacement: item.replacement.clone(),
        applicability: item.applicability.clone(),
    };
    let Some(ref location) = item.location else {
        return placed;
    };
    let Some((path, text)) = lookup(&location.file) else {
        return placed;
    };
    let start = text.line_col_to_byte(location.start.line, location.start.column, encoding);
    let end = match location.end {
        Some(position) if position.column == LINE_END => text.line_end_to_byte(position.line),
        Some(position) => text.line_col_to_byte(position.line, position.column, encoding),
        None => start,
    };
    if let (Some(start), Some(end)) = (start, end)
        && start <= end
    {
        placed.path = path;
        placed.start_byte = Some(start);
        placed.end_byte = Some(end);
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAFE: &str = "fn main() {\n    let caf\u{e9} = 1;\n}\n";

    #[test]
    fn line_col_covers_ascii_positions() {
        assert_eq!(
            line_col_to_byte("ab\ncd\n", 1, 1, ColumnEncoding::Scalars),
            Some(0)
        );
        assert_eq!(
            line_col_to_byte("ab\ncd\n", 1, 3, ColumnEncoding::Scalars),
            Some(2)
        );
        assert_eq!(
            line_col_to_byte("ab\ncd\n", 2, 1, ColumnEncoding::Scalars),
            Some(3)
        );
        assert_eq!(
            line_col_to_byte("ab\ncd\n", 2, 3, ColumnEncoding::Scalars),
            Some(5)
        );
    }

    #[test]
    fn line_col_counts_characters_not_bytes() {
        assert_eq!(
            line_col_to_byte(CAFE, 2, 9, ColumnEncoding::Scalars),
            Some(20)
        );
        assert_eq!(
            line_col_to_byte(CAFE, 2, 12, ColumnEncoding::Scalars),
            Some(23)
        );
    }

    #[test]
    fn line_col_rejects_zero_and_out_of_range() {
        assert_eq!(line_col_to_byte(CAFE, 0, 1, ColumnEncoding::Scalars), None);
        assert_eq!(line_col_to_byte(CAFE, 1, 0, ColumnEncoding::Scalars), None);
        assert_eq!(line_col_to_byte(CAFE, 5, 1, ColumnEncoding::Scalars), None);
        assert_eq!(line_col_to_byte(CAFE, 2, 99, ColumnEncoding::Scalars), None);
        assert_eq!(line_col_to_byte(CAFE, 4, 2, ColumnEncoding::Scalars), None);
    }

    #[test]
    fn line_col_covers_empty_trailing_crlf_and_astral() {
        assert_eq!(line_col_to_byte("", 1, 1, ColumnEncoding::Scalars), Some(0));
        assert_eq!(line_col_to_byte("", 1, 2, ColumnEncoding::Scalars), None);
        assert_eq!(line_col_to_byte("", 2, 1, ColumnEncoding::Scalars), None);
        assert_eq!(
            line_col_to_byte("ab\n", 1, 1, ColumnEncoding::Scalars),
            Some(0)
        );
        assert_eq!(
            line_col_to_byte("ab\n", 1, 3, ColumnEncoding::Scalars),
            Some(2)
        );
        assert_eq!(
            line_col_to_byte("ab\n", 1, 4, ColumnEncoding::Scalars),
            None
        );
        assert_eq!(
            line_col_to_byte("ab\n", 2, 1, ColumnEncoding::Scalars),
            Some(3)
        );
        assert_eq!(
            line_col_to_byte("ab\n", 2, 2, ColumnEncoding::Scalars),
            None
        );
        assert_eq!(
            line_col_to_byte(CAFE, 4, 1, ColumnEncoding::Scalars),
            Some(CAFE.len() as u64)
        );
        let crlf = "a\r\nb";
        assert_eq!(
            line_col_to_byte(crlf, 1, 1, ColumnEncoding::Scalars),
            Some(0)
        );
        assert_eq!(
            line_col_to_byte(crlf, 1, 2, ColumnEncoding::Scalars),
            Some(1)
        );
        assert_eq!(
            line_col_to_byte(crlf, 1, 3, ColumnEncoding::Scalars),
            Some(2)
        );
        assert_eq!(line_col_to_byte(crlf, 1, 4, ColumnEncoding::Scalars), None);
        assert_eq!(
            line_col_to_byte(crlf, 2, 1, ColumnEncoding::Scalars),
            Some(3)
        );
        assert_eq!(
            line_col_to_byte(crlf, 2, 2, ColumnEncoding::Scalars),
            Some(4)
        );
        let astral = "a\u{1f496}b";
        assert_eq!(
            line_col_to_byte(astral, 1, 1, ColumnEncoding::Scalars),
            Some(0)
        );
        assert_eq!(
            line_col_to_byte(astral, 1, 2, ColumnEncoding::Scalars),
            Some(1)
        );
        assert_eq!(
            line_col_to_byte(astral, 1, 3, ColumnEncoding::Scalars),
            Some(5)
        );
        assert_eq!(
            line_col_to_byte(astral, 1, 4, ColumnEncoding::Scalars),
            Some(6)
        );
        assert_eq!(
            line_col_to_byte(astral, 1, 5, ColumnEncoding::Scalars),
            None
        );
    }

    #[test]
    fn place_finding_builds_point_and_covering_ranges() {
        let point = Finding {
            tool_id: "rustfmt".to_owned(),
            rule_id: String::new(),
            message: "file is not formatted".to_owned(),
            severity: ToolSeverity::Warning,
            start: TextPosition { line: 2, column: 1 },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        };
        let placed = place_finding(&point, "src/main.rs", CAFE).expect("mappable");
        assert_eq!(placed.start_byte, Some(12));
        assert_eq!(placed.end_byte, Some(12));
        assert_eq!(placed.severity, Severity::Warning as i32);
        assert!(!placed.fixable);

        let covering = Finding {
            end: Some(TextPosition {
                line: 2,
                column: 12,
            }),
            ..point
        };
        let placed = place_finding(&covering, "src/main.rs", CAFE).expect("mappable");
        assert_eq!((placed.start_byte, placed.end_byte), (Some(12), Some(23)));
    }

    #[test]
    fn line_end_resolves_from_the_text() {
        assert_eq!(line_end_to_byte("ab\ncd\n", 1), Some(2));
        assert_eq!(line_end_to_byte("ab\ncd\n", 2), Some(5));
        assert_eq!(line_end_to_byte("ab\ncd", 2), Some(5));
        assert_eq!(line_end_to_byte("a\r\nb\r\n", 1), Some(1));
        assert_eq!(line_end_to_byte("a\r\nb\r\n", 2), Some(4));
        assert_eq!(line_end_to_byte("", 1), Some(0));
        assert_eq!(line_end_to_byte("ab\n", 2), None);
        assert_eq!(line_end_to_byte("ab\n", 0), None);
        let finding = Finding {
            tool_id: "t".to_owned(),
            rule_id: String::new(),
            message: "m".to_owned(),
            severity: ToolSeverity::Warning,
            start: TextPosition { line: 1, column: 1 },
            end: Some(TextPosition {
                line: 2,
                column: LINE_END,
            }),
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        };
        let placed = place_finding(&finding, "a", "ab\r\ncd\n").expect("placed");
        assert_eq!((placed.start_byte, placed.end_byte), (Some(0), Some(6)));
        assert!(place_finding(&finding, "a", "ab\n").is_err());
    }

    #[test]
    fn severity_and_error_display_are_stable() {
        assert_eq!(ToolSeverity::Warning.proto(), Severity::Warning as i32);
        assert_eq!(ToolSeverity::Error.proto(), Severity::Error as i32);
        assert_eq!(ToolSeverity::Info.proto(), Severity::Info as i32);
        assert_eq!(
            PlaceError::UnmappablePosition { line: 9, column: 1 }.to_string(),
            "position 9:1 is outside the checked bytes"
        );
        assert_eq!(
            PlaceError::InvertedRange.to_string(),
            "end position precedes start position"
        );
        assert_eq!(
            PlaceError::TextTooLarge {
                bytes: 4_294_967_295
            }
            .to_string(),
            "text of 4294967295 bytes is too large to place: the limit is 4294967294 bytes"
        );
    }

    #[test]
    fn text_past_the_placement_limit_is_rejected() {
        assert_eq!(check_placeable(0), Ok(()));
        assert_eq!(check_placeable(PLACEMENT_LIMIT), Ok(()));
        assert_eq!(
            check_placeable(PLACEMENT_LIMIT + 1),
            Err(PlaceError::TextTooLarge {
                bytes: PLACEMENT_LIMIT + 1
            })
        );
        assert_eq!(
            check_placeable(u64::MAX),
            Err(PlaceError::TextTooLarge { bytes: u64::MAX })
        );
    }

    #[test]
    fn place_finding_rejects_bad_positions() {
        let base = Finding {
            tool_id: "taplo".to_owned(),
            rule_id: String::new(),
            message: "expected value".to_owned(),
            severity: ToolSeverity::Error,
            start: TextPosition { line: 9, column: 1 },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        };
        assert_eq!(
            place_finding(&base, "a.toml", CAFE),
            Err(PlaceError::UnmappablePosition { line: 9, column: 1 })
        );
        let inverted = Finding {
            start: TextPosition { line: 2, column: 5 },
            end: Some(TextPosition { line: 2, column: 3 }),
            ..base.clone()
        };
        assert_eq!(
            place_finding(&inverted, "a.toml", CAFE),
            Err(PlaceError::InvertedRange)
        );
        let bad_end = Finding {
            start: TextPosition { line: 1, column: 1 },
            end: Some(TextPosition { line: 9, column: 1 }),
            ..base
        };
        assert_eq!(
            place_finding(&bad_end, "a.toml", CAFE),
            Err(PlaceError::UnmappablePosition { line: 9, column: 1 })
        );
    }

    #[test]
    fn encodings_map_columns_after_astral_characters() {
        let text = "const s = \"\u{1f600}\"; missing();\n";
        let at = |line, col, enc| line_col_to_byte(text, line, col, enc);
        assert_eq!(at(1, 17, ColumnEncoding::Utf16), Some(18));
        assert_eq!(at(1, 24, ColumnEncoding::Utf16), Some(25));
        assert_eq!(at(1, 27, ColumnEncoding::Utf16), Some(28));
        assert_eq!(at(1, 28, ColumnEncoding::Utf16), None);
        assert_eq!(at(1, 16, ColumnEncoding::Scalars), Some(18));
        assert_eq!(at(1, 23, ColumnEncoding::Scalars), Some(25));
        assert_eq!(at(1, 19, ColumnEncoding::Utf8), Some(18));
        assert_eq!(at(1, 26, ColumnEncoding::Utf8), Some(25));
        assert_eq!(at(1, 15, ColumnEncoding::Utf8), None);
    }

    #[test]
    fn tab_expanded_columns_map_to_bytes() {
        let text = "\t\treturn 42;\n";
        let at = |col, width| line_col_to_byte(text, 1, col, ColumnEncoding::ScalarsTabs { width });
        assert_eq!(at(24, 8), Some(9));
        assert_eq!(at(16, 4), Some(9));
        assert_eq!(at(1, 8), Some(0));
        assert_eq!(at(9, 8), Some(1));
        assert_eq!(at(9, 0), Some(1));
        assert_eq!(at(5, 8), None);
        assert_eq!(at(3, 4), None);
        let astral = "\t\u{1f600}x\n";
        let astral_at =
            |col| line_col_to_byte(astral, 1, col, ColumnEncoding::ScalarsTabs { width: 4 });
        assert_eq!(astral_at(5), Some(1));
        assert_eq!(astral_at(6), Some(5));
        assert_eq!(astral_at(7), Some(6));
        assert_eq!(astral_at(8), None);
    }

    #[test]
    fn invalid_interior_columns_are_rejected() {
        let text = "a\u{1f600}b\r\nc";
        assert_eq!(line_col_to_byte(text, 1, 3, ColumnEncoding::Utf16), None);
        assert_eq!(line_col_to_byte(text, 1, 4, ColumnEncoding::Utf16), Some(5));
        assert_eq!(line_col_to_byte(text, 1, 3, ColumnEncoding::Utf8), None);
        assert_eq!(line_col_to_byte(text, 1, 6, ColumnEncoding::Utf8), Some(5));
        assert_eq!(line_col_to_byte(text, 1, 7, ColumnEncoding::Utf8), Some(6));
        assert_eq!(line_col_to_byte(text, 1, 8, ColumnEncoding::Utf8), Some(7));
        assert_eq!(line_col_to_byte(text, 1, 9, ColumnEncoding::Utf8), None);
        assert_eq!(line_col_to_byte(text, 2, 2, ColumnEncoding::Utf16), Some(9));
        assert_eq!(line_col_to_byte(text, 2, 3, ColumnEncoding::Utf16), None);
    }

    #[test]
    fn related_locations_resolve_against_the_named_file_bytes() {
        let other = "a\r\n\u{e9}x\r\n";
        let mut finding = Finding {
            tool_id: "clippy".to_owned(),
            rule_id: String::new(),
            message: "m".to_owned(),
            severity: ToolSeverity::Warning,
            start: TextPosition { line: 2, column: 1 },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        };
        let mut on_other = Related::new("label", "second");
        on_other.location = Some(RelatedLocation {
            file: "/s/b.rs".to_owned(),
            start: TextPosition { line: 2, column: 2 },
            end: Some(TextPosition { line: 2, column: 3 }),
        });
        let mut external = Related::new("note", "external");
        external.location = Some(RelatedLocation {
            file: "/rustc/lib.rs".to_owned(),
            start: TextPosition { line: 1, column: 1 },
            end: None,
        });
        let mut off_end = Related::new("note", "far");
        off_end.location = Some(RelatedLocation {
            file: "/s/b.rs".to_owned(),
            start: TextPosition { line: 9, column: 1 },
            end: None,
        });
        finding.related = vec![on_other, external, off_end, Related::new("help", "bare")];
        let cafe = PlacementText::new(CAFE).expect("placeable");
        let other = PlacementText::new(other).expect("placeable");
        let placed = place_finding_with(&finding, "a.rs", &cafe, |file| {
            (file == "/s/b.rs").then(|| ("src/b.rs".to_owned(), &other))
        })
        .expect("placed");
        assert_eq!(placed.related.len(), 4);
        assert_eq!(placed.related[0].path, "src/b.rs");
        assert_eq!(
            (placed.related[0].start_byte, placed.related[0].end_byte),
            (Some(5), Some(6))
        );
        for unlocated in &placed.related[1..] {
            assert_eq!(unlocated.path, "");
            assert_eq!(unlocated.start_byte, None);
        }
        assert_eq!(placed.related[3].role, "help");
        let plain = place_finding(&finding, "a.rs", CAFE).expect("placed");
        assert!(plain.related.iter().all(|item| item.path.is_empty()));
    }

    #[test]
    fn column_width_round_trips_for_every_encoding() {
        let body = "a\u{1F600}\u{e9}\tb";
        for (encoding, width) in [
            (ColumnEncoding::Scalars, 5),
            (ColumnEncoding::Utf16, 6),
            (ColumnEncoding::Utf8, 9),
            (ColumnEncoding::ScalarsTabs { width: 4 }, 5),
            (ColumnEncoding::ScalarsTabs { width: 0 }, 9),
        ] {
            assert_eq!(column_width(body, encoding), width, "{encoding:?}");
            for text in [
                body.to_owned(),
                format!("x\n{body}\n"),
                format!("x\r\n{body}\r\n"),
            ] {
                let line = if text == body { 1 } else { 2 };
                let line_start = if text == body {
                    0
                } else {
                    text.find('\n').unwrap() + 1
                };
                let line_body = text.get(line_start..).unwrap().split('\n').next().unwrap();
                let end = column_width(line_body, encoding) + 1;
                assert_eq!(
                    line_col_to_byte(&text, line, end, encoding),
                    Some((line_start + line_body.len()) as u64),
                    "{encoding:?} {text:?}"
                );
                assert_eq!(line_col_to_byte(&text, line, end + 1, encoding), None);
            }
        }
    }

    #[test]
    fn indexed_text_places_many_findings_like_a_line_walk() {
        let text: String = (0..50_000)
            .map(|n| ["line ", &n.to_string(), " caf\u{e9}\r\n"].concat())
            .collect();
        let starts: Vec<usize> = core::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let placement = PlacementText::new(&text).expect("placeable");
        for n in 0..10_000usize {
            let line = n * 5 + 1;
            let start = starts[line - 1];
            assert_eq!(
                placement.line_col_to_byte(line as u64, 8, ColumnEncoding::Scalars),
                Some(start as u64 + 7)
            );
            assert_eq!(
                placement.line_end_to_byte(line as u64),
                Some(starts[line] as u64 - 2)
            );
        }
        assert_eq!(placement.line_end_to_byte(50_001), None);
    }

    #[test]
    fn indexed_line_end_handles_crlf_and_edges() {
        for (text, ends) in [
            ("", [None, Some(0), None, None, None]),
            ("a\r\nb\r\n", [None, Some(1), Some(4), None, None]),
            ("ab\ncd", [None, Some(2), Some(5), None, None]),
            ("ab\n", [None, Some(2), None, None, None]),
            ("\r\n\r\n", [None, Some(0), Some(2), None, None]),
            ("x\r", [None, Some(1), None, None, None]),
        ] {
            let placement = PlacementText::new(text).expect("placeable");
            for (line, end) in ends.into_iter().enumerate() {
                assert_eq!(
                    placement.line_end_to_byte(line as u64),
                    end,
                    "{text:?} line {line}"
                );
            }
        }
    }
}
