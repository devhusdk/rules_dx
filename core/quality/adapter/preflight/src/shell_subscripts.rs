use crate::shfmt_styles::ShfmtStyle;
use alloc::collections::{BTreeMap, VecDeque};
use quality_manifest::problem::Problem;

const DECLARES: &[&str] = &["declare", "export", "local", "readonly", "typeset"];

const INDEXED_VARIABLES: &[&str] = &[
    "BASH_ARGC",
    "BASH_ARGV",
    "BASH_LINENO",
    "BASH_REMATCH",
    "BASH_SOURCE",
    "BASH_VERSINFO",
    "COMPREPLY",
    "COMP_WORDS",
    "COPROC",
    "DIRSTACK",
    "FUNCNAME",
    "GROUPS",
    "MAPFILE",
    "PIPESTATUS",
];

const BEFORE_COMMAND: &[&str] = &[
    "!", "builtin", "command", "do", "elif", "else", "if", "then", "time", "until", "while", "{",
    "}",
];

const OPERATORS: &[&str] = &[
    "**=", "<<=", ">>=", "!=", "%=", "&&", "&=", "**", "*=", "+=", "-=", "/=", "<<", "<=", "==",
    ">=", ">>", "^=", "^^", "|=", "||", "!", "%", "&", "*", "+", "-", "/", ":", "<", "=", ">", "?",
    "^", "|",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Array {
    Associative,
    Indexed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    Declares(Option<Array>),
    Fills,
    Lets,
    Named,
    Other,
    Reads(bool),
    Start,
    Tests,
}

struct Code {
    cases: usize,
    close: Option<char>,
    head: Head,
    literal: bool,
    redirects: bool,
    word: String,
}

impl Code {
    const fn new(close: Option<char>, literal: bool) -> Self {
        Self {
            cases: 0,
            close,
            head: Head::Start,
            literal,
            redirects: false,
            word: String::new(),
        }
    }
}

struct Heredoc {
    expands: bool,
    strip: bool,
    tag: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Default,
    Pattern,
    Slice,
    Unread,
}

enum Frame {
    Arithmetic(usize),
    Code(Code),
    Double,
    Expansion { operation: Operation, quoted: bool },
    Heredoc(Heredoc),
    Subscript,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Parentheses,
    Spaces,
    TightSpaces,
}

struct Subscript {
    change: Change,
    name: String,
    start: usize,
    text: String,
}

struct Scan<'text> {
    arrays: BTreeMap<String, Array>,
    at: usize,
    chars: &'text [char],
    frames: Vec<Frame>,
    heredocs: VecDeque<Heredoc>,
    rewritten: Vec<Subscript>,
    styles: &'text [ShfmtStyle],
}

#[must_use]
pub fn rewritten_keys(bytes: &[u8], styles: &[ShfmtStyle]) -> Vec<Problem> {
    let text = String::from_utf8_lossy(bytes);
    let chars: Vec<char> = text.chars().collect();
    let mut scan = Scan {
        arrays: BTreeMap::new(),
        at: 0,
        chars: &chars,
        frames: vec![Frame::Code(Code::new(None, false))],
        heredocs: VecDeque::new(),
        rewritten: Vec::new(),
        styles,
    };
    while scan.at < chars.len() {
        scan.step();
    }
    scan.end_word();
    let Scan {
        arrays, rewritten, ..
    } = scan;
    rewritten
        .iter()
        .filter_map(|found| {
            let known = arrays.get(&found.name).copied();
            (known != Some(Array::Indexed) && !INDEXED_VARIABLES.contains(&found.name.as_str()))
                .then(|| problem(&chars, found, known.is_some()))
        })
        .collect()
}

fn problem(chars: &[char], found: &Subscript, associative: bool) -> Problem {
    let Subscript {
        change,
        name,
        start,
        text,
    } = found;
    let before = chars.get(..*start).unwrap_or_default();
    let line = before.iter().filter(|ch| **ch == '\n').count() + 1;
    let column = before.iter().rev().take_while(|ch| **ch != '\n').count() + 1;
    let (changes, rewrite) = match change {
        Change::Parentheses => ("removes parentheses in", "remove them"),
        Change::Spaces => ("changes the spaces in", "write the spaces"),
        Change::TightSpaces => ("changes the spaces in", "write it without spaces"),
    };
    let way_out = if associative {
        "put the key in quotes".to_owned()
    } else {
        format!(
            "put the key in quotes if `{name}` is an associative array; if it is an indexed array, {rewrite} or declare it in this file with `declare -a {name}`"
        )
    };
    Problem {
        column: column as u64,
        line: line as u64,
        message: format!(
            "not formatted: shfmt {changes} `{name}[{text}]`, and in an associative array that is another key; {way_out}"
        ),
        rule: "unquoted-array-key",
    }
}

