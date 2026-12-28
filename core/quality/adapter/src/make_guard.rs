use core::mem;

use quality_finding::common::{FileFinding, finding};

use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "checkmake";

pub const SYNTAX: &str = "guard/syntax";

const CONDITIONS: &[&str] = &["ifdef", "ifeq", "ifndef", "ifneq"];

const AUTOMAKE_IF: &str = "if";

const BLOCK_WORDS: &[&str] = &[
    "define", "else", "endef", "endif", "ifdef", "ifeq", "ifndef", "ifneq",
];

const MODIFIERS: &[&str] = &["export", "override", "private"];

const RULE_ENDERS: &[&str] = &[
    "-include", "-load", "include", "load", "sinclude", "undefine", "unexport", "vpath",
];

const OPERATORS: &[&str] = &["=", ":=", "::=", ":::=", "?=", "+=", "!="];

const RECIPE_PREFIX: &str = ".RECIPEPREFIX";

const FUNCTIONS: &[&str] = &[
    "abspath",
    "addprefix",
    "addsuffix",
    "and",
    "basename",
    "call",
    "dir",
    "error",
    "eval",
    "file",
    "filter",
    "filter-out",
    "findstring",
    "firstword",
    "flavor",
    "foreach",
    "guile",
    "if",
    "info",
    "intcmp",
    "join",
    "lastword",
    "let",
    "notdir",
    "or",
    "origin",
    "patsubst",
    "realpath",
    "shell",
    "sort",
    "strip",
    "subst",
    "suffix",
    "value",
    "warning",
    "wildcard",
    "word",
    "wordlist",
    "words",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum InRule {
    No,
    Unsure,
    Yes,
}

impl InRule {
    fn or(self, other: Self) -> Self {
        if self == other { self } else { Self::Unsure }
    }
}

struct Conditional {
    after: Option<InRule>,
    before: InRule,
    has_else: bool,
    opened: TextPosition,
}

struct Line {
    number: u64,
    raw: String,
    text: String,
}

impl Line {
    fn position(&self, offset: usize) -> TextPosition {
        let head = self.raw.get(..offset).unwrap_or(&self.raw);
        let breaks = head.matches('\n').count();
        let column = head.rsplit('\n').next().unwrap_or(head).len() + 1;
        TextPosition {
            column: count(column),
            line: self.number + count(breaks),
        }
    }

    fn start(&self) -> TextPosition {
        self.position(self.text.len() - self.text.trim_start().len())
    }
}

enum Statement<'text> {
    Assignment { name: &'text str, value: &'text str },
    Define,
    Other,
    Word(&'text str, &'text str),
}

struct Reader {
    ambiguous: bool,
    blocks: Vec<(TextPosition, String)>,
    conditionals: Vec<Conditional>,
    define: Option<(TextPosition, usize)>,
    in_rule: InRule,
    prefix: char,
    references: Vec<(TextPosition, String)>,
}

#[must_use]
pub fn make_guard(file: &str, source: &str) -> Vec<FileFinding> {
    let mut reader = Reader {
        ambiguous: false,
        blocks: Vec::new(),
        conditionals: Vec::new(),
        define: None,
        in_rule: InRule::No,
        prefix: '\t',
        references: Vec::new(),
    };
    for line in joined(source.strip_prefix('\u{feff}').unwrap_or(source)) {
        reader.read(&line);
    }
    reader
        .finish()
        .into_iter()
        .map(|(position, message)| {
            finding(
                TOOL,
                file,
                SYNTAX.to_owned(),
                message,
                ToolSeverity::Error,
                position,
                ColumnEncoding::Utf8,
            )
        })
        .collect()
}

impl Reader {
    fn block(&mut self, line: &Line, message: &str) {
        self.blocks.push((line.start(), message.to_owned()));
    }

    fn check_references(&mut self, line: &Line, text: &str) {
        if let Some((offset, message)) = unclosed(text) {
            self.references.push((line.position(offset), message));
        }
    }

    fn close(&mut self, line: &Line) {
        let Some(ended) = self.conditionals.pop() else {
            self.block(line, "extraneous 'endif'");
            return;
        };
        let mut after = ended
            .after
            .map_or(self.in_rule, |after| after.or(self.in_rule));
        if !ended.has_else {
            after = after.or(ended.before);
        }
        self.in_rule = after;
    }

