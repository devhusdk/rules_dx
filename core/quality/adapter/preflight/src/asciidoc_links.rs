use crate::page_links::{Link, Text, from_path, is_asciidoc, link_at};

const INCLUDE: &str = "include::";

const VERBATIM: &[&str] = &[
    "",
    "asciimath",
    "comment",
    "ditaa",
    "graphviz",
    "latexmath",
    "listing",
    "literal",
    "mermaid",
    "pass",
    "plantuml",
    "source",
    "stem",
];

struct Verbatim {
    comment: bool,
    end: String,
}

struct Scan {
    after_blank: bool,
    conditions: usize,
    found: Vec<Link>,
    images: Option<String>,
    previous: usize,
    style: bool,
    verbatim: Option<Verbatim>,
    whole: bool,
}

pub(crate) fn links(path: &str, text: &str) -> Vec<Link> {
    let mut scan = Scan {
        after_blank: true,
        conditions: 0,
        found: Vec::new(),
        images: Some(String::new()),
        previous: 0,
        style: false,
        verbatim: None,
        whole: has_title(text) && !in_antora(path),
    };
    for (at, line) in text.lines().enumerate() {
        scan.line(at, line.trim_end());
    }
    scan.found
}

fn has_title(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim_end).skip_while(|line| {
        line.is_empty()
            || line.starts_with("//")
            || line.starts_with(':')
            || is_conditional(line)
            || line.starts_with("include::")
    });
    let first = lines.next().unwrap_or_default();
    first.starts_with("= ")
        || first.starts_with("# ")
        || lines
            .next()
            .is_some_and(|next| is_run(next, '=') && underlines(first.chars().count(), next))
}

fn in_antora(path: &str) -> bool {
    let folders: Vec<&str> = path.split('/').collect();
    folders
        .windows(3)
        .any(|found| matches!(found, ["modules", _, "pages" | "partials"]))
}

fn is_conditional(line: &str) -> bool {
    ["ifdef::", "ifndef::", "ifeval::", "endif::"]
        .iter()
        .any(|directive| line.starts_with(directive))
}

fn is_run(line: &str, mark: char) -> bool {
    line.len() >= 4 && line.chars().all(|c| c == mark)
}

fn underlines(title: usize, line: &str) -> bool {
    title > 0 && title.abs_diff(line.chars().count()) <= 1
}

fn style_of(line: &str) -> Option<&str> {
    let attributes = line.strip_prefix('[')?.strip_suffix(']')?;
    if attributes.is_empty() || attributes.starts_with('[') {
        return None;
    }
    let first = attributes.split(',').next().unwrap_or_default();
    Some(first.split(['%', '#', '.']).next().unwrap_or(first))
}

fn is_list_item(body: &str) -> bool {
    let first = body.split(' ').next().unwrap_or_default();
    body.contains("::")
        || ['*', '-', '.']
            .iter()
            .any(|mark| first.chars().all(|c| c == *mark))
        || first
            .strip_suffix('.')
            .is_some_and(|number| number.chars().all(char::is_alphanumeric))
}

fn included(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix(INCLUDE)?.split_once('[')
}

impl Scan {
    fn line(&mut self, at: usize, line: &str) {
        let previous = core::mem::take(&mut self.previous);
        if let Some(verbatim) = &self.verbatim {
            let comment = verbatim.comment;
            if verbatim.end == line {
                self.verbatim = None;
                self.after_blank = line.is_empty();
            } else if !comment && let Some((path, attributes)) = included(line) {
                self.include(at, path, attributes);
            }
            return;
        }
        let after_blank = core::mem::replace(&mut self.after_blank, line.is_empty());
        if line.is_empty() {
            return;
        }
        let styled = core::mem::take(&mut self.style);
        let fence = line.starts_with("```");
        let block = is_run(line, '-') || is_run(line, '.') || is_run(line, '+');
        let comment = is_run(line, '/');
        if (fence || block || comment || styled && (line == "--" || is_run(line, '=')))
            && !underlines(previous, line)
        {
            self.verbatim = Some(Verbatim {
                comment,
                end: if fence { "```" } else { line }.to_owned(),
            });
            return;
        }
        if line.starts_with("//") {
            self.style = styled;
            return;
        }
        if is_conditional(line) {
            if line.starts_with("endif::") {
                self.conditions = self.conditions.saturating_sub(1);
            } else if line.ends_with("[]") || line.starts_with("ifeval::") {
                self.conditions += 1;
            }
            return;
        }
        if let Some((path, attributes)) = included(line) {
            self.include(at, path, attributes);
            return;
        }
        if self.images_folder(line) {
            return;
        }
        if let Some(style) = style_of(line) {
            self.style = VERBATIM.contains(&style) || styled;
            return;
        }
        let literal = after_blank && line.starts_with([' ', '\t']) && !is_list_item(line.trim());
        if styled || literal {
            self.verbatim = Some(Verbatim {
                comment: false,
                end: String::new(),
            });
            return;
        }
        if after_blank {
            self.previous = line.chars().count();
        }
        self.inline(at, line);
    }

