use crate::Error;

pub(crate) struct Line<'text> {
    pub code: &'text str,
    pub indent: usize,
    pub number: usize,
    pub offset: usize,
    pub raw: &'text str,
}

#[derive(Default)]
pub(crate) struct Items<'text> {
    list: Vec<Item<'text>>,
    depth: usize,
    open: bool,
    unopened: bool,
}

pub(crate) struct Item<'text> {
    line: usize,
    pieces: Vec<(usize, &'text str)>,
}

pub(crate) fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    let mut next = 0_usize;
    text.split_inclusive('\n')
        .enumerate()
        .map(move |(at, raw)| {
            let start = next;
            next = next.saturating_add(raw.len());
            let indented = raw.get(..comment_start(raw)).unwrap_or(raw).trim_end();
            let code = indented.trim_start();
            let indent = indented.len().saturating_sub(code.len());
            Line {
                code,
                indent,
                number: at.saturating_add(1),
                offset: start.saturating_add(indent),
                raw,
            }
        })
}

fn comment_start(line: &str) -> usize {
    line.match_indices("--")
        .map(|(at, _)| at)
        .find(|&at| {
            line.get(..at)
                .is_some_and(|head| head.is_empty() || head.ends_with(char::is_whitespace))
        })
        .unwrap_or(line.len())
}

pub(crate) fn field<'text>(code: &'text str, name: &str) -> Option<&'text str> {
    let (key, value) = code.split_once(':')?;
    let name_start = key.rfind('{').map_or(0, |at| at.saturating_add(1));
    key.get(name_start..)?
        .trim()
        .eq_ignore_ascii_case(name)
        .then_some(value)
}

pub(crate) fn is_name(text: &str) -> bool {
    text.starts_with(|ch: char| ch.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

impl<'text> Items<'text> {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Item<'text>> {
        self.list.iter()
    }

    pub(crate) const fn closes_unopened_brace(&self) -> bool {
        self.unopened
    }

    pub(crate) fn extend(&mut self, line: &Line<'text>, value: &'text str) {
        let mut start = line
            .offset
            .saturating_add(line.code.len())
            .saturating_sub(value.len());
        let mut depth = self.depth;
        let mut unopened = self.unopened;
        let pieces = value.split(|ch| match ch {
            '{' => {
                depth = depth.saturating_add(1);
                false
            }
            '}' if depth > 0 => {
                depth = depth.saturating_sub(1);
                false
            }
            '}' => {
                unopened = true;
                true
            }
            _ => ch == ',' && depth == 0,
        });
        for (at, piece) in pieces.enumerate() {
            if at > 0 {
                self.open = false;
            }
            self.push(start, piece, line.number);
            start = start.saturating_add(piece.len()).saturating_add(1);
        }
        self.depth = depth;
        self.unopened = unopened;
    }

    fn push(&mut self, start: usize, piece: &'text str, line: usize) {
        let code = piece.trim_start();
        if code.is_empty() {
            return;
        }
        let lead = piece.len().saturating_sub(code.len());
        let found = (start.saturating_add(lead), code.trim_end());
        match self.list.last_mut() {
            Some(item) if self.open => item.pieces.push(found),
            _ => self.list.push(Item {
                line,
                pieces: vec![found],
            }),
        }
        self.open = true;
    }
}

impl Item<'_> {
    pub(crate) fn end(&self) -> usize {
        self.pieces
            .last()
            .map_or(0, |&(start, piece)| start.saturating_add(piece.len()))
    }

    pub(crate) fn offset(&self, at: usize) -> usize {
        let mut rest = at;
        for &(start, piece) in &self.pieces {
            if rest <= piece.len() {
                return start.saturating_add(rest);
            }
            rest = rest.saturating_sub(piece.len()).saturating_sub(1);
        }
        self.end()
    }

    pub(crate) fn text(&self) -> String {
        self.pieces
            .iter()
            .map(|&(_, piece)| piece)
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(crate) fn unreadable(&self, field: &str) -> Error {
        Error::unreadable(&format!("{field} entry"), &self.text(), self.line)
    }
}