    fn finish(self) -> Vec<(TextPosition, String)> {
        let mut found = self.references;
        if self.ambiguous {
            return found;
        }
        found.extend(self.blocks);
        if let Some((opened, _)) = self.define {
            found.push((opened, "missing 'endef', unterminated 'define'".to_owned()));
        } else {
            found.extend(
                self.conditionals
                    .into_iter()
                    .map(|open| (open.opened, "missing 'endif'".to_owned())),
            );
        }
        found.sort_by_key(|(position, _)| (position.line, position.column));
        found
    }

    fn in_define(&mut self, line: &Line) {
        if line.text.starts_with(self.prefix) {
            return;
        }
        let nested = match split_word(&line.text).0 {
            "define" => 1isize,
            "endef" => -1isize,
            _ => return,
        };
        self.define = self
            .define
            .take()
            .and_then(|(opened, depth)| Some((opened, depth.checked_add_signed(nested)?)))
            .filter(|(_, depth)| *depth > 0);
    }

    fn otherwise(&mut self, line: &Line, rest: &str) {
        let continues = CONDITIONS.contains(&split_word(rest).0);
        let Some(open) = self.conditionals.last_mut() else {
            self.block(line, "extraneous 'else'");
            return;
        };
        if open.has_else {
            self.block(line, "only one 'else' per conditional");
            return;
        }
        open.has_else = !continues;
        let ended = mem::replace(&mut self.in_rule, open.before);
        open.after = Some(open.after.map_or(ended, |after| after.or(ended)));
    }

    fn read(&mut self, line: &Line) {
        if self.define.is_some() {
            self.in_define(line);
            return;
        }
        let is_prefixed = line.text.starts_with(self.prefix);
        if is_prefixed && self.in_rule == InRule::Yes {
            self.check_references(line, &line.text);
            return;
        }
        let text = without_comment(&line.text);
        if text.trim().is_empty() {
            return;
        }
        self.check_references(line, text);
        let statement = statement(text);
        if is_prefixed && self.in_rule == InRule::Unsure {
            self.ambiguous |= match statement {
                Statement::Define => true,
                Statement::Word(word, _) => BLOCK_WORDS.contains(&word),
                Statement::Assignment { .. } | Statement::Other => false,
            };
            return;
        }
        match statement {
            Statement::Assignment { name, value } => {
                if name == RECIPE_PREFIX {
                    self.prefix = value.trim_start().chars().next().unwrap_or('\t');
                }
                self.in_rule = InRule::No;
            }
            Statement::Define => {
                self.define = Some((line.start(), 1));
                self.in_rule = InRule::No;
            }
            Statement::Other => self.in_rule = InRule::No,
            Statement::Word(word, _) if CONDITIONS.contains(&word) => {
                self.conditionals.push(Conditional {
                    after: None,
                    before: self.in_rule,
                    has_else: false,
                    opened: line.start(),
                });
            }
            Statement::Word(AUTOMAKE_IF, _) => self.ambiguous = true,
            Statement::Word("else", rest) => self.otherwise(line, rest),
            Statement::Word("endif", _) => self.close(line),
            Statement::Word("endef", _) => self.block(line, "extraneous 'endef'"),
            Statement::Word(_, _) => self.in_rule = rule_state(text),
        }
    }
}

fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}

fn joined(source: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut continues = false;
    for (index, physical) in source.lines().enumerate() {
        match lines.last_mut() {
            Some(line) if continues => {
                line.raw.push('\n');
                line.raw.push_str(physical);
            }
            _ => lines.push(Line {
                number: count(index) + 1,
                raw: physical.to_owned(),
                text: String::new(),
            }),
        }
        continues = is_escaped(physical);
    }
    for line in &mut lines {
        line.text = line.raw.replace("\\\n", "  ");
    }
    lines
}

