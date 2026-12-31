use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Token<'a> {
    Number(&'a str),
    Punct(char),
    Text(&'a str),
    Word(&'a str),
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct BuildOptions {
    pub(crate) declarations: BTreeMap<String, Vec<String>>,
    pub(crate) unread: Vec<String>,
}

#[derive(Default)]
struct Reader<'a> {
    defaults: BTreeMap<&'a str, String>,
    modules: BTreeMap<&'a str, &'a str>,
    steps: Vec<Vec<(&'a str, Option<String>)>>,
    named: BTreeMap<&'a str, usize>,
    attached: Vec<(&'a str, &'a str, usize)>,
}

pub(crate) fn read(source: &str, root: &str) -> BuildOptions {
    let tokens = tokenize(source);
    let mut reader = Reader::default();
    for at in 0..tokens.len() {
        let rest = tokens.get(at..).unwrap_or_default();
        match rest {
            [
                Token::Word("const" | "var"),
                Token::Word(name),
                Token::Punct('='),
                value @ ..,
            ] => reader.declare(name, until_end(value)),
            [
                Token::Word(receiver),
                Token::Punct('.'),
                Token::Word(method @ ("addOption" | "addOptions")),
                Token::Punct('('),
                arguments @ ..,
            ] => reader.call(receiver, method, &split(arguments)),
            _ => {}
        }
    }
    reader.options_of(root)
}

impl<'a> Reader<'a> {
    fn declare(&mut self, name: &'a str, value: &[Token<'a>]) {
        let _unused1 = self.named.remove(name);
        let _unused2 = self.modules.remove(name);
        let _unused3 = self.defaults.remove(name);
        match value {
            [
                Token::Word(_),
                Token::Punct('.'),
                Token::Word("addOptions"),
                Token::Punct('('),
                Token::Punct(')'),
            ] => {
                let _unused4 = self.named.insert(name, self.steps.len());
                self.steps.push(Vec::new());
            }
            [
                Token::Word(_),
                Token::Punct('.'),
                Token::Word("addModule" | "createModule"),
                ..,
            ] => {
                if let Some(root) = root_source_file(value) {
                    let _unused5 = self.modules.insert(name, root);
                }
            }
            _ => {
                if let Some(literal) = self.constant(value) {
                    let _unused6 = self.defaults.insert(name, literal);
                }
            }
        }
    }

    fn call(&mut self, receiver: &str, method: &str, arguments: &[&[Token<'a>]]) {
        match (method, arguments) {
            ("addOption", [kind, [Token::Text(quoted)], value]) => {
                let declaration = self
                    .constant(value)
                    .zip(builtin(kind))
                    .map(|(value, kind)| format!("{}: {kind} = {value}", unquote(quoted)));
                if let Some(step) = self
                    .named
                    .get(receiver)
                    .and_then(|step| self.steps.get_mut(*step))
                {
                    step.push((unquote(quoted), declaration));
                }
            }
            ("addOptions", [[Token::Text(import)], [Token::Word(options)]]) => {
                if let (Some(root), Some(step)) =
                    (self.modules.get(receiver), self.named.get(options))
                {
                    self.attached.push((root, unquote(import), *step));
                }
            }
            _ => {}
        }
    }

    fn constant(&self, value: &[Token<'a>]) -> Option<String> {
        match value {
            [Token::Word(word @ ("true" | "false" | "null"))] => Some((*word).to_owned()),
            [Token::Number(text) | Token::Text(text)] => Some((*text).to_owned()),
            [Token::Punct('-'), Token::Number(number)] => Some(format!("-{number}")),
            [Token::Word(name)] => self.defaults.get(name).cloned(),
            [
                Token::Word(_),
                Token::Punct('.'),
                Token::Word("option"),
                Token::Punct('('),
                arguments @ ..,
            ] => {
                let close = closing(arguments)?;
                match arguments.get(close.checked_add(1)?..)? {
                    [] => Some("null".to_owned()),
                    [Token::Word("orelse"), fallback @ ..] => self.constant(fallback),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn options_of(&self, root: &str) -> BuildOptions {
        let mut found = BuildOptions::default();
        for (module, import, step) in &self.attached {
            if *module != root {
                continue;
            }
            let declarations = found.declarations.entry((*import).to_owned()).or_default();
            for (name, declaration) in self.steps.get(*step).into_iter().flatten() {
                let prefix = format!("{name}:");
                declarations.retain(|written: &String| !written.starts_with(&prefix));
                match declaration {
                    Some(declaration) => declarations.push(declaration.clone()),
                    None => found.unread.push(format!("{import}.{name}")),
                }
            }
        }
        found
    }
}

fn root_source_file<'a>(value: &[Token<'a>]) -> Option<&'a str> {
    value.windows(8).find_map(|window| match window {
        [
            Token::Word("root_source_file"),
            Token::Punct('='),
            Token::Word(_),
            Token::Punct('.'),
            Token::Word("path"),
            Token::Punct('('),
            Token::Text(path),
            Token::Punct(')'),
        ] => Some(unquote(path)),
        _ => None,
    })
}

fn builtin(kind: &[Token<'_>]) -> Option<String> {
    match kind {
        [Token::Word(word)] if is_primitive(word) => Some((*word).to_owned()),
        [
            Token::Punct('['),
            Token::Punct(']'),
            Token::Word("const"),
            Token::Word("u8"),
        ] => Some("[]const u8".to_owned()),
        [Token::Punct('?'), inner @ ..] => builtin(inner).map(|inner| format!("?{inner}")),
        _ => None,
    }
}

fn is_primitive(word: &str) -> bool {
    let sized = word
        .strip_prefix(['f', 'i', 'u'])
        .is_some_and(|bits| !bits.is_empty() && bits.chars().all(|digit| digit.is_ascii_digit()));
    sized || matches!(word, "bool" | "isize" | "usize")
}

fn unquote(quoted: &str) -> &str {
    quoted
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(quoted)
}

fn depth_change(token: Token<'_>) -> i32 {
    match token {
        Token::Punct('(' | '[' | '{') => 1,
        Token::Punct(')' | ']' | '}') => -1,
        _ => 0,
    }
}

fn closing(tokens: &[Token<'_>]) -> Option<usize> {
    let mut depth = 0i32;
    tokens.iter().position(|token| {
        depth = depth.saturating_add(depth_change(*token));
        depth < 0i32
    })
}

fn until_end<'s, 'a>(tokens: &'s [Token<'a>]) -> &'s [Token<'a>] {
    let mut depth = 0i32;
    let end = tokens.iter().position(|token| {
        depth = depth.saturating_add(depth_change(*token));
        depth == 0i32 && *token == Token::Punct(';')
    });
    end.and_then(|end| tokens.get(..end)).unwrap_or(tokens)
}

fn split<'s, 'a>(tokens: &'s [Token<'a>]) -> Vec<&'s [Token<'a>]> {
    let mut arguments = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (at, token) in tokens.iter().enumerate() {
        depth = depth.saturating_add(depth_change(*token));
        let closed = depth < 0i32;
        if closed || (depth == 0i32 && *token == Token::Punct(',')) {
            if let Some(argument) = tokens.get(start..at).filter(|found| !found.is_empty()) {
                arguments.push(argument);
            }
            start = at.saturating_add(1);
        }
        if closed {
            break;
        }
    }
    arguments
}

fn tokenize(source: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = source.trim_start();
    while let Some(first) = rest.chars().next() {
        if rest.starts_with("//") {
            rest = rest
                .find('\n')
                .and_then(|end| rest.get(end..))
                .unwrap_or("")
                .trim_start();
            continue;
        }
        let length = if first == '"' || first == '\'' {
            quoted_length(rest, first)
        } else if first.is_ascii_alphanumeric() || first == '_' || first == '@' {
            let number = first.is_ascii_digit();
            rest.char_indices()
                .skip(1)
                .find(|(_, next)| {
                    !(next.is_ascii_alphanumeric() || *next == '_' || (number && *next == '.'))
                })
                .map_or(rest.len(), |(at, _)| at)
        } else {
            first.len_utf8()
        };
        let (text, after) = rest.split_at_checked(length).unwrap_or((rest, ""));
        tokens.push(match first {
            '"' => Token::Text(text),
            '\'' | '0'..='9' => Token::Number(text),
            '@' | '_' | 'a'..='z' | 'A'..='Z' => Token::Word(text),
            other => Token::Punct(other),
        });
        rest = after.trim_start();
    }
    tokens
}

fn quoted_length(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, next) in rest.char_indices().skip(1) {
        if !escaped && next == quote {
            return at.saturating_add(1);
        }
        escaped = !escaped && next == '\\';
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::read;

    const MODULE: &str = "pub fn build(b: *std.Build) void {
    // const options = b.addOptions();
    const demo = b.addModule(\"demo\", .{ .root_source_file = b.path(\"src/demo.zig\") });
";

    fn declarations(script: &str) -> Vec<String> {
        read(&format!("{MODULE}{script}\n}}\n"), "src/demo.zig")
            .declarations
            .remove("build")
            .unwrap_or_default()
    }

    #[test]
    fn literals_and_command_line_defaults_are_read() {
        let script =
            "const blocking = b.option(bool, \"blocking\", \"Block (or not);\") orelse true;
    const options = b.addOptions();
    demo.addOptions(\"build\", options);
    options.addOption(bool, \"debug\", false);
    options.addOption([]const u8, \"greeting\", \"a\\\"b;\");
    options.addOption(?u32, \"limit\", null);
    options.addOption(i8, \"low\", -1);
    options.addOption(bool, \"blocking\", blocking);
    options.addOption(?[]const u8, \"name\", b.option([]const u8, \"name\", \"Name\"));";
        assert_eq!(
            declarations(script),
            [
                "debug: bool = false",
                "greeting: []const u8 = \"a\\\"b;\"",
                "limit: ?u32 = null",
                "low: i8 = -1",
                "blocking: bool = true",
                "name: ?[]const u8 = null",
            ]
        );
    }

    #[test]
    fn options_of_tests_and_computed_values_are_left_out() {
        let script = "{
        const options = b.addOptions();
        options.addOption(bool, \"kept\", true);
        options.addOption(bool, \"computed\", target.result.os.tag == .windows);
        options.addOption(Mode, \"mode\", .fast);
        demo.addOptions(\"build\", options);
    }
    const tests = b.addTest(.{ .root_module = demo });
    const options = b.addOptions();
    options.addOption(bool, \"kept\", false);
    tests.root_module.addOptions(\"build\", options);";
        let found = read(&format!("{MODULE}{script}\n}}\n"), "src/demo.zig");
        assert_eq!(found.declarations["build"], ["kept: bool = true"]);
        assert_eq!(found.unread, ["build.computed", "build.mode"]);
    }

    #[test]
    fn another_root_gets_nothing() {
        let script = "const options = b.addOptions();
    demo.addOptions(\"build\", options);";
        let found = read(&format!("{MODULE}{script}\n}}\n"), "src/other.zig");
        assert!(found.declarations.is_empty());
    }
}
