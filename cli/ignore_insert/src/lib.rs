extern crate alloc;

mod form;
mod go;
mod layout;
mod nested;
mod python;
mod table;

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::ops::{Range, RangeInclusive};
use form::{Existing, gives_reason};
pub use form::{Form, Place, TemplateError, reason_rule, refusing_form};
use layout::Layout;
pub use table::registered_forms;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Syntax {
    Dart,
    Go,
    Php,
    Python,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Span {
    Bytes(Range<usize>),
    Lines(RangeInclusive<usize>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding<'text> {
    pub is_error: bool,
    pub rule: Option<&'text str>,
    pub span: Option<Span>,
    pub tool: &'text str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Edit {
    pub findings: Vec<usize>,
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeftReason {
    AlreadyIgnored,
    NeverAccepted,
    NoForm,
    NoRange,
    NoRule,
    NoSafePlace,
    NotUtf8,
    ReasonRefused,
    UnclearIgnore,
    UnreadableSource,
}

impl LeftReason {
    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AlreadyIgnored => "already_ignored",
            Self::NeverAccepted => "never_accepted",
            Self::NoForm => "no_form",
            Self::NoRange => "no_range",
            Self::NoRule => "no_rule",
            Self::NoSafePlace => "no_safe_place",
            Self::NotUtf8 => "not_utf8",
            Self::ReasonRefused => "reason_refused",
            Self::UnclearIgnore => "unclear_ignore",
            Self::UnreadableSource => "unreadable_source",
        }
    }

    #[inline]
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::AlreadyIgnored => "the line already ignores the rule",
            Self::NeverAccepted => "a syntax or compile error is never accepted",
            Self::NoForm => "dx cannot write an ignore for this tool yet",
            Self::NoRange => "the finding names no place in the file",
            Self::NoRule => "the finding names no rule that an ignore can name",
            Self::NoSafePlace => "the line has no safe place for an ignore",
            Self::NotUtf8 => "the file is not UTF-8",
            Self::ReasonRefused => "the reason is refused",
            Self::UnclearIgnore => "dx cannot extend the ignore on the line",
            Self::UnreadableSource => "dx cannot read the strings and comments of the file",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Left {
    pub finding: usize,
    pub reason: LeftReason,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Insertion {
    pub edits: Vec<Edit>,
    pub left: Vec<Left>,
}

struct Group<'text> {
    form: &'text Form,
    rules: Vec<(usize, &'text str)>,
}

struct Placed<'text> {
    at: usize,
    form: &'text Form,
    order: usize,
    rule: &'text str,
}

struct Source<'text> {
    layout: Layout,
    syntax: Syntax,
    text: &'text str,
}

#[inline]
#[must_use]
pub fn insert(
    syntax: Syntax,
    source: &[u8],
    findings: &[Finding<'_>],
    forms: &[Form],
    reason: &str,
) -> Insertion {
    let source = match read(syntax, source, forms, reason) {
        Ok(source) => source,
        Err(refusal) => {
            let left = (0..findings.len()).map(|finding| Left {
                finding,
                reason: refusal,
            });
            return Insertion {
                edits: Vec::new(),
                left: left.collect(),
            };
        }
    };
    let mut groups: BTreeMap<(usize, usize), Group<'_>> = BTreeMap::new();
    let mut left = Vec::new();
    for (index, finding) in findings.iter().enumerate() {
        match source.place(finding, forms) {
            Ok(Placed {
                at,
                form,
                order,
                rule,
            }) => {
                let group = groups.entry((at, order)).or_insert_with(|| Group {
                    form,
                    rules: Vec::new(),
                });
                group.rules.push((index, rule));
            }
            Err(refusal) => left.push(Left {
                finding: index,
                reason: refusal,
            }),
        }
    }
    let mut edits = Vec::new();
    for (
        (at, _),
        Group {
            form,
            rules: wanted,
        },
    ) in groups
    {
        let comment = match form.place {
            Place::LineAbove => source.ignore_above(at, form),
            Place::LineEnd => source.comment(at),
        };
        let existing = match form.existing(source.text.get(comment.clone()).unwrap_or_default()) {
            Ok(existing) => existing,
            Err(refusal) => {
                left.extend(wanted.iter().map(|&(finding, _)| Left {
                    finding,
                    reason: refusal,
                }));
                continue;
            }
        };
        let (ignored, open): (Vec<_>, Vec<_>) = wanted.into_iter().partition(|(_, rule)| {
            existing
                .as_ref()
                .is_some_and(|existing| existing.rules.contains(rule))
        });
        left.extend(ignored.iter().map(|&(finding, _)| Left {
            finding,
            reason: LeftReason::AlreadyIgnored,
        }));
        if open.is_empty() {
            continue;
        }
        let mut rules: Vec<&str> = open.iter().map(|&(_, rule)| rule).collect();
        rules.sort_unstable();
        if !form.repeats() {
            rules.dedup();
        }
        let rules = form.list(&rules, reason);
        let is_new = existing.is_none();
        let (range, text) = match existing {
            Some(existing) => source.extend(&comment, &existing, form, &rules, reason),
            None => (
                at..at,
                source.written(at, form, &form.write(&rules, reason)),
            ),
        };
        edits.push((
            is_new,
            Edit {
                findings: open.iter().map(|&(finding, _)| finding).collect(),
                range,
                text,
            },
        ));
    }
    edits.sort_by_key(|(is_new, edit)| (edit.range.start, *is_new));
    left.sort_by_key(|left| left.finding);
    Insertion {
        edits: edits.into_iter().map(|(_, edit)| edit).collect(),
        left,
    }
}

fn read<'text>(
    syntax: Syntax,
    source: &'text [u8],
    forms: &[Form],
    reason: &str,
) -> Result<Source<'text>, LeftReason> {
    if refusing_form(reason, forms).is_some() {
        return Err(LeftReason::ReasonRefused);
    }
    let Ok(text) = str::from_utf8(source) else {
        return Err(LeftReason::NotUtf8);
    };
    let layout = match syntax {
        Syntax::Dart => nested::scan_dart(text),
        Syntax::Go => go::scan(text),
        Syntax::Php => nested::scan_php(text),
        Syntax::Python => python::scan(text),
    };
    let layout = layout.ok_or(LeftReason::UnreadableSource)?;
    Ok(Source {
        layout,
        syntax,
        text,
    })
}