    fn include(&mut self, at: usize, path: &str, attributes: &str) {
        if is_asciidoc(path) {
            self.images = None;
        }
        if !path.contains(['{', '$']) && !attributes.contains("optional") {
            self.found
                .extend(link_at(at, INCLUDE.chars().count(), &from_path(path)));
        }
    }

    fn images_folder(&mut self, line: &str) -> bool {
        if line.starts_with(":!imagesdir:") || line.starts_with(":imagesdir!:") {
            self.images = (self.conditions == 0).then(String::new);
            return true;
        }
        let Some(value) = line.strip_prefix(":imagesdir:") else {
            return false;
        };
        let folder = value.trim().trim_end_matches('/');
        self.images = (self.conditions == 0 && !folder.contains('{')).then(|| folder.to_owned());
        true
    }

    fn inline(&mut self, at: usize, line: &str) {
        let text = Text::new(at, line);
        let mut place = 0;
        while place < line.len() {
            let rest = text.rest(place);
            let hidden = [("+++", "+++"), ("`+", "+`")]
                .iter()
                .find_map(|(open, close)| {
                    let inner = rest.strip_prefix(open)?;
                    Some(open.len() + inner.find(close)? + close.len())
                });
            if rest.starts_with('\\') {
                place = text.step(place + 1);
            } else if let Some(length) = hidden {
                place += length;
            } else if let Some(reference) = rest.strip_prefix("<<") {
                let end = reference.find([',', '>']).unwrap_or(reference.len());
                self.page(&text, place + 2, reference.get(..end).unwrap_or_default());
                place += 2 + end;
            } else if !text.starts_word(place) {
                place = text.step(place);
            } else if let Some(length) = self.macro_at(&text, place) {
                place += length;
            } else if let Some(url) = text.url(place) {
                if !url.contains('{') {
                    self.found.extend(text.link(place, url));
                }
                place += url.len();
            } else {
                place = text.step(place);
            }
        }
    }

    fn macro_at(&mut self, text: &Text<'_>, place: usize) -> Option<usize> {
        let rest = text.rest(place);
        let (name, after) = rest.split_once(':')?;
        if !matches!(name, "audio" | "image" | "link" | "pass" | "video" | "xref") {
            return None;
        }
        let written = after.strip_prefix(':').unwrap_or(after);
        let is_block = written.len() < after.len();
        if is_block && (place > 0 || !matches!(name, "audio" | "image" | "video")) {
            return None;
        }
        let (target, attributes) = written.split_once('[')?;
        if target.starts_with(char::is_whitespace) || target.ends_with(char::is_whitespace) {
            return None;
        }
        let start = place + rest.len() - written.len();
        let end = start + target.len() + 1;
        match name {
            "link" => {
                let bare = target
                    .strip_prefix("++")
                    .and_then(|inner| inner.strip_suffix("++"));
                if bare.is_none() && target.contains(char::is_whitespace) {
                    return None;
                }
                let shown = bare.unwrap_or(target);
                let skipped = if bare.is_some() { 2 } else { 0 };
                if (self.whole || shown.contains("://")) && !shown.contains('{') {
                    self.found.extend(text.link(start + skipped, shown));
                }
            }
            "pass" => return Some(end + attributes.find(']')? + 1 - place),
            "xref" => self.page(text, start, target),
            _ => self.image(text, start, target),
        }
        Some(end - place)
    }

    fn image(&mut self, text: &Text<'_>, start: usize, target: &str) {
        let target = if target.contains("://") || target.starts_with("data:") {
            target.to_owned()
        } else if let Some(folder) = self.images.as_ref().filter(|_| self.whole) {
            if folder.is_empty() || target.starts_with('/') {
                target.to_owned()
            } else {
                format!("{folder}/{target}")
            }
        } else {
            return;
        };
        if !target.contains('{') {
            self.found.extend(text.link(start, &target));
        }
    }

    fn page(&mut self, text: &Text<'_>, start: usize, target: &str) {
        let (path, is_page) = target
            .split_once('#')
            .map_or_else(|| (target, is_asciidoc(target)), |(path, _)| (path, true));
        if self.whole && is_page && !path.contains(['{', '$', '@', ':']) {
            self.found.extend(text.link(start, path));
        }
    }
}
