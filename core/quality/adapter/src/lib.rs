extern crate alloc;

pub mod dart_guard;
pub mod dockerfile_guard;
pub mod make_guard;
pub mod parsers;
pub mod perl_guard;
pub mod severity;
mod severity_gen {
    include!(env!("DX_SEVERITY_GEN"));
}
pub mod suppression_guard;
mod suppression_guard_gen {
    include!(env!("DX_SUPPRESSION_GUARD_GEN"));
}
pub mod zig_guard;

use core::cell::RefCell;
use std::collections::HashMap;

use line_index::LineIndex;
use quality_finding::{
    ColumnEncoding, Finding, FixApplicability, LINE_END, Place, Related, RelatedLocation,
    Suggestion, TextPosition, ToolSeverity,
};
use quality_result::proto::{self, Diagnostic};

pub const PLACEMENT_LIMIT: u64 = u32::MAX as u64 - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlaceError {
    #[error("end position precedes start position")]
    InvertedRange,
    #[error("text of {bytes} bytes is too large to place: the limit is {PLACEMENT_LIMIT} bytes")]
    TextTooLarge { bytes: u64 },
    #[error("position {line}:{column} is outside the checked bytes")]
    UnmappablePosition { line: u64, column: u64 },
}

#[derive(Debug)]
pub struct PlacementText<'a> {
    index: LineIndex,
    text: &'a str,
    columns: RefCell<HashMap<(usize, ColumnEncoding), Columns>>,
}

const CHECKPOINT_BYTES: usize = 256;

#[derive(Debug)]
struct Columns {
    checkpoints: Vec<(u64, usize)>,
    width: u64,
}

impl Columns {
    fn new(body: &str, encoding: ColumnEncoding) -> Self {
        let mut checkpoints = vec![(0, 0)];
        let mut next = CHECKPOINT_BYTES;
        let mut width = 0;
        for (offset, ch) in body.char_indices() {
            if offset >= next {
                checkpoints.push((width, offset));
                next = offset + CHECKPOINT_BYTES;
            }
            width = column_step(width, ch, encoding);
        }
        Self { checkpoints, width }
    }

    fn offset(&self, body: &str, units: u64, encoding: ColumnEncoding) -> Option<usize> {
        let after = self.checkpoints.partition_point(|(seen, _)| *seen <= units);
        let (mut seen, from) = *self.checkpoints.get(after.checked_sub(1)?)?;
        for (offset, ch) in body.get(from..)?.char_indices() {
            if seen == units {
                return Some(from + offset);
            }
            if seen > units {
                return None;
            }
            seen = column_step(seen, ch, encoding);
        }
        (seen == units).then_some(body.len())
    }
}

impl<'a> PlacementText<'a> {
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
        if encoding == ColumnEncoding::ScalarsAcrossLines {
            let offset = self.offset_across_lines(start, column - 1)?;
            return Some((start + offset) as u64);
        }
        let line_text = self.text.get(start..end)?;
        let body = line_text.strip_suffix('\n').unwrap_or(line_text);
        let offset = self.with_columns(start, body, encoding, |columns| {
            columns.offset(body, column - 1, encoding)
        })?;
        Some((start + offset) as u64)
    }

    fn with_columns<T>(
        &self,
        start: usize,
        body: &str,
        encoding: ColumnEncoding,
        read: impl FnOnce(&Columns) -> T,
    ) -> T {
        let mut cache = self.columns.borrow_mut();
        read(
            cache
                .entry((start, encoding))
                .or_insert_with(|| Columns::new(body, encoding)),
        )
    }

    fn offset_across_lines(&self, start: usize, units: u64) -> Option<usize> {
        let encoding = ColumnEncoding::Scalars;
        let mut left = units;
        let mut offset = 0;
        for line in self.text.get(start..)?.split_inclusive('\n') {
            let ended = line.strip_suffix('\n');
            let body = ended.map_or(line, |text| text.strip_suffix('\r').unwrap_or(text));
            let found = self.with_columns(start + offset, body, encoding, |columns| {
                if left <= columns.width {
                    Ok(columns.offset(body, left, encoding))
                } else {
                    Err(columns.width)
                }
            });
            match found {
                Ok(within) => return Some(offset + within?),
                Err(width) => left -= width + 1,
            }
            offset += ended.map(|_| line.len())?;
        }
        (left == 0).then_some(offset)
    }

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

    pub fn new(text: &'a str) -> Result<Self, PlaceError> {
        check_placeable(text.len() as u64)?;
        Ok(PlacementText {
            text,
            index: LineIndex::new(text),
            columns: RefCell::default(),
        })
    }
}

