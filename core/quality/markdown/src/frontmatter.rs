use core::ops::Range;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory as _};

use super::check::{CheckOutcome, FindingKind, push_finding};

pub(crate) struct Heading {
    pub level: usize,
    pub line: u32,
    pub top_level: bool,
}

pub(crate) struct CodeRegion {
    pub fence_info: Option<String>,
    pub start_line: u32,
    pub unclosed: bool,
}

pub(crate) fn check_headings(headings: &[Heading], outcome: &mut CheckOutcome) {
    if headings.is_empty() {
        return;
    }
    let top: Vec<&Heading> = headings.iter().filter(|item| item.top_level).collect();
    let Some(first) = top.first() else {
        return;
    };
    let mut h1_lines = top
        .iter()
        .filter(|item| item.level == 1)
        .map(|item| item.line);
    match h1_lines.next() {
        None => push_finding(
            outcome,
            first.line,
            FindingKind::HeadingHierarchy,
            "no H1 heading: exactly one H1 is required",
        ),
        Some(_) => {
            for extra in h1_lines {
                push_finding(
                    outcome,
                    extra,
                    FindingKind::HeadingHierarchy,
                    "multiple H1 headings: exactly one H1 is required",
                );
            }
        }
    }
    let mut previous = first.level;
    for heading in top.iter().skip(1) {
        if heading.level > previous + 1 {
            push_finding(
                outcome,
                heading.line,
                FindingKind::HeadingHierarchy,
                &format!(
                    "skipped heading level: H{} follows H{previous}",
                    heading.level
                ),
            );
        }
        previous = heading.level;
    }
}

fn body_start(text: &str) -> usize {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return 0;
    };
    let mut end = first.len();
    for line in lines {
        end += line.len();
        if matches!(line.trim_end(), "---" | "...") {
            return end;
        }
    }
    0
}

fn body_events(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let start = body_start(text);
    Parser::new_ext(text.get(start..).unwrap_or_default(), Options::empty())
        .into_offset_iter()
        .map(move |(event, range)| (event, range.start + start..range.end + start))
}

pub(crate) fn headings(text: &str, starts: &[usize]) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut open: Option<(usize, u32, bool, String)> = None;
    for (event, range) in body_events(text) {
        match event {
            Event::Start(Tag::BlockQuote(_) | Tag::Item) => depth += 1,
            Event::End(TagEnd::BlockQuote(_) | TagEnd::Item) => {
                depth = depth.saturating_sub(1);
            }
            Event::Start(Tag::Heading { level, .. }) => {
                open = Some((
                    level as usize,
                    line_of(starts, range.start),
                    depth == 0,
                    String::new(),
                ));
            }
            Event::Text(content) | Event::Code(content) => {
                if let Some(&mut (_, _, _, ref mut buf)) = open.as_mut() {
                    buf.push_str(&content);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(&mut (_, _, _, ref mut buf)) = open.as_mut() {
                    buf.push(' ');
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, line, top_level, _)) = open.take() {
                    out.push(Heading {
                        level,
                        line,
                        top_level,
                    });
                }
            }
            Event::Start(_)
            | Event::End(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::Rule
            | Event::TaskListMarker(_) => {}
        }
    }
    out
}

pub(crate) fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

pub(crate) fn line_of(starts: &[usize], offset: usize) -> u32 {
    u32::try_from(starts.partition_point(|start| *start <= offset)).unwrap_or(u32::MAX)
}

pub(crate) fn code_regions(text: &str, starts: &[usize]) -> Vec<CodeRegion> {
    type Open = (u32, Option<String>, Option<(char, usize)>, usize, usize);
    let mut regions = Vec::new();
    let mut open: Option<Open> = None;
    for (event, range) in body_events(text) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    CodeBlockKind::Fenced(info) => Some(info.to_string()),
                    CodeBlockKind::Indented => None,
                };
                let mut fence = None;
                let open_end = if info.is_some() {
                    let rest = text
                        .get(range.start..)
                        .unwrap_or_default()
                        .trim_start_matches([' ', '\t', '>']);
                    if let Some(fence_start) =
                        rest.chars().next().filter(|ch| *ch == '`' || *ch == '~')
                    {
                        fence = Some((
                            fence_start,
                            rest.chars().take_while(|x| *x == fence_start).count(),
                        ));
                    }
                    text.get(range.clone())
                        .unwrap_or_default()
                        .find('\n')
                        .map_or(range.end, |i| range.start + i + 1)
                } else {
                    range.end
                };
                open = Some((
                    line_of(starts, range.start),
                    info,
                    fence,
                    open_end,
                    open_end,
                ));
            }
            Event::Text(_) => {
                if let Some(fence) = open.as_mut() {
                    fence.4 = fence.4.max(range.end.min(text.len()));
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((start_line, fence_info, fence, _, content_end)) = open.take() {
                    let unclosed = match (fence_info.is_some(), fence) {
                        (false, _) => false,
                        (true, None) => true,
                        (true, Some((ch, len))) => {
                            let from = content_end.min(range.end);
                            let tail = text
                                .get(from..range.end)
                                .unwrap_or_default()
                                .trim_start_matches(|x: char| x.is_whitespace() || x == '>')
                                .trim_end();
                            !(tail.len() >= len && tail.chars().all(|x| x == ch))
                        }
                    };
                    regions.push(CodeRegion {
                        fence_info,
                        start_line,
                        unclosed,
                    });
                }
            }
            Event::Start(_)
            | Event::End(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::TaskListMarker(_) => {}
        }
    }
    regions
}

#[must_use]
#[inline]
pub fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|ch| match ch {
            ' ' => Some('-'),
            '-' => Some(ch),
            _ if ch.is_alphabetic() => Some(ch),
            _ => match ch.general_category() {
                GeneralCategory::UppercaseLetter
                | GeneralCategory::LowercaseLetter
                | GeneralCategory::TitlecaseLetter
                | GeneralCategory::ModifierLetter
                | GeneralCategory::OtherLetter
                | GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::EnclosingMark
                | GeneralCategory::DecimalNumber
                | GeneralCategory::LetterNumber
                | GeneralCategory::ConnectorPunctuation => Some(ch),
                GeneralCategory::OtherNumber
                | GeneralCategory::DashPunctuation
                | GeneralCategory::OpenPunctuation
                | GeneralCategory::ClosePunctuation
                | GeneralCategory::InitialPunctuation
                | GeneralCategory::FinalPunctuation
                | GeneralCategory::OtherPunctuation
                | GeneralCategory::MathSymbol
                | GeneralCategory::CurrencySymbol
                | GeneralCategory::ModifierSymbol
                | GeneralCategory::OtherSymbol
                | GeneralCategory::SpaceSeparator
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
                | GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::Surrogate
                | GeneralCategory::PrivateUse
                | GeneralCategory::Unassigned => None,
            },
        })
        .collect()
}
