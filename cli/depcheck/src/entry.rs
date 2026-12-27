use alloc::collections::BTreeMap;
use dx_ecosystems::Language;

pub(crate) type Parse<'parse, T> = dyn Fn(&str) -> Option<BTreeMap<String, T>> + 'parse;

#[derive(Debug, PartialEq, Eq)]
pub enum Removal {
    Absent,
    Refused,
    Removed(String),
}

#[inline]
#[must_use]
pub fn entry_lines<T>(text: &str, name: &str, parse: &Parse<'_, T>) -> Vec<usize> {
    let mut renamed = format!("{name}x");
    while text.contains(&renamed) {
        renamed.push('x');
    }
    let mut lines: Vec<usize> = text
        .match_indices(name)
        .filter_map(|(at, _)| {
            let (before, rest) = text.split_at_checked(at)?;
            let after = rest.strip_prefix(name)?;
            if before.ends_with(is_name_char) || after.starts_with(is_name_char) {
                return None;
            }
            parse(&format!("{before}{renamed}{after}"))?
                .contains_key(&renamed)
                .then(|| before.matches('\n').count() + 1)
        })
        .collect();
    lines.dedup();
    lines
}

#[inline]
#[must_use]
pub fn remove_entry<T: PartialEq>(
    text: &str,
    name: &str,
    language: Language,
    parse: &Parse<'_, T>,
) -> Removal {
    let Some(mut rest) = parse(text) else {
        return Removal::Refused;
    };
    if rest.remove(name).is_none() {
        return Removal::Absent;
    }
    let found = entry_lines(text, name, parse);
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    for at in found.iter().rev().map(|line| line - 1) {
        if !holds_one_entry(&lines, at, name, language) {
            return Removal::Refused;
        }
        let line = lines.remove(at);
        drop_trailing_comma(&mut lines, at, &line, language);
    }
    let left = lines.concat();
    if parse(&left) == Some(rest) {
        Removal::Removed(left)
    } else {
        Removal::Refused
    }
}

fn is_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-')
}

const fn comment_starts(language: Language) -> &'static [&'static str] {
    if matches!(language, Language::Erlang) {
        &["%"]
    } else if matches!(language, Language::Haskell | Language::Lua) {
        &["--"]
    } else if matches!(language, Language::Go | Language::Swift | Language::Zig) {
        &["//"]
    } else if matches!(language, Language::Csharp | Language::Fsharp) {
        &["<!--"]
    } else if matches!(language, Language::Dlang) {
        &["//", "#"]
    } else {
        &["#"]
    }
}

struct Code<'line> {
    plain: Vec<(usize, char)>,
    quoted: bool,
    text: &'line str,
}

fn code(line: &str, language: Language) -> Code<'_> {
    let mut plain = Vec::new();
    let mut quote = None;
    let mut escaped = false;
    for (at, ch) in line.char_indices() {
        let (before, rest) = line.split_at_checked(at).unwrap_or((line, ""));
        if let Some(open) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == open {
                quote = None;
            }
            continue;
        }
        if comment_starts(language)
            .iter()
            .any(|start| rest.starts_with(start))
        {
            return Code {
                plain,
                quoted: false,
                text: before.trim_end(),
            };
        }
        if matches!(ch, '"' | '\'') {
            quote = Some(ch);
        }
        plain.push((at, ch));
    }
    Code {
        plain,
        quoted: quote.is_some(),
        text: line.trim_end(),
    }
}

fn holds_one_entry(lines: &[String], at: usize, name: &str, language: Language) -> bool {
    let Some(line) = lines.get(at) else {
        return false;
    };
    let found = code(line, language);
    let body = found
        .text
        .trim_start_matches([' ', '\t', '-', ',', '@'])
        .trim_end();
    let Some((before, _)) = body.split_once(name) else {
        return false;
    };
    if matches!(language, Language::Csharp | Language::Fsharp) {
        return body.starts_with('<') && body.ends_with("/>") && body.matches('<').count() == 1;
    }
    let start = found.text.len() - body.len();
    if matches!(
        language,
        Language::Java | Language::Kotlin | Language::Scala
    ) {
        return !found.quoted && starts_statement(body) && is_single(&found.plain, start, language);
    }
    let opened = before.strip_prefix('{');
    if opened.unwrap_or(before).contains(['[', '{']) || opened.is_none() && before.contains('=') {
        return false;
    }
    let whole = match language {
        Language::Ansible => line.trim_start().starts_with('-') && !continues_below(lines, at),
        Language::Dart | Language::Haskell => !continues_below(lines, at),
        Language::Perl => starts_statement(body) && body.ends_with(';'),
        Language::Ruby => starts_statement(body) && !body.ends_with([',', '\\', '(', '>']),
        Language::Rust
        | Language::Python
        | Language::Js
        | Language::Ts
        | Language::Go
        | Language::Java
        | Language::Kotlin
        | Language::Scala
        | Language::Csharp
        | Language::Fsharp
        | Language::Cc
        | Language::Zig
        | Language::Julia
        | Language::Php
        | Language::Elixir
        | Language::Erlang
        | Language::Fortran
        | Language::Dlang
        | Language::Swift
        | Language::Powershell
        | Language::Lua
        | Language::Ocaml => true,
    };
    whole && !found.quoted && is_single(&found.plain, start, language)
}

