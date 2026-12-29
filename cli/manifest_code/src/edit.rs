use crate::lexer::{Syntax, tokens};
use crate::reader::{Item, List};
use core::ops::Range;
use dx_manifest::{Dependency, Error, Format};

#[derive(Clone, Debug)]
pub struct Editor<'text> {
    syntax: &'static Syntax,
    text: &'text str,
    code: Vec<Range<usize>>,
    edits: Vec<(Range<usize>, String)>,
    lines_cut: Vec<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Enclosure {
    pub span: Range<usize>,
    pub head: Range<usize>,
    pub statements: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug)]
pub enum Change<'names> {
    Put(&'names str, &'names str, &'names [String]),
    Require(&'names str, &'names str),
    Remove(&'names str),
}

impl<'text> Editor<'text> {
    #[inline]
    #[must_use]
    pub fn new(syntax: &'static Syntax, text: &'text str) -> Self {
        Self {
            syntax,
            text,
            code: tokens(syntax, text)
                .into_iter()
                .map(|token| token.span)
                .collect(),
            edits: Vec::new(),
            lines_cut: Vec::new(),
        }
    }

    #[inline]
    pub fn replace(&mut self, span: Range<usize>, with: impl Into<String>) {
        let mut with = with.into();
        if self.text.contains("\r\n") {
            with = with.replace('\n', "\r\n");
        }
        self.edits.push((span, with));
    }

    #[inline]
    #[must_use]
    pub fn finish(mut self) -> String {
        self.edits.sort_by_key(|(span, _)| (span.start, span.end));
        let mut out = String::new();
        let mut at = 0_usize;
        let mut seams = Vec::new();
        for (span, with) in self.edits {
            out.push_str(self.text.get(at..span.start).unwrap_or_default());
            if self.lines_cut.contains(&span.start) {
                seams.push(out.len());
            }
            out.push_str(&with);
            at = at.max(span.end);
        }
        out.push_str(self.text.get(at..).unwrap_or_default());
        for seam in seams.into_iter().rev() {
            join_blank_lines(&mut out, seam);
        }
        out
    }

    fn line_start(&self, at: usize) -> usize {
        self.text
            .get(..at)
            .and_then(|before| before.rfind('\n'))
            .map_or(0, |found| found.saturating_add(1))
    }

    fn line_end(&self, at: usize) -> usize {
        self.text
            .get(at..)
            .and_then(|after| after.find('\n'))
            .map_or(self.text.len(), |found| {
                at.saturating_add(found).saturating_add(1)
            })
    }

    fn indent(&self, at: usize) -> &'text str {
        let line = self.text.get(self.line_start(at)..).unwrap_or_default();
        let blank = line
            .find(|ch| ch != ' ' && ch != '\t')
            .unwrap_or(line.len());
        line.get(..blank).unwrap_or_default()
    }

    fn starts_line(&self, at: usize) -> bool {
        let line = self.line_start(at);
        !self
            .code
            .iter()
            .any(|span| span.start < at && span.end > line)
    }

    fn ends_line(&self, at: usize) -> bool {
        let line = self.line_end(at);
        !self
            .code
            .iter()
            .any(|span| span.end > at && span.start < line)
    }

    fn cut(&mut self, span: Range<usize>) {
        let whole = self.starts_line(span.start) && self.ends_line(span.end);
        let cut = if whole {
            let start = self.line_start(span.start);
            self.lines_cut.push(start);
            start..self.line_end(span.end)
        } else {
            span
        };
        self.replace(cut, "");
    }

    #[inline]
    pub fn remove_statement(&mut self, span: Range<usize>) {
        let after = self.text.get(span.end..).unwrap_or_default();
        let gap = if self.starts_line(span.start) && !self.ends_line(span.end) {
            after.len().saturating_sub(after.trim_start().len())
        } else {
            0
        };
        self.cut(span.start..span.end.saturating_add(gap));
    }

    #[inline]
    pub fn remove_statements(&mut self, mut gone: Vec<Range<usize>>, enclosures: &[Enclosure]) {
        for enclosure in enclosures {
            let emptied = !enclosure.statements.is_empty()
                && enclosure
                    .statements
                    .iter()
                    .all(|statement| gone.contains(statement));
            if emptied && !self.holds_comment(enclosure.head.end..enclosure.span.end) {
                gone.retain(|span| {
                    span.start < enclosure.span.start || span.end > enclosure.span.end
                });
                gone.push(enclosure.span.clone());
            }
        }
        for span in gone {
            self.remove_statement(span);
        }
    }

    fn holds_comment(&self, span: Range<usize>) -> bool {
        let text = self.text.get(span).unwrap_or_default();
        self.syntax
            .line_comments
            .iter()
            .any(|mark| text.contains(mark))
    }

    #[inline]
    pub fn insert_statement(
        &mut self,
        last: Option<&Range<usize>>,
        first_block: Option<usize>,
        line: &str,
    ) {
        match (last, first_block) {
            (Some(last), _) => self.insert_after(last, line),
            (None, Some(block)) => {
                let start = self.line_start(block);
                self.replace(start..start, format!("{line}\n\n"));
            }
            (None, None) => self.append(line),
        }
    }

    #[inline]
    pub fn insert_in_block(
        &mut self,
        block: &Range<usize>,
        last: Option<&Range<usize>>,
        line: &str,
    ) {
        if let Some(last) = last {
            self.insert_after(last, line);
        } else {
            let indent = format!("{}{}", self.indent(block.start), self.syntax.indent);
            self.insert_indented(block.end, &indent, line);
        }
    }

    fn insert_after(&mut self, last: &Range<usize>, line: &str) {
        let indent = self.indent(last.start).to_owned();
        self.insert_indented(last.end.saturating_sub(1), &indent, line);
    }

    fn insert_indented(&mut self, after: usize, indent: &str, line: &str) {
        let end = self.line_end(after);
        let ended = self.text.get(..end).unwrap_or_default().ends_with('\n') || end == 0;
        let line = if ended {
            format!("{indent}{line}\n")
        } else {
            format!("\n{indent}{line}")
        };
        self.replace(end..end, line);
    }

    #[inline]
    pub fn append(&mut self, block: &str) {
        let empty = self.text.trim().is_empty();
        let block = if empty { block.trim_start() } else { block };
        let end = self.text.len();
        let gap = if empty || self.text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        self.replace(end..end, format!("{gap}{block}\n"));
    }

    #[inline]
    pub fn remove_items(&mut self, list: &List, gone: &[usize]) {
        let kept = list
            .items
            .iter()
            .enumerate()
            .rfind(|(at, _)| !gone.contains(at));
        let trailing = list.items.last().is_some_and(|item| item.comma.is_some());
        let orphan = kept
            .filter(|(at, _)| !trailing && at.saturating_add(1) != list.items.len())
            .and_then(|(_, item)| item.comma.clone());
        for &at in gone {
            let Some(item) = list.items.get(at) else {
                continue;
            };
            let end = item.comma.as_ref().map_or(item.span.end, |comma| comma.end);
            if self.starts_line(item.span.start) && self.ends_line(end) {
                self.cut(item.span.start..end);
                continue;
            }
            let start = match kept {
                Some((survivor, fallback)) if survivor < at => {
                    let from = list.items.get(at.saturating_sub(1)).unwrap_or(fallback);
                    from.comma.as_ref().map_or(from.span.end, |comma| comma.end)
                }
                _ => item.span.start,
            };
            let end = match (kept, list.items.get(at.saturating_add(1))) {
                (Some((survivor, _)), Some(following)) if survivor > at => following.span.start,
                _ => end,
            };
            self.replace(start..end, "");
        }
        if let Some(comma) = orphan {
            self.replace(comma, "");
        }
    }

    #[inline]
    pub fn insert_before(&mut self, item: &Item, name: &str, listed: &str) {
        let start = item.span.start;
        let text = if self.starts_line(start) {
            let indent = self.indent(start);
            let inner = format!("{indent}{}", self.syntax.indent);
            format!("{name}[\n{inner}{listed},\n{indent}],\n{indent}")
        } else {
            format!("{name}[{listed}], ")
        };
        self.replace(start..start, text);
    }

    #[inline]
    pub fn insert_item(&mut self, list: &List, item: &str) {
        let close = list.close.start;
        let alone = self.starts_line(close);
        let Some(tail) = list.items.last() else {
            let inner = list.open.end..close;
            let indent = format!("{}{}", self.indent(close), self.syntax.indent);
            let trailing = if self.syntax.trailing_comma { "," } else { "" };
            if alone {
                let at = self.line_start(close);
                self.replace(at..at, format!("{indent}{item}{trailing}\n"));
            } else {
                let base = self.indent(list.open.start).to_owned();
                let step = self.syntax.indent;
                self.replace(inner, format!("\n{base}{step}{item}{trailing}\n{base}"));
            }
            return;
        };
        let end = tail.comma.as_ref().map_or(tail.span.end, |comma| comma.end);
        let trailing = if tail.comma.is_some() { "," } else { "" };
        if tail.comma.is_none() {
            self.replace(end..end, ",");
        }
        if alone {
            let indent = if self.starts_line(tail.span.start) {
                self.indent(tail.span.start).to_owned()
            } else {
                format!("{}{}", self.indent(close), self.syntax.indent)
            };
            let at = self.line_start(close);
            self.replace(at..at, format!("{indent}{item}{trailing}\n"));
        } else {
            self.replace(end..end, format!(" {item}{trailing}"));
        }
    }
}