fn is_name(word: &str) -> bool {
    word.starts_with(|ch: char| ch == '_' || ch.is_ascii_alphabetic()) && word.chars().all(in_name)
}

fn in_name(ch: char) -> bool {
    ch == '_' || ch.is_ascii_alphanumeric()
}

fn opened(chars: &[char], at: usize, quoted: bool) -> Option<(usize, char, bool)> {
    match (*chars.get(at)?, chars.get(at + 1)) {
        ('$', Some('(')) => Some((2, ')', false)),
        ('$', Some('{')) => Some((2, '}', quoted)),
        ('$', Some('[')) => Some((2, ']', false)),
        ('`', _) => Some((1, '`', false)),
        ('"', _) if !quoted => Some((1, '"', true)),
        ('(', _) if !quoted => Some((1, ')', false)),
        ('[', _) if !quoted => Some((1, ']', false)),
        _ => None,
    }
}

fn single_quote_end(chars: &[char], at: usize) -> usize {
    let before = chars.get(..at).unwrap_or_default();
    let ansi = before.split_last().is_some_and(|(last, earlier)| {
        let escapes = earlier.iter().rev().take_while(|ch| **ch == '\\').count();
        *last == '$' && escapes % 2 == 0
    });
    let mut end = at + 1;
    while let Some(ch) = chars.get(end) {
        end += match ch {
            '\'' => return end + 1,
            '\\' if ansi => 2,
            _ => 1,
        };
    }
    end
}

fn closing(chars: &[char], from: usize, close: char, quoted: bool) -> Option<usize> {
    let mut open = vec![(close, quoted)];
    let mut at = from;
    loop {
        let ch = *chars.get(at)?;
        let &(expected, literal) = open.last()?;
        if ch == expected {
            let _closed = open.pop();
            if open.is_empty() {
                return Some(at);
            }
            at += 1;
        } else if ch == '\\' {
            at += 2;
        } else if ch == '\'' && !literal {
            at = single_quote_end(chars, at);
        } else if let Some((width, inner_close, inner_quoted)) = opened(chars, at, literal) {
            open.push((inner_close, inner_quoted));
            at += width;
        } else {
            at += 1;
        }
    }
}

fn element_end(chars: &[char], at: usize) -> usize {
    match chars.get(at) {
        Some('\\') => at + 2,
        Some('\'') => single_quote_end(chars, at),
        _ => {
            opened(chars, at, false)
                .and_then(|(width, close, quoted)| closing(chars, at + width, close, quoted))
                .unwrap_or(at)
                + 1
        }
    }
}

fn operator(chars: &[char], at: usize) -> Option<usize> {
    OPERATORS
        .iter()
        .find(|name| {
            name.chars()
                .enumerate()
                .all(|(offset, ch)| chars.get(at + offset) == Some(&ch))
        })
        .map(|name| name.len())
}

fn has_top_level_comma(chars: &[char]) -> bool {
    let mut at = 0;
    while let Some(ch) = chars.get(at) {
        if *ch == ',' {
            return true;
        }
        at = element_end(chars, at);
    }
    false
}

fn drops_parentheses(chars: &[char], whole: bool) -> bool {
    let blank = |from: usize, to: usize| {
        chars
            .get(from..to)
            .unwrap_or_default()
            .iter()
            .all(|ch| ch.is_whitespace())
    };
    let mut at = 0;
    while let Some(ch) = chars.get(at) {
        let end = element_end(chars, at);
        if *ch == '(' {
            let inside = chars.get(at + 1..end - 1).unwrap_or_default();
            let alone = whole && blank(0, at) && blank(end, chars.len());
            if alone || drops_parentheses(inside, true) {
                return true;
            }
        }
        at = end;
    }
    false
}