fn is_escaped(before: &str) -> bool {
    (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
}

fn split_word(text: &str) -> (&str, &str) {
    let text = text.trim();
    text.split_once(char::is_whitespace)
        .map_or((text, ""), |(word, rest)| (word, rest.trim_start()))
}

fn statement(text: &str) -> Statement<'_> {
    let mut rest = text.trim();
    let mut has_modifier = false;
    loop {
        if let Some((name, value)) = assignment(rest) {
            return Statement::Assignment { name, value };
        }
        let (word, tail) = split_word(rest);
        if word == "define" {
            return Statement::Define;
        }
        if !MODIFIERS.contains(&word) {
            return if has_modifier || RULE_ENDERS.contains(&word) {
                Statement::Other
            } else {
                Statement::Word(word, tail)
            };
        }
        has_modifier = true;
        rest = tail;
    }
}

fn assignment(text: &str) -> Option<(&str, &str)> {
    let (at, _) =
        outside_references(text).find(|(_, ch)| matches!(ch, '=' | ':') || ch.is_whitespace())?;
    let (head, tail) = text.split_at_checked(at)?;
    if tail.starts_with('=') {
        return Some((head.trim_end_matches(['?', '+', '!']), tail.get(1..)?));
    }
    let tail = tail.trim_start();
    let value = OPERATORS
        .iter()
        .find_map(|operator| tail.strip_prefix(operator))?;
    Some((head, value))
}

fn rule_state(text: &str) -> InRule {
    let Some((at, _)) = outside_references(text).find(|(_, ch)| *ch == ':') else {
        return InRule::Unsure;
    };
    let after = text
        .get(at..)
        .unwrap_or_default()
        .trim_start_matches([':', '&']);
    let end = outside_references(after).find(|(_, ch)| *ch == ';');
    let prerequisites = end.map_or(after, |(stop, _)| after.get(..stop).unwrap_or(after));
    if matches!(statement(prerequisites), Statement::Assignment { .. }) {
        InRule::No
    } else {
        InRule::Yes
    }
}

fn without_comment(text: &str) -> &str {
    outside_references(text)
        .filter(|(_, ch)| *ch == '#')
        .filter_map(|(at, _)| text.get(..at))
        .find(|head| !is_escaped(head))
        .unwrap_or(text)
}

fn outside_references(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut at = 0;
    core::iter::from_fn(move || {
        loop {
            let rest = text.get(at..)?;
            let ch = rest.chars().next()?;
            if ch != '$' {
                let found = (at, ch);
                at += ch.len_utf8();
                return Some(found);
            }
            let named = rest.get(1..)?.chars().next()?;
            let body = at + 1 + named.len_utf8();
            at = match closer(named) {
                Some(close) => body + balanced_end(text.get(body..)?, named, close)? + 1,
                None => body,
            };
        }
    })
}

fn closer(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '{' => Some('}'),
        _ => None,
    }
}

fn balanced_end(inside: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (at, ch) in inside.char_indices() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            let Some(outer) = depth.checked_sub(1) else {
                return Some(at);
            };
            depth = outer;
        }
    }
    None
}

