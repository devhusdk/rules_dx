use crate::page_links::{Link, Text, from_path};

const VERBATIM: &[&str] = &[
    "autosummary",
    "code",
    "code-block",
    "digraph",
    "doctest",
    "graph",
    "graphviz",
    "highlight",
    "ipython",
    "jupyter-execute",
    "literalinclude",
    "math",
    "mermaid",
    "parsed-literal",
    "plantuml",
    "productionlist",
    "prompt",
    "raw",
    "sourcecode",
    "testcleanup",
    "testcode",
    "testoutput",
    "testsetup",
    "toctree",
    "uml",
];

#[derive(Default)]
struct Scan {
    doctest: bool,
    found: Vec<Link>,
    options: bool,
    prose: String,
    prose_line: usize,
    verbatim: Option<usize>,
}

pub(crate) fn links(text: &str) -> Vec<Link> {
    let lines: Vec<&str> = text.lines().collect();
    let mut scan = Scan::default();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        let following = lines.get(at + 1..).unwrap_or_default();
        at += 1 + scan.line(at, line, following);
    }
    scan.flush();
    scan.found.sort_by_key(|link| (link.line, link.column));
    scan.found
}

impl Scan {
    fn line(&mut self, at: usize, line: &str, following: &[&str]) -> usize {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        if body.is_empty() {
            self.flush();
            self.doctest = false;
            self.options = false;
            return 0;
        }
        if self.verbatim.is_some_and(|base| indent > base) || self.doctest {
            return 0;
        }
        self.verbatim = None;
        if self.prose.is_empty() && body.starts_with(">>> ") {
            self.doctest = true;
            return 0;
        }
        if self.options && body.starts_with(':') {
            if let Some(value) = body.strip_prefix(":target:") {
                self.add(at, line, value, reference(value));
            }
            return 0;
        }
        if let Some(target) = body.strip_prefix("__ ") {
            self.add(at, line, target, reference(target));
            return 0;
        }
        if body == ".." {
            if following
                .first()
                .is_some_and(|next| !next.trim().is_empty())
            {
                self.verbatim = Some(indent);
            }
            return 0;
        }
        if let Some(markup) = body.strip_prefix(".. ") {
            self.flush();
            return self.markup(at, line, indent, markup.trim_start(), following);
        }
        let ends = following.first().is_none_or(|next| next.trim().is_empty());
        if ends && body.trim_end().ends_with("::") {
            self.verbatim = Some(indent + marker(body));
        }
        self.keep(at, line);
        0
    }

    fn markup(
        &mut self,
        at: usize,
        line: &str,
        indent: usize,
        markup: &str,
        following: &[&str],
    ) -> usize {
        if markup.starts_with('_') {
            return self.named_target(at, line, indent, markup, following);
        }
        if markup.starts_with('[') {
            self.keep(at, line);
            return 0;
        }
        let directive = markup
            .strip_prefix('|')
            .and_then(|rest| rest.split_once('|'))
            .map_or(markup, |(_, rest)| rest.trim_start());
        let Some((name, argument)) = directive
            .split_once("::")
            .filter(|(name, rest)| is_name(name) && (rest.is_empty() || rest.starts_with(' ')))
        else {
            self.verbatim = Some(indent);
            return 0;
        };
        let name = name.to_ascii_lowercase();
        let path = argument.trim();
        match name.as_str() {
            "image" | "figure" => {
                self.options = true;
                if !path.contains(['*', '|']) {
                    self.add(at, line, argument, Some(path.to_owned()));
                }
            }
            "include" | "literalinclude" => {
                if !path.starts_with('<') && !path.contains('|') {
                    self.add(at, line, argument, Some(from_path(path)));
                }
                self.verbatim = Some(indent);
            }
            _ if VERBATIM.contains(&name.as_str()) => self.verbatim = Some(indent),
            _ => {
                let start = offset(line, argument);
                let blank = " ".repeat(line.get(..start).unwrap_or_default().chars().count());
                self.keep(at, &format!("{blank}{argument}"));
            }
        }
        0
    }