fn changes_spaces(chars: &[char], minify: bool) -> bool {
    let tight = minify || has_top_level_comma(chars);
    let spaces = |at: usize| {
        chars
            .get(at..)
            .unwrap_or_default()
            .iter()
            .take_while(|ch| ch.is_whitespace())
            .count()
    };
    let single = |at: usize, width: usize, depth: usize| {
        if tight && depth == 0 {
            width == 0
        } else {
            width == 1 && chars.get(at) == Some(&' ')
        }
    };
    let mut at = 0;
    let mut depth = 0_usize;
    let mut operand = false;
    while at < chars.len() {
        let gap = spaces(at);
        let next = at + gap;
        let Some(&ch) = chars.get(next) else {
            return gap > 0;
        };
        let doubled = matches!(ch, '+' | '-') && chars.get(next + 1) == Some(&ch);
        if operand && (ch == ')' || doubled) {
            if gap > 0 {
                return true;
            }
            depth = depth.saturating_sub(usize::from(ch == ')'));
            at = next + if doubled { 2 } else { 1 };
        } else if operand && ch == ',' {
            let after = next + 1;
            if gap > 0 || !single(after, spaces(after), depth) {
                return true;
            }
            operand = false;
            at = after + spaces(after);
        } else if operand {
            let Some(width) = operator(chars, next) else {
                return false;
            };
            let after = next + width;
            if !single(at, gap, depth) || !single(after, spaces(after), depth) {
                return true;
            }
            operand = false;
            at = after + spaces(after);
        } else if gap > 0 {
            return true;
        } else if doubled {
            at = next + 2;
        } else if matches!(ch, '+' | '-' | '~' | '(') {
            depth += usize::from(ch == '(');
            at = next + 1;
        } else if ch == '!' {
            let after = next + 1;
            if !single(after, spaces(after), depth) {
                return true;
            }
            at = after + spaces(after);
        } else {
            at = element_end(chars, next);
            while let Some(more) = chars.get(at)
                && !more.is_whitespace()
                && !matches!(more, ',' | '(' | ')')
                && operator(chars, at).is_none()
            {
                at = element_end(chars, at);
            }
            operand = true;
        }
    }
    false
}