fn join_blank_lines(text: &mut String, seam: usize) {
    let (before, after) = text.split_at(seam);
    let blank = |line: &str| line.trim_end_matches(['\r', '\n']).trim().is_empty();
    let previous = before.split_inclusive('\n').next_back();
    if !previous.is_none_or(blank) {
        return;
    }
    let following = after.split_inclusive('\n').next();
    if let Some(line) = following.filter(|line| blank(line)) {
        let end = seam.saturating_add(line.len());
        text.replace_range(seam..end, "");
    } else if after.is_empty()
        && let Some(line) = previous
    {
        let start = seam.saturating_sub(line.len());
        text.replace_range(start..seam, "");
    }
}

#[inline]
pub fn checked(
    format: &impl Format,
    file: &str,
    before: &str,
    after: String,
    change: &Change<'_>,
) -> Result<String, Error> {
    let entries = |found: Vec<Dependency>| {
        let mut entries: Vec<(String, String, String)> = found
            .into_iter()
            .map(|found| (found.name, found.requirement, found.group))
            .collect();
        entries.sort();
        entries
    };
    let mut wanted = entries(format.read(before)?.dependencies);
    let name = match change {
        Change::Put(name, requirement, groups) => {
            wanted.retain(|entry| entry.0 != *name || !groups.contains(&entry.2));
            wanted.extend(
                groups
                    .iter()
                    .map(|group| ((*name).to_owned(), (*requirement).to_owned(), group.clone())),
            );
            wanted.sort();
            name
        }
        Change::Require(name, requirement) => {
            for entry in &mut wanted {
                if entry.0 == *name {
                    (*requirement).clone_into(&mut entry.1);
                }
            }
            wanted.sort();
            name
        }
        Change::Remove(name) => {
            wanted.retain(|entry| entry.0 != *name);
            name
        }
    };
    match format.read(&after) {
        Ok(found) if entries(found.dependencies.clone()) == wanted => Ok(after),
        _ => Err(Error::new(format!(
            "dx can't write `{name}` to {file} like this. Check the name, the version and the group, or edit the file by hand."
        ))),
    }
}