    fn named_target(
        &mut self,
        at: usize,
        line: &str,
        indent: usize,
        markup: &str,
        following: &[&str],
    ) -> usize {
        let after = if markup.starts_with("_`") {
            markup.split_once("`:").map(|(_, rest)| rest)
        } else {
            markup
                .match_indices(':')
                .filter_map(|(colon, _)| markup.get(colon + 1..))
                .find(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        let more: Vec<&str> = following
            .iter()
            .copied()
            .take_while(|next| {
                !next.trim().is_empty() && next.len() - next.trim_start().len() > indent
            })
            .collect();
        let Some(first) = after else {
            self.verbatim = Some(indent);
            return 0;
        };
        let whole = [&[first], more.as_slice()].concat().join("\n");
        match more.first() {
            Some(next) if first.trim().is_empty() => {
                self.add(at + 1, next, next, reference(&whole));
            }
            _ => self.add(at, line, first, reference(&whole)),
        }
        more.len()
    }

    fn add(&mut self, at: usize, line: &str, part: &str, target: Option<String>) {
        let start = offset(line, part.trim_start());
        self.found
            .extend(target.and_then(|target| Text::new(at, line).link(start, &target)));
    }

    fn keep(&mut self, at: usize, line: &str) {
        if self.prose.is_empty() {
            self.prose_line = at;
        }
        self.prose.push_str(line);
        self.prose.push('\n');
    }

    fn flush(&mut self) {
        let prose = core::mem::take(&mut self.prose);
        let text = Text::new(self.prose_line, &prose);
        let mut at = 0;
        while at < prose.len() {
            let rest = text.rest(at);
            if rest.starts_with('\\') {
                at = text.step(at + 1);
            } else if let Some(literal) = rest.strip_prefix("``") {
                at += literal.find("``").map_or(2, |end| {
                    let closing = literal.get(end..).unwrap_or_default();
                    end + 2 + closing.len() - closing.trim_start_matches('`').len()
                });
            } else if let Some(quoted) = rest.strip_prefix('`') {
                let Some(inner) = closed(quoted) else {
                    at += 1;
                    continue;
                };
                let after = quoted.get(inner.len() + 1..).unwrap_or_default();
                if after.starts_with('_')
                    && let Some((name, target)) = embedded(inner)
                {
                    let start = at + 1 + name;
                    self.found
                        .extend(reference(target).and_then(|found| text.link(start, &found)));
                }
                at += inner.len() + 2;
            } else if text.starts_word(at)
                && let Some(url) = text.url(at)
            {
                self.found.extend(text.link(at, url));
                at += url.len();
            } else {
                at = text.step(at);
            }
        }
    }
}

fn offset(line: &str, part: &str) -> usize {
    line.len() - part.len()
}

fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | ':'))
}

fn marker(body: &str) -> usize {
    body.split_once(' ').map_or(0, |(first, rest)| {
        let numbered = first
            .strip_suffix(['.', ')'])
            .map(|number| number.trim_start_matches('('))
            .is_some_and(|number| {
                number == "#"
                    || number.chars().count() == 1
                    || !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
            });
        if numbered || matches!(first, "*" | "-" | "+") {
            body.len() - rest.trim_start().len()
        } else {
            0
        }
    })
}

fn closed(quoted: &str) -> Option<&str> {
    if quoted.starts_with(char::is_whitespace) {
        return None;
    }
    let mut escaped = false;
    let end = quoted.find(|c| {
        let closes = c == '`' && !escaped;
        escaped = c == '\\' && !escaped;
        closes
    })?;
    quoted.get(..end)
}

fn embedded(inner: &str) -> Option<(usize, &str)> {
    let open = inner.strip_suffix('>')?.rfind('<')?;
    let target = inner.get(open + 1..inner.len() - 1)?;
    let before = inner.get(..open)?;
    (before.is_empty() || before.ends_with(char::is_whitespace)).then_some((open + 1, target))
}

fn reference(raw: &str) -> Option<String> {
    let written = raw.trim();
    let is_alias = written.ends_with('_') && !written.ends_with("\\_") && !written.contains('/');
    if is_alias || written.contains('|') {
        return None;
    }
    let mut target = String::with_capacity(written.len());
    let mut chars = written.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => target.extend(chars.next().filter(|next| !next.is_whitespace())),
            _ if c.is_whitespace() => {}
            _ => target.push(c),
        }
    }
    let is_mail = target.contains('@') && !target.contains(['/', ':']);
    (!is_mail).then_some(target)
}