impl Scan<'_> {
    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.at + offset).copied()
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.chars
            .get(from..to)
            .unwrap_or_default()
            .iter()
            .collect()
    }

    fn code(&mut self) -> Option<&mut Code> {
        match self.frames.last_mut() {
            Some(Frame::Code(code)) => Some(code),
            _ => None,
        }
    }

    fn push_word(&mut self, ch: char) {
        if let Some(code) = self.code() {
            code.word.push(ch);
        }
    }

    fn enter(&mut self, frame: Frame, width: usize) {
        self.push_word('$');
        self.frames.push(frame);
        self.at += width;
    }

    fn leave(&mut self, width: usize) {
        let _left = self.frames.pop();
        self.at += width;
    }

    fn learn(&mut self, name: &str, array: Array) {
        if is_name(name) {
            let known = self.arrays.entry(name.to_owned()).or_insert(array);
            if array == Array::Associative {
                *known = array;
            }
        }
    }

    fn end_word(&mut self) {
        let Some(code) = self.code() else {
            return;
        };
        let word = core::mem::take(&mut code.word);
        if word.is_empty() || core::mem::take(&mut code.redirects) {
            return;
        }
        if code.literal {
            if !word.starts_with("$=") && !word.starts_with("$+=") {
                let filled = self.literal_name();
                self.learn(&filled, Array::Indexed);
            }
            return;
        }
        let name = word.split(['=', '[', '+']).next().unwrap_or_default();
        let mut array = None;
        match &mut code.head {
            Head::Start if BEFORE_COMMAND.contains(&word.as_str()) => {}
            Head::Start
                if word.contains('=') && is_name(name.strip_suffix('$').unwrap_or(name)) => {}
            head @ Head::Start => {
                *head = match word.as_str() {
                    declare if DECLARES.contains(&declare) => Head::Declares(None),
                    "mapfile" | "readarray" => Head::Fills,
                    "function" => Head::Named,
                    "let" => Head::Lets,
                    "read" => Head::Reads(false),
                    "[[" => Head::Tests,
                    _ => Head::Other,
                };
                match word.as_str() {
                    "case" => code.cases += 1,
                    "esac" => code.cases = code.cases.saturating_sub(1),
                    _ => {}
                }
            }
            Head::Declares(kind) => {
                if let Some(options) = word.strip_prefix('-') {
                    if options.contains('A') {
                        *kind = Some(Array::Associative);
                    } else if options.contains('a') {
                        *kind = Some(Array::Indexed);
                    }
                } else {
                    array = *kind;
                }
            }
            Head::Fills => array = Some(Array::Indexed),
            Head::Reads(filled) => {
                if let Some(options) = word.strip_prefix('-') {
                    *filled = options.ends_with('a');
                } else if core::mem::take(filled) {
                    array = Some(Array::Indexed);
                }
            }
            head @ Head::Named => *head = Head::Start,
            head @ Head::Tests if word == "]]" => *head = Head::Other,
            Head::Lets | Head::Other | Head::Tests => {}
        }
        if let Some(kind) = array {
            self.learn(name, kind);
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        if let Some(code) = self.code()
            && code.head != Head::Tests
        {
            code.head = Head::Start;
        }
    }

    fn step(&mut self) {
        let Some(ch) = self.peek(0) else {
            return;
        };
        if self.ends_heredoc() {
            return;
        }
        match (ch, self.peek(1)) {
            ('\\', Some('\n')) => self.at += 2,
            ('\\', Some('\r')) if self.peek(2) == Some('\n') => self.at += 3,
            ('\\', _) => {
                self.push_word('$');
                self.at += 2;
            }
            ('$', Some('(')) if self.peek(2) == Some('(') => {
                self.enter(Frame::Arithmetic(0), 3);
            }
            ('$', Some('(')) => self.enter(Frame::Code(Code::new(Some(')'), false)), 2),
            ('$', Some('{')) => self.enter_expansion(),
            ('$', Some('[')) => self.enter(Frame::Subscript, 2),
            ('`', _) => {
                if self.code().is_some_and(|code| code.close == Some('`')) {
                    self.end_word();
                    self.leave(1);
                } else {
                    self.enter(Frame::Code(Code::new(Some('`'), false)), 1);
                }
            }
            ('"', _) if matches!(self.frames.last(), Some(Frame::Double)) => self.leave(1),
            ('"', _) if !matches!(self.frames.last(), Some(Frame::Heredoc(_))) => {
                self.enter(Frame::Double, 1);
            }
            ('\'', _) if self.quotes_singly() => {
                self.push_word('$');
                self.at = single_quote_end(self.chars, self.at);
            }
            _ => self.step_in_frame(ch),
        }
    }

    fn quotes_singly(&self) -> bool {
        match self.frames.last() {
            Some(Frame::Code(_) | Frame::Arithmetic(_) | Frame::Subscript) => true,
            Some(Frame::Expansion { operation, quoted }) => {
                !quoted || *operation != Operation::Default
            }
            Some(Frame::Double | Frame::Heredoc(_)) | None => false,
        }
    }

    fn step_in_frame(&mut self, ch: char) {
        match self.frames.last_mut() {
            Some(Frame::Code(_)) => self.step_in_code(ch),
            Some(Frame::Arithmetic(depth)) => match ch {
                '(' => {
                    *depth += 1;
                    self.at += 1;
                }
                ')' if *depth > 0 => {
                    *depth -= 1;
                    self.at += 1;
                }
                ')' => self.leave(2),
                '[' => self.enter_subscript(true),
                _ => self.at += 1,
            },
            Some(Frame::Subscript) => match ch {
                ']' => self.leave(1),
                '[' => self.enter_subscript(true),
                _ => self.at += 1,
            },
            Some(Frame::Expansion { operation, .. }) => {
                if ch == '}' {
                    self.leave(1);
                    return;
                }
                if *operation == Operation::Unread {
                    let after = self.chars.get(self.at + 1);
                    *operation = match ch {
                        '-' | '=' | '+' | '?' => Operation::Default,
                        ':' if matches!(after, Some('-' | '=' | '+' | '?')) => Operation::Default,
                        ':' => Operation::Slice,
                        _ => Operation::Pattern,
                    };
                }
                if ch == '[' && *operation == Operation::Slice {
                    self.enter_subscript(true);
                } else {
                    self.at += 1;
                }
            }
            Some(Frame::Double | Frame::Heredoc(_)) | None => self.at += 1,
        }
    }

    fn enter_expansion(&mut self) {
        let quoted = matches!(
            self.frames.last(),
            Some(Frame::Double | Frame::Heredoc(_) | Frame::Expansion { quoted: true, .. })
        );
        self.enter(
            Frame::Expansion {
                operation: Operation::Unread,
                quoted,
            },
            2,
        );
        if matches!(self.peek(0), Some('#' | '!')) && self.peek(1).is_some_and(in_name) {
            self.at += 1;
        }
        while self.peek(0).is_some_and(in_name) {
            self.at += 1;
        }
        if self.peek(0) == Some('[') {
            self.enter_subscript(true);
        }
    }

    fn enter_subscript(&mut self, arithmetic: bool) {
        if arithmetic {
            let before = self.chars.get(..self.at).unwrap_or_default();
            let width = before.iter().rev().take_while(|ch| in_name(**ch)).count();
            let start = self.at - width;
            let name = self.slice(start, self.at);
            let expanded = start
                .checked_sub(1)
                .is_some_and(|at| self.chars.get(at) == Some(&'$'));
            if is_name(&name) && !expanded {
                self.check(name, start, false);
            }
        }
        self.enter(Frame::Subscript, 1);
    }

    fn check(&mut self, name: String, start: usize, element: bool) {
        let Some(end) = closing(self.chars, self.at + 1, ']', false) else {
            return;
        };
        let inside = self.chars.get(self.at + 1..end).unwrap_or_default();
        let change = self.styles.iter().find_map(|style| {
            if changes_spaces(inside, style.minify) {
                Some(if style.minify {
                    Change::TightSpaces
                } else {
                    Change::Spaces
                })
            } else {
                (style.simplify && drops_parentheses(inside, !element))
                    .then_some(Change::Parentheses)
            }
        });
        if let Some(change) = change {
            self.rewritten.push(Subscript {
                change,
                name,
                start,
                text: inside.iter().collect(),
            });
        }
    }

    fn assigns(&self) -> bool {
        closing(self.chars, self.at + 1, ']', false).is_some_and(|end| {
            let next = self.chars.get(end + 1);
            next == Some(&'=') || (next == Some(&'+') && self.chars.get(end + 2) == Some(&'='))
        })
    }

    fn step_in_code(&mut self, ch: char) {
        let next = self.peek(1);
        if ch == ')' && self.code().is_some_and(|code| code.word == "esac") {
            self.end_word();
        }
        let Some(code) = self.code() else {
            return;
        };
        let at_word_start = code.word.is_empty();
        let head = code.head;
        let literal = code.literal;
        let closes = code.close == Some(ch) && code.cases == 0;
        let in_test = head == Head::Tests && code.word != "]]";
        let comment_end = code.close.filter(|close| *close == '`').unwrap_or('\n');
        match ch {
            '#' if at_word_start => {
                while self
                    .peek(0)
                    .is_some_and(|other| other != '\n' && other != comment_end)
                {
                    self.at += 1;
                }
            }
            '\n' => {
                self.end_line();
            }
            _ if ch.is_whitespace() => {
                self.end_word();
                self.at += 1;
            }
            _ if in_test => {
                self.push_word(ch);
                self.at += 1;
            }
            ')' if closes => {
                self.end_word();
                self.leave(1);
                if literal {
                    self.push_word('$');
                } else if let Some(outer) = self.code()
                    && outer.word.is_empty()
                {
                    outer.head = Head::Start;
                }
            }
            '(' if next == Some('(') && at_word_start && !literal => {
                self.enter(Frame::Arithmetic(0), 2);
            }
            '(' => self.enter_parentheses(),
            '<' | '>' if next == Some('(') => {
                self.enter(Frame::Code(Code::new(Some(')'), false)), 2);
            }
            '<' if next == Some('<') && self.peek(2) != Some('<') => {
                self.end_descriptor();
                self.read_heredoc();
            }
            '<' | '>' => self.redirect(),
            '&' if next == Some('>') => self.redirect(),
            ';' | '&' | '|' | ')' => {
                self.end_command();
                self.at += 1;
            }
            '[' if literal && at_word_start && self.assigns() => {
                let array = self.literal_name();
                self.check(array, self.at, true);
                self.enter_subscript(false);
            }
            '[' if head == Head::Lets => self.enter_subscript(true),
            '[' if !literal
                && matches!(head, Head::Start | Head::Declares(_))
                && self.word_is_name()
                && self.assigns() =>
            {
                self.enter_subscript(true);
            }
            _ => {
                self.push_word(ch);
                self.at += 1;
            }
        }
    }

    fn redirect(&mut self) {
        self.end_descriptor();
        while matches!(self.peek(0), Some('<' | '>' | '&' | '|')) && self.peek(1) != Some('(') {
            self.at += 1;
        }
        if let Some(code) = self.code() {
            code.redirects = true;
        }
    }

    fn end_descriptor(&mut self) {
        if let Some(code) = self.code() {
            let named = code
                .word
                .strip_prefix('{')
                .and_then(|word| word.strip_suffix('}'))
                .is_some_and(is_name);
            if named || code.word.chars().all(|ch| ch.is_ascii_digit()) {
                code.word.clear();
            }
        }
        self.end_word();
    }

    fn word_is_name(&mut self) -> bool {
        self.code().is_some_and(|code| is_name(&code.word))
    }

    fn literal_name(&self) -> String {
        self.frames
            .iter()
            .rev()
            .nth(1)
            .and_then(|frame| match frame {
                Frame::Code(outer) => outer.word.split(['=', '+']).next(),
                _ => None,
            })
            .unwrap_or_default()
            .to_owned()
    }

    fn enter_parentheses(&mut self) {
        let word = self
            .code()
            .map_or_else(String::new, |code| code.word.clone());
        let name = word
            .strip_suffix('=')
            .map(|left| left.strip_suffix('+').unwrap_or(left))
            .filter(|left| is_name(left));
        if name.is_none() {
            self.end_word();
        }
        self.frames
            .push(Frame::Code(Code::new(Some(')'), name.is_some())));
        self.at += 1;
    }

    fn read_heredoc(&mut self) {
        self.at += 2;
        let strip = self.peek(0) == Some('-');
        if strip {
            self.at += 1;
        }
        while matches!(self.peek(0), Some(' ' | '\t')) {
            self.at += 1;
        }
        let mut expands = true;
        let mut quote = None;
        let mut tag = String::new();
        while let Some(ch) = self.peek(0)
            && ch != '\n'
            && (quote.is_some()
                || !(ch.is_whitespace() || matches!(ch, ';' | '&' | '|' | '(' | ')' | '<' | '>')))
        {
            if quote == Some(ch) {
                quote = None;
            } else if quote.is_none() && matches!(ch, '\'' | '"' | '\\') {
                expands = false;
                quote = Some(ch).filter(|open| *open != '\\');
            } else {
                tag.push(ch);
            }
            self.at += 1;
        }
        self.heredocs.push_back(Heredoc {
            expands,
            strip,
            tag,
        });
    }

    fn end_line(&mut self) {
        if self.code().is_some_and(|code| code.literal) {
            self.end_word();
        } else {
            self.end_command();
        }
        self.at += 1;
        self.enter_heredoc();
    }

    fn enter_heredoc(&mut self) {
        while let Some(heredoc) = self.heredocs.pop_front() {
            if heredoc.expands {
                self.frames.push(Frame::Heredoc(heredoc));
                return;
            }
            while self.at < self.chars.len() {
                let (line, next) = self.line();
                self.at = next;
                if heredoc.is_end(&line) {
                    break;
                }
            }
        }
    }

    fn line(&self) -> (String, usize) {
        let rest = self.chars.get(self.at..).unwrap_or_default();
        let width = rest.iter().take_while(|ch| **ch != '\n').count();
        (self.slice(self.at, self.at + width), self.at + width + 1)
    }

    fn ends_heredoc(&mut self) -> bool {
        let Some(Frame::Heredoc(heredoc)) = self.frames.last() else {
            return false;
        };
        let line_start = self
            .at
            .checked_sub(1)
            .is_none_or(|before| self.chars.get(before) == Some(&'\n'));
        if !line_start {
            return false;
        }
        let (line, next) = self.line();
        if !heredoc.is_end(&line) {
            return false;
        }
        let _left = self.frames.pop();
        self.at = next;
        self.enter_heredoc();
        true
    }
}

