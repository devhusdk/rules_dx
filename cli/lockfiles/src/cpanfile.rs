use core::mem::replace;
use core::ops::Range;

use crate::Error;
use crate::perl::{self, Token};

const KEYWORDS: [&str; 6] = [
    "build_requires",
    "configure_requires",
    "recommends",
    "requires",
    "suggests",
    "test_requires",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Requirement {
    pub keyword: String,
    pub module: String,
    pub phase: String,
    pub version: Option<Version>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Version {
    pub span: Range<usize>,
    pub text: String,
}

#[inline]
pub fn requirements(text: &str) -> Result<Vec<Requirement>, Error> {
    let tokens = perl::tokens(text)?;
    let mut rest = tokens.as_slice();
    let mut found = Vec::new();
    let mut outer = Vec::new();
    let mut phase = String::new();
    let mut next_phase = None;
    let mut statement = None;
    while let [ref first, ref tail @ ..] = *rest {
        rest = tail;
        match *first {
            Token::Punct(at, '{') => {
                let inner = next_phase.take().unwrap_or_else(|| phase.clone());
                outer.push((at, replace(&mut phase, inner)));
                statement = None;
            }
            Token::Punct(at, '}') => {
                (_, phase) = outer
                    .pop()
                    .ok_or_else(|| perl::on_line(text, at, "unexpected '}' on"))?;
                statement = None;
            }
            Token::Punct(_, ';') => {
                next_phase = None;
                statement = None;
            }
            Token::Word(at, keyword)
                if (keyword == "on" || KEYWORDS.contains(&keyword)) && !is_key(tail) =>
            {
                if let Some(start) = statement.replace(at) {
                    return Err(perl::unfinished(text, start));
                }
                if keyword == "on" {
                    next_phase = phase_name(tail);
                } else if let [Token::Text(start, module), ref after @ ..] = *skip(tail, &['(']) {
                    let version = version(after);
                    let literals = [
                        Some(module),
                        version.as_ref().map(|item| item.text.as_str()),
                    ];
                    if literals.iter().flatten().any(|item| item.contains('\n')) {
                        return Err(perl::unclosed(text, start));
                    }
                    if module != "perl" {
                        found.push(Requirement {
                            keyword: keyword.to_owned(),
                            module: module.to_owned(),
                            phase: phase.clone(),
                            version,
                        });
                    }
                }
            }
            Token::Punct(..) | Token::Text(..) | Token::Variable | Token::Word(..) => {}
        }
    }
    outer.first().map_or(Ok(found), |&(at, _)| {
        Err(perl::on_line(text, at, "unclosed '{' on"))
    })
}

fn is_key(tokens: &[Token<'_>]) -> bool {
    matches!(
        *tokens,
        [Token::Punct(_, '='), Token::Punct(_, '>'), ..] | [Token::Punct(_, '}'), ..]
    )
}

fn skip<'tokens, 'text>(
    tokens: &'tokens [Token<'text>],
    puncts: &[char],
) -> &'tokens [Token<'text>] {
    let count = tokens
        .iter()
        .take_while(|token| matches!(**token, Token::Punct(_, ref ch) if puncts.contains(ch)))
        .count();
    tokens.get(count..).unwrap_or_default()
}

fn phase_name(tokens: &[Token<'_>]) -> Option<String> {
    match *skip(tokens, &['(']) {
        [Token::Text(_, name) | Token::Word(_, name), ..] => Some(name.to_owned()),
        _ => None,
    }
}

fn version(tokens: &[Token<'_>]) -> Option<Version> {
    let argument = skip(tokens, &[',', '=', '>']);
    if argument.len() == tokens.len() {
        return None;
    }
    let (at, text) = match *argument {
        [Token::Text(at, text), ..] => (at, text),
        [Token::Word(at, word), ..] if perl::is_number(word) => (at, word),
        _ => return None,
    };
    Some(Version {
        span: at..at.saturating_add(text.len()),
        text: text.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_statement_is_read_with_its_phase_and_version() {
        for (text, expected) in [
            (
                "requires 'A::B', '== 1';\n",
                vec![("requires", "A::B", "", Some("== 1"))],
            ),
            (
                "requires(\"A\" => 1.5);",
                vec![("requires", "A", "", Some("1.5"))],
            ),
            (
                "requires 'A',\n  v1.2.3;",
                vec![("requires", "A", "", Some("v1.2.3"))],
            ),
            (
                "requires 'A'; recommends 'B';",
                vec![("requires", "A", "", None), ("recommends", "B", "", None)],
            ),
            (
                "on test => sub { requires 'A'; }; requires 'B';",
                vec![("requires", "A", "test", None), ("requires", "B", "", None)],
            ),
            (
                "on('develop', sub {\n  if ($x) { requires 'A'; }\n  suggests 'B';\n});\ntest_requires 'C';",
                vec![
                    ("requires", "A", "develop", None),
                    ("suggests", "B", "develop", None),
                    ("test_requires", "C", "", None),
                ],
            ),
            (
                "requires 'A', dist => 'X/A-1.tar.gz';",
                vec![("requires", "A", "", None)],
            ),
            (
                "requires 'A' if $] < 5.010;",
                vec![("requires", "A", "", None)],
            ),
            (
                "=head1 It's\n\nrequires 'A';\n\n=cut\n\nrequires 'B';\n__END__\nit's\n",
                vec![("requires", "B", "", None)],
            ),
            (
                "requires 'A' if $#ARGV < 0;\nrequires 'B' if $#{$x} > 0;",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'A' if $$ > 1; # it's\nlocal $' = 1; local $\" = 2;\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "feature 'x', q{Don't {need}} => sub { requires 'A'; };",
                vec![("requires", "A", "", None)],
            ),
            (
                "feature 'x', qq#it's# => sub { requires 'A'; };",
                vec![("requires", "A", "", None)],
            ),
            (
                "my @x = qw(it's 'x); my $y = qx`'`; requires 'A';",
                vec![("requires", "A", "", None)],
            ),
            (
                "requires 'A' if $x =~ m{it's};\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'A' if $x =~ /it's\\/'/i;\nrequires 'B' if $x / 2 > 1 / $y;",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'A' if grep { m<'> } split /'/, $x;\n$x =~ s/'/\"/g;\n$x =~ s{'} # it's\n  ['];\n($y = $x) =~ tr!'!\"!;\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires q(A), qq<1.0>;\nrequires qw/B 2.0/;",
                vec![
                    ("requires", "A", "", Some("1.0")),
                    ("requires", "B", "", Some("2.0")),
                ],
            ),
            (
                "my %h = (q => 1, s => 'it', y => 2); requires 'A' if $h{s} && $s && $x->y('x');\nrequires 'B' unless -s 'x';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "$x and requires 'A';\n$y && requires('B');",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'A', 'a' . 'b' x 3;\nrequires 'B' if 'a' eq 'b' or 1 == 2;",
                vec![
                    ("requires", "A", "", Some("a")),
                    ("requires", "B", "", None),
                ],
            ),
            (
                "requires 'A';\n\n=pod\n\n=cut it's not code\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'perl', '5.010';\nrequires 'perl' => 5.010;\nrequires 'A';",
                vec![("requires", "A", "", None)],
            ),
            (
                "my $v = $ENV{V} // 0;\nrequires 'A';\nmy $w = $ENV{W} // 0;\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'A' if $ENV{X} // '1.0';\n$x //= 'it';\nrequires 'B' if shift // 'x';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "$x = $i++ / 2;\nrequires 'A';\n$x = $i-- / 2;\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "use List::Util 1.33 'any';\nrequires 'A';\nuse List::Util 1.33 qw(any);\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "print '-'x20, $x x3;\nrequires 'A';\nrequires 'B';",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "requires 'A' if $main::s;\n$::y = @main::q;\nrequires 'B' if $main::requires;",
                vec![("requires", "A", "", None), ("requires", "B", "", None)],
            ),
            (
                "# requires 'A', it's\nrequires $module;\nmy %h = (requires => 'B');\n",
                Vec::new(),
            ),
        ] {
            let found = requirements(text).expect(text);
            let read: Vec<_> = found
                .iter()
                .map(|item| {
                    (
                        item.keyword.as_str(),
                        item.module.as_str(),
                        item.phase.as_str(),
                        item.version.as_ref().map(|version| version.text.as_str()),
                    )
                })
                .collect();
            assert_eq!(read, expected, "{text}");
        }
    }

    #[test]
    fn a_version_span_points_into_the_source() {
        for text in [
            "requires 'A', '>= 1.5';",
            "\u{feff}# für\nrequires 'A', 1.5;",
        ] {
            let found = requirements(text).expect(text);
            let version = found[0].version.as_ref().expect(text);
            assert_eq!(text[version.span.clone()], version.text, "{text}");
        }
    }

    #[test]
    fn a_broken_file_is_an_error() {
        for (text, message, line) in [
            (
                "requires 'A';\nrequires 'B;\n",
                "unclosed string on line 2",
                Some(2),
            ),
            (
                "requires 'A'\nrequires 'B';\n",
                "missing ';' after line 1",
                Some(1),
            ),
            (
                "requires 'A', 1.5\nrequires 'B';\n",
                "missing ';' after line 1",
                Some(1),
            ),
            (
                "requires 'A';\nrequires 'B' if $x\nrequires 'C';\n",
                "missing ';' after line 2",
                Some(2),
            ),
            (
                "requires 'A' if $x\non test => sub { requires 'B'; };\n",
                "missing ';' after line 1",
                Some(1),
            ),
            (
                "requires 'A';\nrequires 'B;\nrequires 'C';\n",
                "unclosed string on line 2",
                Some(2),
            ),
            (
                "requires 'A', '>= 1;\nfeature 'x', 'y';\n",
                "unclosed string on line 1",
                Some(1),
            ),
            (
                "requires 'A;\nrequires '';\n",
                "unclosed string on line 1",
                Some(1),
            ),
            (
                "requires 'A';\nrequires q{B;\n",
                "unclosed string on line 2",
                Some(2),
            ),
            (
                "\non test => sub {\n  requires 'A';\nrequires 'B';\n",
                "unclosed '{' on line 2",
                Some(2),
            ),
            ("requires 'A';\n};\n", "unexpected '}' on line 2", Some(2)),
            (
                "requires 'A', <<EOT;\nit's\nEOT\n",
                "unsupported here-document on line 1",
                Some(1),
            ),
            (
                "requires 'A';\n<<<<<<< HEAD\n",
                "merge conflict marker on line 2",
                None,
            ),
        ] {
            let error = requirements(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }
}
