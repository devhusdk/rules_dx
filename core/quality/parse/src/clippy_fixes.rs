use crate::Failure;
use crate::delegated::{Upstream, clippy};
use alloc::collections::{BTreeMap, BTreeSet};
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
        let mut by_path: BTreeMap<String, Vec<(AppliedClippy, Suggestion)>> = BTreeMap::new();
        if !pending.is_empty() {
            for found in clippy("clippy", upstream, &pending)? {
                let key = clippy_key(&found);
                by_path.entry(found.file).or_default().extend(
                    found
                        .finding
                        .suggestions
                        .into_iter()
                        .map(|item| (key.clone(), item)),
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
        for found in &mut findings {
            if let Some(spliced) = self.spliced.get(&found.file) {
                spliced.rebase(found);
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

impl Spliced {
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
        quality_adapter::line_col_to_byte(&self.before, position.line, position.column, encoding)
            .and_then(|old| usize::try_from(old).ok())
            .and_then(|old| position_at(&self.after, self.moved_byte(old, edge), encoding))
            .unwrap_or(position)
    }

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

fn position_at(text: &str, byte: usize, encoding: ColumnEncoding) -> Option<TextPosition> {
    let head = text.get(..byte)?;
    let line_start = head.rfind('\n').map_or(0, |newline| newline + 1);
    Some(TextPosition {
        line: head.bytes().filter(|&each| each == b'\n').count() as u64 + 1,
        column: quality_adapter::column_width(head.get(line_start..)?, encoding) + 1,
    })
}

fn splice_suggestions(
    text: &str,
    mut suggestions: Vec<(AppliedClippy, Suggestion)>,
    unsafe_fixes: bool,
) -> (String, BTreeSet<AppliedClippy>, Vec<Splice>) {
    suggestions.sort_by_key(|(_, item)| (item.start, item.end));
    let mut skipped: BTreeSet<AppliedClippy> = BTreeSet::new();
    let mut spliced: BTreeSet<AppliedClippy> = BTreeSet::new();
    let mut edits = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut last: Option<Suggestion> = None;
    for (key, item) in suggestions {
        if !unsafe_fixes && item.applicability != FixApplicability::Safe {
            let _unused = skipped.insert(key);
            continue;
        }
        if last.as_ref() == Some(&item) {
            let _unused = spliced.insert(key);
            continue;
        }
        let (Ok(start), Ok(end)) = (usize::try_from(item.start), usize::try_from(item.end)) else {
            let _unused = skipped.insert(key);
            continue;
        };
        let Ok(replacement) = core::str::from_utf8(&item.replacement) else {
            let _unused = skipped.insert(key);
            continue;
        };
        if start < cursor || text.get(start..end).is_none() {
            let _unused = skipped.insert(key);
            continue;
        }
        out.push_str(text.get(cursor..start).unwrap_or_default());
        out.push_str(replacement);
        edits.push(Splice {
            end,
            replacement: replacement.len(),
            start,
        });
        cursor = end;
        let _unused = spliced.insert(key);
        last = Some(item);
    }
    out.push_str(text.get(cursor..).unwrap_or_default());
    let applied = spliced.difference(&skipped).cloned().collect();
    (out, applied, edits)
}