impl Heredoc {
    fn is_end(&self, line: &str) -> bool {
        let text = line.strip_suffix('\r').unwrap_or(line);
        let shown = if self.strip {
            text.trim_start_matches('\t')
        } else {
            text
        };
        shown == self.tag
    }
}

#[cfg(test)]
mod tests {
    use super::rewritten_keys;
    use crate::shfmt_styles::shfmt_styles;

    fn found(script: &str) -> Vec<(u64, u64)> {
        rewritten_keys(script.as_bytes(), &shfmt_styles(""))
            .into_iter()
            .map(|problem| (problem.line, problem.column))
            .collect()
    }

    fn reported(line: &str) -> bool {
        !found(&format!("declare -A given\n{line}\n")).is_empty()
    }

    #[test]
    fn a_dashed_key_is_reported_wherever_shfmt_reads_arithmetic() {
        for line in [
            "echo ${given[match-head-commit]-${head}}",
            "echo \"${given[match-head-commit]}\"",
            "echo \"${#given[a-b]}\"",
            "echo \"${!given[a-b]}\"",
            "echo \"$(printf %s \"${given[a-b]}\")\"",
            "echo \"`printf %s ${given[a-b]}`\"",
            "given[a-b]=1",
            "given[a-b]+=1",
            "if given[a-b]=1; then :; fi",
            "declare given[a-b]=1",
            "given=([a-b]=1)",
            "given+=(\n  [x]=1\n  [a-b]=1\n)",
            "echo $((given[a-b] + 1))",
            "((given[a-b]++))",
            "let x=given[a-b]",
            "echo ${x:given[a-b]:1}",
            "echo ${x[given[a-b]]}",
            "cat <<EOF\n${given[a-b]}\nEOF",
            "cat <<-EOF\n\tx\n\tEOF\necho ${given[a-b]}",
            "echo 'it' \"it's\" ${given[a-b]}",
            "echo \"${x:-it's}\" ${given[a-b]} \"it's\"",
            "echo \"$(case $x in a) echo b ;; esac)\" ${given[a-b]}",
            "echo $'it\\'s' ${given[a-b]}",
            "echo \\$'a\\' ${given[a-b]}",
            "[[ -n $x ]] && \\\n  given[a-b]=1",
            "[[ -n $x ]] && \\\ngiven[a-b]=1",
            "[[ -n $x ]] && \\\r\n  given[a-b]=1",
            "true && \\\n  declare given[a-b]=1",
            "x=\"$(case $x in\n  a) echo b ;;\nesac)\"\ngiven[a-b]=1",
            "given[c]=1 given[a-b]=2",
            ">f given[a-b]=1",
            "> f given[a-b]=1",
            ">>f 2>&1 given[a-b]=1",
            "2>f <\"$x\" given[a-b]=1",
            "&>f given[a-b]=1",
            "<<<x given[a-b]=1",
            "<<EOF given[a-b]=1\nx\nEOF",
            "< <(x) given[a-b]=1",
            "{fd}<>f given[a-b]=1",
            "x=1 >|f$x given[a-b]=1",
            ">f; given[a-b]=1",
            "function put { given[a-b]=1; }",
            "function put() { given[a-b]=1; }",
            "[[ $x =~ ^(#|;) ]] || given[a-b]=1",
            "[[ $x =~ (a|#) && ($y) ]]; given[a-b]=1",
            "x=$([[ ($x) ]]) given[a-b]=1",
            "echo `x # note` ${given[a-b]}",
            "cat <<'END OF'\nx\nEND OF\ngiven[a-b]=1",
        ] {
            assert!(reported(line), "{line}");
        }
    }