fn is_single(plain: &[(usize, char)], start: usize, language: Language) -> bool {
    let commas_separate = !matches!(language, Language::Ruby | Language::Perl);
    let mut depth = 0_usize;
    let mut quotes = 0_usize;
    let mut separated = false;
    for &(_, ch) in plain.iter().filter(|&&(at, _)| at >= start) {
        if depth == 0 && (ch == ';' || ch == ',' && commas_separate) {
            separated = true;
            continue;
        }
        if separated && !ch.is_whitespace() {
            return false;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                let Some(outer) = depth.checked_sub(1) else {
                    return false;
                };
                depth = outer;
            }
            '"' if depth == 0 => quotes += 1,
            _ => {}
        }
    }
    depth == 0 && (language != Language::Ocaml || quotes <= 1)
}

fn starts_statement(body: &str) -> bool {
    body.starts_with(|ch: char| ch.is_ascii_alphabetic())
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn continues_below(lines: &[String], at: usize) -> bool {
    let next = lines
        .iter()
        .skip(at + 1)
        .find(|line| !line.trim().is_empty());
    match (lines.get(at), next) {
        (Some(line), Some(below)) => indent(below) > indent(line),
        _ => false,
    }
}

fn drop_trailing_comma(lines: &mut [String], at: usize, removed: &str, language: Language) {
    let closes = lines
        .iter()
        .skip(at)
        .map(|line| line.trim_start())
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.starts_with([']', '}', ')']));
    if !closes || code(removed, language).text.ends_with(',') {
        return;
    }
    let Some(previous) = lines
        .iter_mut()
        .take(at)
        .rev()
        .find(|line| !code(line, language).text.trim().is_empty())
    else {
        return;
    };
    if let Some(kept) = code(previous, language)
        .text
        .strip_suffix(',')
        .map(str::len)
    {
        let _comma = previous.remove(kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consistency::own_deps;
    use dx_ecosystems::Ecosystem;
    use std::path::Path;

    fn manifest(language: Language) -> &'static Path {
        Path::new(
            language
                .ecosystems()
                .first()
                .copied()
                .map_or("", Ecosystem::manifest_name),
        )
    }

    fn parse(language: Language, text: &str) -> Option<BTreeMap<String, crate::DepInfo>> {
        let deps = own_deps(language, manifest(language), text).ok()?;
        Some(
            deps.into_values()
                .map(|dep| (dep.raw.clone(), dep))
                .collect(),
        )
    }

    #[test]
    fn an_entry_is_found_where_it_is_declared() {
        let cases: [(Language, &str, &str, &[usize]); 5] = [
            (
                Language::Js,
                "semver",
                "{\"name\": \"semver\",\n\"dependencies\": {\n\"@types/semver\": \"7\",\n\"semver\": \"7\"},\n\"peerDependencies\": {\n\"semver\": \"7\"}}",
                &[4],
            ),
            (
                Language::Js,
                "react",
                "{\"dependencies\": {\n\"react\": \"18\"},\n\"devDependencies\": {\n\"react\": \"18\"}}",
                &[2, 4],
            ),
            (
                Language::Rust,
                "tokio",
                "# tokio\n[dependencies]\ntokio-util = \"1\"\ntokio.version = \"1\"\ntokio.optional = true\n\n[features]\ntokio = []\n",
                &[4, 5],
            ),
            (
                Language::Python,
                "requests",
                "[project]\ndependencies = [\n\"requests-mock\",\n\"requests[socks]>=2\",\n]\n",
                &[4],
            ),
            (Language::Go, "example.com/a", "module m\n", &[]),
        ];
        for (language, name, text, want) in cases {
            let found = entry_lines(text, name, &|changed| parse(language, changed));
            assert_eq!(found, want, "{text}");
        }
    }

    #[test]
    fn an_entry_on_its_own_line_is_removed() {
        for (language, name, before, after) in [
            (
                Language::Js,
                "react",
                "{\"dependencies\": {\n\"vue\": \"3\",\n\"react\": \"18\"\n},\n\"devDependencies\": {\n\"react\": \"18\"\n}}",
                "{\"dependencies\": {\n\"vue\": \"3\"\n},\n\"devDependencies\": {\n}}",
            ),
            (
                Language::Rust,
                "tokio",
                "[dependencies]\ntokio.version = \"1\"\ntokio.optional = true\nserde = { version = \"1\", optional = true }\n",
                "[dependencies]\nserde = { version = \"1\", optional = true }\n",
            ),
            (
                Language::Erlang,
                "cowlib",
                "{deps, [\n  {cowboy, \"2.0.0\"}, % http\n  {cowlib, \"2.0.0\"}\n]}.\n",
                "{deps, [\n  {cowboy, \"2.0.0\"} % http\n]}.\n",
            ),
            (
                Language::Ruby,
                "rake",
                "gem \"rack\"\ngem \"rake\", \"~> 13\", require: false\n",
                "gem \"rack\"\n",
            ),
            (
                Language::Perl,
                "Moo",
                "requires 'Moo', '2';\nrequires 'Mojo';\n",
                "requires 'Mojo';\n",
            ),
            (
                Language::Haskell,
                "text",
                "name: x\nlibrary\n  build-depends:\n      bytestring\n    , text >=1 && <3\n",
                "name: x\nlibrary\n  build-depends:\n      bytestring\n",
            ),
            (
                Language::Ansible,
                "a.b",
                "collections:\n  - name: a.b\n  - name: c.d\n    version: 1.0.0\n",
                "collections:\n  - name: c.d\n    version: 1.0.0\n",
            ),
            (
                Language::Ocaml,
                "fmt",
                "depends: [\n  \"dune\"\n  \"fmt\" {>= \"0.9\"}\n]\n",
                "depends: [\n  \"dune\"\n]\n",
            ),
            (
                Language::Dart,
                "http",
                "dependencies:\n  http: ^1.0.0\n  path: ^1.0.0\n",
                "dependencies:\n  path: ^1.0.0\n",
            ),
            (
                Language::Csharp,
                "Serilog",
                "<Project>\n<ItemGroup>\n<PackageVersion Include=\"Serilog\" Version=\"4.3.0\" /> <!-- logs -->\n<PackageVersion Include=\"Serilog.Sinks.Console\" Version=\"6.1.1\" />\n</ItemGroup>\n</Project>\n",
                "<Project>\n<ItemGroup>\n<PackageVersion Include=\"Serilog.Sinks.Console\" Version=\"6.1.1\" />\n</ItemGroup>\n</Project>\n",
            ),
        ] {
            let left = remove_entry(before, name, language, &|text| parse(language, text));
            assert_eq!(left, Removal::Removed(after.to_owned()), "{before}");
        }
    }

    #[test]
    fn an_entry_that_shares_its_line_or_spans_several_is_refused() {
        for (language, name, text) in [
            (
                Language::Python,
                "requests",
                "[project]\ndependencies = [\"requests\", \"flask\"]\n",
            ),
            (
                Language::Python,
                "requests",
                "[project]\ndependencies = [\n\"requests\", \"requests\",\n]\n",
            ),
            (
                Language::Rust,
                "regex",
                "[dependencies.regex]\nversion = \"1\"\n",
            ),
            (
                Language::Fsharp,
                "Expecto",
                "<Project>\n<ItemGroup><PackageVersion Include=\"Expecto\" Version=\"10.2.3\" /></ItemGroup>\n</Project>\n",
            ),
            (
                Language::Fsharp,
                "Expecto",
                "<Project>\n<ItemGroup>\n<PackageVersion\nInclude=\"Expecto\"\nVersion=\"10.2.3\" />\n</ItemGroup>\n</Project>\n",
            ),
            (
                Language::Js,
                "vue",
                "{\"dependencies\": {\"vue\": \"3\"}}\n",
            ),
            (Language::Ruby, "rake", "gem \"rake\",\n  \"~> 13\"\n"),
            (Language::Ruby, "rake", "gem \"rake\"; gem \"rack\"\n"),
            (Language::Perl, "Moo", "requires 'Moo',\n  '2';\n"),
            (
                Language::Ocaml,
                "fmt",
                "depends: [\n  \"fmt\" \"dune\"\n]\n",
            ),
            (
                Language::Dart,
                "http",
                "dependencies:\n  path:\n  http:\n    git: https://example.com/http\n",
            ),
            (
                Language::Ansible,
                "c.d",
                "collections:\n  - name: a.b\n  - name: c.d\n    source: https://example.com\n",
            ),
            (
                Language::Ansible,
                "c.d",
                "collections:\n  - name: a.b\n  - version: 1.0.0\n    name: c.d\n",
            ),
            (
                Language::Haskell,
                "text",
                "name: x\nlibrary\n  build-depends: text\n    , bytestring\n",
            ),
        ] {
            let left = remove_entry(text, name, language, &|changed| parse(language, changed));
            assert_eq!(left, Removal::Refused, "{text}");
        }
    }

    #[test]
    fn an_entry_that_is_gone_is_absent() {
        let text = "[dependencies]\nserde = \"1\"\n";
        let left = remove_entry(text, "regex", Language::Rust, &|changed| {
            parse(Language::Rust, changed)
        });
        assert_eq!(left, Removal::Absent);
    }
}