fn check_placeable(bytes: u64) -> Result<(), PlaceError> {
    if bytes > PLACEMENT_LIMIT {
        return Err(PlaceError::TextTooLarge { bytes });
    }
    Ok(())
}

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

fn column_step(seen: u64, ch: char, encoding: ColumnEncoding) -> u64 {
    match encoding {
        ColumnEncoding::Utf8 => seen + ch.len_utf8() as u64,
        ColumnEncoding::Utf16 => seen + ch.len_utf16() as u64,
        ColumnEncoding::ScalarsTabs { width } if ch == '\t' => {
            let w = if width == 0 { 8 } else { u64::from(width) };
            (seen / w + 1) * w
        }
        ColumnEncoding::Scalars
        | ColumnEncoding::ScalarsAcrossLines
        | ColumnEncoding::ScalarsTabs { .. } => seen + 1,
    }
}

#[must_use]
pub fn column_width(body: &str, encoding: ColumnEncoding) -> u64 {
    body.chars()
        .fold(0, |seen, ch| column_step(seen, ch, encoding))
}

#[must_use]
pub fn line_end_to_byte(text: &str, line: u64) -> Option<u64> {
    PlacementText::new(text).ok()?.line_end_to_byte(line)
}

pub fn place_finding(finding: &Finding, path: &str, text: &str) -> Result<Diagnostic, PlaceError> {
    place_finding_with(finding, path, &PlacementText::new(text)?, |_| None)
}

pub fn place_finding_with<'t>(
    finding: &Finding,
    path: &str,
    text: &PlacementText<'_>,
    lookup: impl Fn(&str) -> Option<(String, &'t PlacementText<'t>)>,
) -> Result<Diagnostic, PlaceError> {
    let range = place_range(finding.place(), finding.encoding, text)?;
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
        start_byte: range.map(|(first, _)| first),
        end_byte: range.map(|(_, last)| last),
        fixable: false,
        unfixable_reason: String::new(),
        build_dep: None,
        related,
    })
}

fn place_range(
    place: Place,
    encoding: ColumnEncoding,
    text: &PlacementText<'_>,
) -> Result<Option<(u64, u64)>, PlaceError> {
    let Place::Range { end, start } = place else {
        return Ok(None);
    };
    let first = place_position(start, encoding, text)?;
    let Some(end) = end else {
        return Ok(Some((first, first)));
    };
    let last = place_position(end, encoding, text)?;
    if last >= first {
        Ok(Some((first, last)))
    } else if end.column == LINE_END && end.line == start.line {
        Ok(Some((first, first)))
    } else {
        Err(PlaceError::InvertedRange)
    }
}