fn unclosed(text: &str) -> Option<(usize, String)> {
    let mut at = 0;
    loop {
        let dollar = at + text.get(at..)?.find('$')?;
        let named = text.get(dollar + 1..)?.chars().next()?;
        let body = dollar + 1 + named.len_utf8();
        let Some(close) = closer(named) else {
            at = body;
            continue;
        };
        let inside = text.get(body..)?;
        let Some(end) = balanced_end(inside, named, close) else {
            let function = inside
                .split(char::is_whitespace)
                .next()
                .filter(|name| FUNCTIONS.contains(name));
            if let Some(name) = function {
                let message = format!("unterminated call to function '{name}': missing '{close}'");
                return Some((dollar, message));
            }
            let Some(end) = inside.find(close) else {
                return Some((dollar, "unterminated variable reference".to_owned()));
            };
            at = body + end + 1;
            continue;
        };
        if let Some((offset, message)) = inside.get(..end).and_then(unclosed) {
            return Some((body + offset, message));
        }
        at = body + end + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str) -> Vec<(u64, u64, String)> {
        make_guard("Makefile", source)
            .into_iter()
            .map(|finding| {
                assert_eq!(finding.finding.rule_id, SYNTAX);
                (
                    finding.finding.start.line,
                    finding.finding.start.column,
                    finding.finding.message,
                )
            })
            .collect()
    }

    #[test]
    fn what_make_cannot_read_is_an_error_at_its_place() {
        for (source, line, column, message) in [
            ("ifeq (a,b)\nall:\n\t@echo a\n", 1, 1, "missing 'endif'"),
            (
                "ifdef A\nelse ifdef B\n  ifdef C\n  endif\n",
                1,
                1,
                "missing 'endif'",
            ),
            ("ifdef A\nendif\n  ifdef B\n", 3, 3, "missing 'endif'"),
            (
                ".PHONY: all\nall:\n\t@echo a\nendif\n",
                4,
                1,
                "extraneous 'endif'",
            ),
            ("all:\nelse # b\n", 2, 1, "extraneous 'else'"),
            (
                "ifdef A\nelse\nelse\nendif\n",
                3,
                1,
                "only one 'else' per conditional",
            ),
            (
                "ifdef A\nelse\nelse ifdef B\nendif\n",
                3,
                1,
                "only one 'else' per conditional",
            ),
            (
                "override define A =\ndefine B\nendef\nifdef C\n",
                1,
                1,
                "missing 'endef', unterminated 'define'",
            ),
            ("A = 1\nendef\n", 2, 1, "extraneous 'endef'"),
            (
                "all:\n\t@echo $(shell\n",
                2,
                8,
                "unterminated call to function 'shell': missing ')'",
            ),
            (
                "all:\n\t@echo \\\n\t  ${shell echo '{'}\n",
                3,
                4,
                "unterminated call to function 'shell': missing '}'",
            ),
            (
                ".RECIPEPREFIX = >\nall:\n>echo $(A\n",
                3,
                7,
                "unterminated variable reference",
            ),
            ("X = $(foo\n", 1, 5, "unterminated variable reference"),
            (
                "X = $(foo # )\n\nY = $(Z\n",
                3,
                5,
                "unterminated variable reference",
            ),
            (
                "X = $(if a,$(b),${c)\n",
                1,
                17,
                "unterminated variable reference",
            ),
            (
                "\u{feff}X = \\\r\n  $(foo\r\n",
                2,
                3,
                "unterminated variable reference",
            ),
            (
                "all:\nifdef A\n\t@echo a\nelse\n\t@echo b\nendif\n\tifdef C\nendif\n",
                8,
                1,
                "extraneous 'endif'",
            ),
            ("all: A = b\n\tifdef C\n", 2, 2, "missing 'endif'"),
        ] {
            assert_eq!(
                found(source),
                [(line, column, message.to_owned())],
                "{source:?}"
            );
        }
    }

    #[test]
    fn what_make_reads_is_clean() {
        for source in [
            "ifeq ($(A),b) # c\n  ifdef B\n  else ifneq (,$(C))\n  else\n  endif\nelse\nendif\n",
            "define A\nifdef $(\ndefine B\nendef\n\tendef\nendif\nendef # A\nA: B\n",
            "all:\n\t@echo $$(date) $$( $$ $@ $(A:%.c=%.o) $(subst a,(b),c)\n",
            "all:\n\tif a; then b; \\\n\telse c; fi\n\tendif\n\telse\n",
            "all: ; @echo a\n\tendif\n",
            "ifdef = 1\nendif := 2\nelse ?= 3\nendef += 4\ndefine = 5\n",
            "# $(foo \\\nendif\nA = b\\#c # $(d\n",
            "A = $($(b)\nB = $(c $(d)\n",
            "$(call rules,a: b)\n\tendif\n",
            "all:\nifdef A\n\tb\nelse\nB = c\nendif\n\tendif\n",
            "export\nunexport A\nexport define A\nendif\nendef\ninclude $(A)\n",
            ".RECIPEPREFIX := >\nall:\n>endif\n.RECIPEPREFIX =\nb:\n\tendif\n",
            "all: \\\n  b\n\tendif\n",
            "if AUTOMAKE\nA = b\nelse\nA = c\nendif\n",
            "if:\n\t@echo a\n",
            "",
        ] {
            assert_eq!(found(source), [], "{source:?}");
        }
    }
}