    #[test]
    fn text_that_shfmt_leaves_alone_is_not_reported() {
        for line in [
            "echo '${given[a-b]}'",
            "# ${given[a-b]}",
            "echo \\${given[a-b]}",
            "echo given[a-b] given[a-b]=1",
            "read -r given[a-b]",
            "unset given[a-b] 'given[c-d]'",
            "[[ -v given[a-b] ]]",
            "rm x[a-b]",
            "echo ${x#given[a-b]}",
            "cat <<'EOF'\n${given[a-b]}\nEOF",
            "case $x in [a-b]) ;; esac",
            ">f echo given[a-b]=1",
            "echo >f given[a-b]=1",
            "echo <(x) given[a-b]=1",
        ] {
            assert!(!reported(line), "{line}");
        }
    }

    #[test]
    fn only_a_key_that_shfmt_respaces_is_reported() {
        for key in [
            "a-b", "a/b", "a+b", "a%b", "a=b", "a==b", "a<<b", "a?b:c", "!a", " a ", "- a", "~ a",
            "a ++", "a  - b", "a -b", "(a-b)", "( a )", "$x-b", "${x}-b", "$(x)-1", "\"a\"-b",
            "a, b", "a+-b", "é-b", "(a-b),c", "(a,b)",
        ] {
            assert!(reported(&format!("echo ${{given[{key}]}}")), "{key}");
        }
        for key in [
            "a",
            "@",
            "*",
            "$x",
            "$x$y",
            "'a-b'",
            "\"a-b\"",
            "a\\-b",
            "a\"-\"b",
            "a - b",
            "-1",
            "-n",
            "a--",
            "++a",
            "! a",
            "~a",
            "a,b",
            "a,b-c",
            "(a - b),c",
            "(a, b)",
            "(a - b)",
            "a ? b : c",
            "a - -b",
            "a - $((b-c))",
            "10#08",
            "$((a-b))",
        ] {
            assert!(!reported(&format!("echo ${{given[{key}]}}")), "{key}");
        }
    }