fn place_position(
    position: TextPosition,
    encoding: ColumnEncoding,
    text: &PlacementText<'_>,
) -> Result<u64, PlaceError> {
    let TextPosition { column, line } = position;
    let byte = if column == LINE_END {
        text.line_end_to_byte(line)
    } else {
        text.line_col_to_byte(line, column, encoding)
    };
    byte.ok_or(PlaceError::UnmappablePosition { line, column })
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
    if let Ok(range) = place_range(location.place(), encoding, text) {
        placed.path = path;
        placed.start_byte = range.map(|(first, _)| first);
        placed.end_byte = range.map(|(_, last)| last);
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use quality_result::proto::Severity;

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
        let covered = place_finding(&covering, "src/main.rs", CAFE).expect("mappable");
        assert_eq!((covered.start_byte, covered.end_byte), (Some(12), Some(23)));
    }

    #[test]
    fn a_column_across_lines_counts_each_line_break_once() {
        let at = |text, line, column| {
            line_col_to_byte(text, line, column, ColumnEncoding::ScalarsAcrossLines)
        };
        for text in ["the \u{e9}\nend\nx", "the \u{e9}\r\nend\r\nx"] {
            let end = text.find("end").expect("end") as u64;
            assert_eq!(at(text, 1, 5), Some(4));
            assert_eq!(at(text, 1, 6), Some(6));
            assert_eq!(at(text, 1, 7), Some(end));
            assert_eq!(at(text, 1, 10), Some(end + 3));
            assert_eq!(at(text, 2, 5), Some(text.len() as u64 - 1));
            assert_eq!(at(text, 2, 6), Some(text.len() as u64));
            assert_eq!(at(text, 2, 7), None);
        }
        assert_eq!(at("ab\n", 1, 4), Some(3));
        assert_eq!(at("ab\n", 1, 5), None);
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
        let _unused = place_finding(&finding, "a", "ab\n").unwrap_err();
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
    fn place_finding_maps_each_reported_position() {
        const CRLF: &str = "ab\r\ncd\n";
        let at = |line, column| TextPosition { column, line };
        let outside = Err(PlaceError::UnmappablePosition { line: 9, column: 1 });
        for (start, end, want) in [
            (TextPosition::FILE, None, Ok(None)),
            (TextPosition::FILE, Some(at(2, 1)), Ok(None)),
            (at(2, 0), None, Ok(Some((4, 4)))),
            (at(2, 2), Some(at(2, 3)), Ok(Some((5, 6)))),
            (at(2, 2), Some(at(2, 0)), Ok(Some((5, 5)))),
            (at(2, 2), Some(at(2, 1)), Err(PlaceError::InvertedRange)),
            (
                at(2, 2),
                Some(at(1, LINE_END)),
                Err(PlaceError::InvertedRange),
            ),
            (at(2, 2), Some(TextPosition::FILE), Ok(Some((5, 5)))),
            (at(1, 4), Some(at(1, LINE_END)), Ok(Some((3, 3)))),
            (at(9, 1), None, outside),
            (at(1, 1), Some(at(9, 1)), outside),
        ] {
            let finding = Finding {
                tool_id: "taplo".to_owned(),
                rule_id: String::new(),
                message: "expected value".to_owned(),
                severity: ToolSeverity::Error,
                start,
                end,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            };
            let placed = place_finding(&finding, "a.toml", CRLF).map(|placed| {
                assert_eq!(placed.path, "a.toml");
                assert_eq!(placed.start_byte.is_some(), placed.end_byte.is_some());
                placed.start_byte.zip(placed.end_byte)
            });
            assert_eq!(placed, want, "{start:?} to {end:?}");
        }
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
        let mut whole_file = Related::new("note", "whole");
        whole_file.location = Some(RelatedLocation {
            file: "/s/b.rs".to_owned(),
            start: TextPosition::FILE,
            end: None,
        });
        finding.related = vec![
            on_other,
            external,
            off_end,
            Related::new("help", "bare"),
            whole_file,
        ];
        let cafe = PlacementText::new(CAFE).expect("placeable");
        let other = PlacementText::new(other).expect("placeable");
        let placed = place_finding_with(&finding, "a.rs", &cafe, |file| {
            (file == "/s/b.rs").then(|| ("src/b.rs".to_owned(), &other))
        })
        .expect("placed");
        assert_eq!(placed.related.len(), 5);
        assert_eq!(placed.related[0].path, "src/b.rs");
        assert_eq!(
            (placed.related[0].start_byte, placed.related[0].end_byte),
            (Some(5), Some(6))
        );
        for unlocated in &placed.related[1..4] {
            assert_eq!(unlocated.path, "");
            assert_eq!(unlocated.start_byte, None);
        }
        assert_eq!(placed.related[3].role, "help");
        assert_eq!(placed.related[4].path, "src/b.rs");
        assert_eq!(placed.related[4].start_byte, None);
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
    fn every_column_of_a_long_line_places_like_a_line_walk() {
        let body = "ab\t\u{e9}\u{1F600}".repeat(400);
        let text = ["x\n", &body, "\nshort\n"].concat();
        for encoding in [
            ColumnEncoding::Scalars,
            ColumnEncoding::ScalarsAcrossLines,
            ColumnEncoding::ScalarsTabs { width: 4 },
            ColumnEncoding::Utf16,
            ColumnEncoding::Utf8,
        ] {
            let placement = PlacementText::new(&text).expect("placeable");
            let mut column = 1;
            for (offset, ch) in body.char_indices() {
                assert_eq!(
                    placement.line_col_to_byte(2, column, encoding),
                    Some(2 + offset as u64),
                    "{encoding:?} column {column}"
                );
                let next = column_step(column - 1, ch, encoding) + 1;
                for inside in column + 1..next {
                    assert_eq!(placement.line_col_to_byte(2, inside, encoding), None);
                }
                column = next;
            }
            assert_eq!(
                placement.line_col_to_byte(2, column, encoding),
                Some(2 + body.len() as u64),
                "{encoding:?} end"
            );
            let beyond =
                (encoding == ColumnEncoding::ScalarsAcrossLines).then(|| 2 + body.len() as u64 + 1);
            assert_eq!(
                placement.line_col_to_byte(2, column + 1, encoding),
                beyond,
                "{encoding:?} beyond"
            );
        }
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
