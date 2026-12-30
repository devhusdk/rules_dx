use crate::Failure;
use crate::delegated::{Upstream, clippy};
use alloc::collections::{BTreeMap, BTreeSet};
use quality_adapter::PlacementText;
use quality_finding::common::FileFinding;
use quality_finding::{ColumnEncoding, FixApplicability, Suggestion, TextPosition};

type AppliedClippy = (String, String, u64, u64);

#[derive(Debug, Default)]
pub struct ClippyFixes {
    applied: BTreeSet<AppliedClippy>,
    spliced: BTreeMap<String, Spliced>,
    suggested: BTreeSet<String>,
}

#[derive(Debug)]
struct Spliced {
    after: String,
    before: String,
    edits: Vec<Splice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Splice {
    end: usize,
    replacement: usize,
    start: usize,
}

#[derive(Clone, Copy)]
enum Edge {
    End,
    Start,
}

impl ClippyFixes {
    #[inline]
    pub fn apply(
        &mut self,
        upstream: &Upstream<'_>,
        current: &BTreeMap<String, String>,
        targets: &[String],
        unsafe_fixes: bool,
    ) -> Result<BTreeMap<String, String>, Failure> {
        let pending: Vec<&str> = targets
            .iter()
            .filter(|path| !self.suggested.contains(*path))
            .map(String::as_str)
            .collect();
        let mut by_path: BTreeMap<String, Vec<(AppliedClippy, Vec<Suggestion>)>> = BTreeMap::new();
        if !pending.is_empty() {
            for found in clippy("clippy", upstream, &pending)? {
                let key = clippy_key(&found);
                by_path.entry(found.file).or_default().extend(
                    found
                        .finding
                        .suggestions
                        .chunk_by(|left, right| left.group == right.group)
                        .map(|group| (key.clone(), group.to_vec())),
                );
            }
        }
        let mut fixed = BTreeMap::new();
        for path in targets {
            let text = current
                .get(path)
                .cloned()
                .ok_or_else(|| Failure::MissingFile { path: path.clone() })?;
            let next = match by_path.remove(path) {
                Some(suggestions) => {
                    let (next, applied, edits) =
                        splice_suggestions(&text, suggestions, unsafe_fixes);
                    self.applied.extend(applied);
                    if !edits.is_empty() {
                        let _unused = self.spliced.insert(
                            path.clone(),
                            Spliced {
                                after: next.clone(),
                                before: text,
                                edits,
                            },
                        );
                    }
                    next
                }
                None => text,
            };
            let _unused_suggested = self.suggested.insert(path.clone());
            let _unused_fixed = fixed.insert(path.clone(), next);
        }
        Ok(fixed)
    }

    pub(crate) fn remaining(&self, mut findings: Vec<FileFinding>) -> Vec<FileFinding> {
        findings.retain(|found| !self.applied.contains(&clippy_key(found)));
        let moves: BTreeMap<&str, Moves<'_>> = self
            .spliced
            .iter()
            .map(|(path, spliced)| (path.as_str(), Moves::new(spliced)))
            .collect();
        for found in &mut findings {
            if let Some(moved) = moves.get(found.file.as_str()) {
                moved.rebase(found);
            }
        }
        findings
    }
}

fn clippy_key(found: &FileFinding) -> AppliedClippy {
    (
        found.file.clone(),
        found.finding.rule_id.clone(),
        found.finding.start.line,
        found.finding.start.column,
    )
}

struct Moves<'a> {
    after_lines: Vec<usize>,
    before: Option<PlacementText<'a>>,
    spliced: &'a Spliced,
}

impl<'a> Moves<'a> {
    fn new(spliced: &'a Spliced) -> Self {
        Self {
            after_lines: line_starts(&spliced.after),
            before: PlacementText::new(&spliced.before).ok(),
            spliced,
        }
    }

    fn rebase(&self, found: &mut FileFinding) {
        let FileFinding { file, finding } = found;
        let encoding = finding.encoding;
        finding.start = self.moved(finding.start, Edge::Start, encoding);
        finding.end = finding.end.map(|end| self.moved(end, Edge::End, encoding));
        let own = dx_path_core::posix_str(file);
        for location in finding
            .related
            .iter_mut()
            .filter_map(|item| item.location.as_mut())
            .filter(|location| dx_path_core::posix_str(&location.file) == own)
        {
            location.start = self.moved(location.start, Edge::Start, encoding);
            location.end = location.end.map(|end| self.moved(end, Edge::End, encoding));
        }
    }

    fn moved(&self, position: TextPosition, edge: Edge, encoding: ColumnEncoding) -> TextPosition {
        self.before
            .as_ref()
            .and_then(|before| before.line_col_to_byte(position.line, position.column, encoding))
            .and_then(|old| usize::try_from(old).ok())
            .and_then(|old| {
                position_at(
                    &self.spliced.after,
                    &self.after_lines,
                    self.spliced.moved_byte(old, edge),
                    encoding,
                )
            })
            .unwrap_or(position)
    }
}