    #[test]
    fn the_users_shfmt_config_decides_which_keys_change() {
        for (config, changed, kept) in [
            (
                "[*]\nsimplify = true\n",
                ["(a)", "((a))", "(a - b)", "a - ((b))", "a-b", "(a, b)"].as_slice(),
                [
                    "a",
                    "a - b",
                    "(a) - b",
                    "(a),c",
                    "a - (b - c)",
                    "$((1))",
                    "'(a)'",
                ]
                .as_slice(),
            ),
            (
                "[*]\nminify = true\n",
                &["a - b", "! a", "(a)", "a-(b-c)", "a ? b : c", "a-((b))"],
                &[
                    "a-b",
                    "!a",
                    "a,b",
                    "a-(b - c)",
                    "a?b:c",
                    "(a - b),c",
                    "\"a - b\"",
                ],
            ),
            (
                "[*.sh]\nminify = true\n",
                &["a-b", "a - b", "(a)"],
                &["a", "a,b", "'a-b'"],
            ),
        ] {
            let styles = shfmt_styles(config);
            let reported = |key: &str| {
                let script = format!("declare -A given\necho ${{given[{key}]}}\n");
                !rewritten_keys(script.as_bytes(), &styles).is_empty()
            };
            for key in changed {
                assert!(reported(key), "{config} {key}");
            }
            for key in kept {
                assert!(!reported(key), "{config} {key}");
            }
        }
        let simplify = shfmt_styles("[*]\nsimplify = true\n");
        assert_eq!(
            rewritten_keys(b"declare -A given=([(a)]=1)\n", &simplify),
            Vec::new()
        );
    }