impl Source<'_> {
    fn place<'given>(
        &self,
        finding: &Finding<'given>,
        forms: &'given [Form],
    ) -> Result<Placed<'given>, LeftReason> {
        let (order, form) = forms
            .iter()
            .enumerate()
            .find(|(_, form)| form.tool == finding.tool)
            .ok_or(LeftReason::NoForm)?;
        let rule = finding.rule.ok_or(LeftReason::NoRule)?;
        if form.refuses(rule, finding.is_error) {
            return Err(LeftReason::NeverAccepted);
        }
        if !form.takes_rule(rule) {
            return Err(LeftReason::NoRule);
        }
        let start = finding
            .span
            .as_ref()
            .and_then(|span| self.start(span))
            .ok_or(LeftReason::NoRange)?;
        let at = match form.place {
            Place::LineAbove => self.line_start(start),
            Place::LineEnd => self.line_end(start),
        };
        let (order, form) = forms
            .iter()
            .enumerate()
            .find(|(_, first)| first.shares_ignore(form))
            .unwrap_or((order, form));
        Ok(Placed {
            at: at.ok_or(LeftReason::NoSafePlace)?,
            form,
            order,
            rule,
        })
    }

    fn start(&self, span: &Span) -> Option<usize> {
        match span {
            Span::Bytes(range) => self.text.get(range.clone()).map(|_| range.start),
            Span::Lines(lines) => {
                let line = |number: usize| {
                    let index = number.checked_sub(1)?;
                    self.layout.line_starts.get(index).copied()
                };
                let (first, last) = (line(*lines.start())?, line(*lines.end())?);
                (first <= last).then_some(first)
            }
        }
    }

    fn line_end(&self, start: usize) -> Option<usize> {
        let ends = &self.layout.open_ends;
        let next = ends.partition_point(|end| end.end <= start);
        let end = ends.get(next).or_else(|| ends.last())?.start;
        let starts = &self.layout.line_starts;
        let started = starts.partition_point(|&line_start| line_start <= end);
        let line_start = *starts.get(started.checked_sub(1)?)?;
        let line = self.text.get(line_start..end)?;
        let code = line.trim_end_matches([' ', '\t', '\u{c}']);
        let bare = code.trim_start_matches('\u{feff}');
        if bare.is_empty() || (line_start == 0 && bare.starts_with("#!")) {
            return None;
        }
        Some(line_start.saturating_add(code.len()))
    }

    fn line_start(&self, start: usize) -> Option<usize> {
        let line = self.layout.line_of(start)?;
        let at = *self.layout.line_starts.get(line)?;
        let code = self.text.get(at..)?.lines().next()?;
        let is_open = self.layout.starts_open(at) && !code.trim().is_empty();
        let is_code = match self.syntax {
            Syntax::Go => !go::is_cgo_import(code),
            Syntax::Php => at > 0,
            Syntax::Dart | Syntax::Python => !code.starts_with("#!"),
        };
        (is_open && !code.starts_with('\u{feff}') && is_code).then_some(at)
    }

    fn comment_above(&self, at: usize) -> Option<(usize, Range<usize>)> {
        let above = self.layout.line_of(at)?.checked_sub(1)?;
        let line_start = *self.layout.line_starts.get(above)?;
        let comments = &self.layout.comments;
        let next = comments.partition_point(|comment| comment.start < line_start);
        let comment = comments.get(next).filter(|comment| comment.start < at)?;
        let before = self.text.get(line_start..comment.start)?;
        before
            .trim()
            .is_empty()
            .then(|| (line_start, comment.clone()))
    }

    fn ignore_above(&self, at: usize, form: &Form) -> Range<usize> {
        let mut below = at;
        while let Some((line_start, comment)) = self.comment_above(below) {
            if form.starts(self.text.get(comment.clone()).unwrap_or_default()) {
                return comment;
            }
            if self.syntax != Syntax::Go {
                break;
            }
            below = line_start;
        }
        at..at
    }

    fn written(&self, at: usize, form: &Form, ignore: &str) -> String {
        if form.place == Place::LineEnd {
            return format!("  {ignore}");
        }
        let line = self.text.get(at..).unwrap_or_default();
        let code = line.trim_start_matches([' ', '\t']);
        let indent = line.strip_suffix(code).unwrap_or_default();
        let deeper = match self.syntax {
            _ if !code.starts_with(['}', ')', ']']) => "",
            _ if self.syntax == Syntax::Go || indent.contains('\t') => "\t",
            Syntax::Dart => "  ",
            _ => "    ",
        };
        let is_crlf = self
            .text
            .split_once('\n')
            .is_some_and(|(first, _)| first.ends_with('\r'));
        let newline = if is_crlf { "\r\n" } else { "\n" };
        let ends_text = self.syntax == Syntax::Go
            && indent.is_empty()
            && self.comment_above(at).is_some_and(|(_, comment)| {
                !go::is_directive(self.text.get(comment).unwrap_or_default())
            });
        let gap = if ends_text {
            format!("//{newline}")
        } else {
            String::new()
        };
        format!("{gap}{indent}{deeper}{ignore}{newline}")
    }

    fn comment(&self, at: usize) -> Range<usize> {
        let comments = &self.layout.comments;
        let next = comments.partition_point(|comment| comment.end < at);
        let start = comments.get(next).map_or(at, |comment| comment.start);
        start.min(at)..at
    }

    fn extend(
        &self,
        comment: &Range<usize>,
        existing: &Existing<'_>,
        form: &Form,
        rules: &str,
        reason: &str,
    ) -> (Range<usize>, String) {
        let start = comment.start.saturating_add(existing.rules_end);
        let after = comment.start.saturating_add(existing.after);
        let rest = self.text.get(after..comment.end).unwrap_or_default();
        if form.repeats() || gives_reason(rest) {
            return (start..start, format!("{}{rules}", form.separator));
        }
        let close = self.text.get(start..after).unwrap_or_default();
        let gap = form.gap();
        (
            start..after,
            format!("{}{rules}{close}{gap}{reason}", form.separator),
        )
    }
}