impl Spliced {
    fn moved_byte(&self, old: usize, edge: Edge) -> usize {
        let (mut old_cursor, mut new_cursor) = (0, 0);
        for edit in &self.edits {
            let passed = edit.end < old
                || (edit.end == old && (edit.start < old || matches!(edge, Edge::Start)));
            if passed {
                new_cursor += edit.start - old_cursor + edit.replacement;
                old_cursor = edit.end;
            } else if edit.start < old {
                let new = new_cursor + edit.start - old_cursor;
                return match edge {
                    Edge::Start => new,
                    Edge::End => new + edit.replacement,
                };
            } else {
                break;
            }
        }
        new_cursor + old - old_cursor
    }
}

fn line_starts(text: &str) -> Vec<usize> {
    core::iter::once(0)
        .chain(text.match_indices('\n').map(|(newline, _)| newline + 1))
        .collect()
}

fn position_at(
    text: &str,
    lines: &[usize],
    byte: usize,
    encoding: ColumnEncoding,
) -> Option<TextPosition> {
    let head = text.get(..byte)?;
    let line = lines.partition_point(|&start| start <= byte);
    let line_start = *lines.get(line.checked_sub(1)?)?;
    Some(TextPosition {
        line: line as u64,
        column: quality_adapter::column_width(head.get(line_start..)?, encoding) + 1,
    })
}

fn splice_suggestions(
    text: &str,
    mut groups: Vec<(AppliedClippy, Vec<Suggestion>)>,
    unsafe_fixes: bool,
) -> (String, BTreeSet<AppliedClippy>, Vec<Splice>) {
    for (_, group) in &mut groups {
        group.sort_by_key(|item| (item.start, item.end));
    }
    groups.sort_by_key(|(_, group)| group.first().map(|item| (item.start, item.end)));
    let mut skipped: BTreeSet<AppliedClippy> = BTreeSet::new();
    let mut spliced: BTreeSet<AppliedClippy> = BTreeSet::new();
    let mut accepted: Vec<(Splice, String)> = Vec::new();
    let mut seen: Vec<Vec<(u64, u64, Vec<u8>)>> = Vec::new();
    for (key, group) in groups {
        let shape: Vec<(u64, u64, Vec<u8>)> = group
            .iter()
            .map(|item| (item.start, item.end, item.replacement.clone()))
            .collect();
        let allowed = group
            .iter()
            .all(|item| unsafe_fixes || item.applicability == FixApplicability::Safe);
        if allowed && seen.contains(&shape) {
            let _unused = spliced.insert(key);
            continue;
        }
        let edits = allowed
            .then(|| group_edits(text, &group, &accepted))
            .flatten();
        let Some(edits) = edits else {
            let _unused = skipped.insert(key);
            continue;
        };
        accepted.extend(edits);
        accepted.sort_by_key(|(edit, _)| (edit.start, edit.end));
        seen.push(shape);
        let _unused = spliced.insert(key);
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (edit, replacement) in &accepted {
        out.push_str(text.get(cursor..edit.start).unwrap_or_default());
        out.push_str(replacement);
        cursor = edit.end;
    }
    out.push_str(text.get(cursor..).unwrap_or_default());
    let applied = spliced.difference(&skipped).cloned().collect();
    let edits = accepted.into_iter().map(|(edit, _)| edit).collect();
    (out, applied, edits)
}

fn group_edits(
    text: &str,
    group: &[Suggestion],
    accepted: &[(Splice, String)],
) -> Option<Vec<(Splice, String)>> {
    let mut edits: Vec<(Splice, String)> = Vec::with_capacity(group.len());
    for item in group {
        let start = usize::try_from(item.start).ok()?;
        let end = usize::try_from(item.end).ok()?;
        let replacement = core::str::from_utf8(&item.replacement).ok()?;
        let _span = text.get(start..end)?;
        let overlaps = accepted
            .iter()
            .chain(&edits)
            .any(|(other, _)| start < other.end && other.start < end);
        if overlaps {
            return None;
        }
        edits.push((
            Splice {
                end,
                replacement: replacement.len(),
                start,
            },
            replacement.to_owned(),
        ));
    }
    Some(edits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suggestion(text: &str, part: &str, replacement: &str) -> Suggestion {
        let start = text.find(part).expect("part") as u64;
        Suggestion {
            applicability: FixApplicability::Safe,
            end: start + part.len() as u64,
            group: 0,
            replacement: replacement.as_bytes().to_vec(),
            start,
        }
    }

    fn key(rule: &str) -> AppliedClippy {
        ("a.rs".to_owned(), rule.to_owned(), 1, 1)
    }

    #[test]
    fn a_conflicting_suggestion_is_left_out_whole() {
        let text = "fn f<'a>(self: &'a Self) -> &'a str {}";
        let receiver = vec![suggestion(text, "self: &'a Self", "&'a self")];
        let lifetimes = vec![
            suggestion(text, "<'a>", ""),
            suggestion(text, "'a Self", "Self"),
            suggestion(text, "'a str", "str"),
        ];
        let (fixed, applied, edits) = splice_suggestions(
            text,
            vec![(key("receiver"), receiver), (key("lifetimes"), lifetimes)],
            false,
        );
        assert_eq!(fixed, "fn f(self: &Self) -> &str {}");
        assert_eq!(applied, BTreeSet::from([key("lifetimes")]));
        assert_eq!(edits.len(), 3);
    }
}