    #[test]
    fn an_indexed_array_is_not_reported() {
        for before in [
            "declare -a list",
            "local -ra list=(a)",
            "list=(a b)",
            "list+=(\"$x\")",
            "mapfile -t list < f",
            "readarray list",
            "read -ra list",
            "while read -r -a list; do :; done",
            "[[ -n $x ]] && \\\n  read -ra list <<<\"$x\"",
            "list=(\n  # [x]=1\n  a\n)",
        ] {
            assert_eq!(
                found(&format!("{before}\necho ${{list[i-1]}}\n")),
                Vec::new(),
                "{before}"
            );
        }
        assert_eq!(found("echo ${BASH_SOURCE[i-1]}\n"), Vec::new());
    }

    #[test]
    fn a_declaration_after_the_use_counts() {
        assert_eq!(
            found("f() { echo ${m[a-b]}; }\ndeclare -gA m=()\n"),
            [(1, 14)]
        );
        assert_eq!(found("f() { echo ${m[a-b]}; }\nm=(1 2)\n"), Vec::new());
    }

    #[test]
    fn a_literal_without_a_plain_element_does_not_make_an_array_indexed() {
        for literal in ["m=()", "m=([x]=1)", "m+=(\n  # keys\n  [x]=1\n)"] {
            assert_eq!(
                found(&format!("{literal}\necho; m[a-b]=1\n")).len(),
                1,
                "{literal}"
            );
        }
    }

    #[test]
    fn an_array_that_no_line_declares_is_reported_with_both_ways_out() {
        let problems = rewritten_keys("é; echo ${m[a-b]}\n".as_bytes(), &shfmt_styles(""));
        let [problem] = problems.as_slice() else {
            panic!("{problems:?}");
        };
        assert_eq!((problem.line, problem.column), (1, 11));
        assert!(problem.message.contains("m[a-b]"), "{problem:?}");
        assert!(problem.message.contains("declare -a m"), "{problem:?}");
    }

    #[test]
    fn unfinished_text_ends_the_scan() {
        for script in [
            "${a[b-",
            "a[",
            "$((a[b-c",
            "'",
            "\"${x[",
            "<<EOF\n${a[",
            "\\",
            "$'\\",
        ] {
            assert_eq!(found(script), Vec::new(), "{script}");
        }
        assert_eq!(found(&"[".repeat(10_000)), Vec::new());
    }
}
