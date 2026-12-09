use alloc::collections::BTreeSet;

use dx_merge::block;

use crate::{GenerateError, RootBuild};

pub(crate) const BEGIN: &str = "# dx:begin exports";
pub(crate) const END: &str = "# dx:end exports";

const SEEN_BY_DX: &[&str] = &[
    "//visibility:public",
    "//:__subpackages__",
    "//.dx:__pkg__",
    "//.dx:__subpackages__",
];

struct Export {
    files: Vec<String>,
    visibility: Option<Vec<String>>,
}

#[derive(Debug, PartialEq)]
enum Token {
    Punct(char),
    Str(String),
    Word(String),
}

pub(crate) fn render(
    build: Option<&RootBuild>,
    wanted: &BTreeSet<&str>,
) -> Result<Option<(String, String)>, GenerateError> {
    let Some(build) = build else {
        if wanted.is_empty() {
            return Ok(None);
        }
        return Ok(Some(("BUILD.bazel".to_owned(), block_text(wanted))));
    };
    let span = block::span(&build.text, BEGIN, END)
        .and_then(|(start, stop)| Some((build.text.get(..start)?, build.text.get(stop..)?)));
    let outside = match span {
        Some((before, after)) => without_block(&build.text, before, after),
        None => build.text.clone(),
    };
    let mut missing: BTreeSet<&str> = wanted.clone();
    let (exports, non_literal) = exports(&outside);
    for export in exports {
        let seen = export.visibility.as_ref().is_none_or(|visibility| {
            visibility
                .iter()
                .any(|label| SEEN_BY_DX.contains(&label.as_str()))
        });
        for file in &export.files {
            if !missing.remove(file.as_str()) || seen {
                continue;
            }
            return Err(GenerateError::NarrowExport {
                build: build.name.clone(),
                file: file.clone(),
                visibility: export.visibility.clone().unwrap_or_default().join(", "),
            });
        }
    }
    if let Some(argument) = non_literal.filter(|_| !missing.is_empty()) {
        return Err(GenerateError::NonLiteralExport {
            build: build.name.clone(),
            argument,
        });
    }
    let text = if missing.is_empty() {
        match span {
            Some(_) => outside,
            None => return Ok(None),
        }
    } else {
        block::merge(&build.text, BEGIN, END, &block_text(&missing)).map_err(|source| {
            GenerateError::Merge {
                build: build.name.clone(),
                source,
            }
        })?
    };
    Ok(Some((build.name.clone(), text)))
}

fn without_block(text: &str, before: &str, after: &str) -> String {
    let eol = block::eol(text);
    if after.is_empty() {
        let before = before.trim_end_matches(['\r', '\n']);
        return if before.is_empty() {
            String::new()
        } else {
            format!("{before}{eol}")
        };
    }
    let after = if before.is_empty() || before.ends_with(&eol.repeat(2)) {
        after.strip_prefix(eol).unwrap_or(after)
    } else {
        after
    };
    format!("{before}{after}")
}

fn block_text(files: &BTreeSet<&str>) -> String {
    let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
    format!(
        "{BEGIN}\nexports_files(\n    {},\n    visibility = [\"//.dx:__pkg__\"],\n)\n{END}\n",
        crate::list(&files, 4)
    )
}

fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut rest = chars.as_slice();
    while let Some((&character, tail)) = rest.split_first() {
        if character == '#' {
            rest = tail
                .iter()
                .position(|&ch| ch == '\n')
                .and_then(|newline| tail.get(newline..))
                .unwrap_or_default();
        } else if character == '"' || character == '\'' {
            let triple = [character, character, character];
            let single = [character];
            let delim: &[char] = if rest.starts_with(&triple) {
                &triple
            } else {
                &single
            };
            rest = rest.get(delim.len()..).unwrap_or_default();
            let mut value = String::new();
            loop {
                match rest {
                    ['\\', escaped, remaining @ ..] => {
                        value.push(*escaped);
                        rest = remaining;
                    }
                    _ if rest.starts_with(delim) => {
                        rest = rest.get(delim.len()..).unwrap_or_default();
                        break;
                    }
                    [ch, remaining @ ..] => {
                        value.push(*ch);
                        rest = remaining;
                    }
                    [] => break,
                }
            }
            out.push(Token::Str(value));
        } else if character.is_alphanumeric() || character == '_' {
            let len = rest
                .iter()
                .position(|ch| !(ch.is_alphanumeric() || *ch == '_'))
                .unwrap_or(rest.len());
            let (word, remaining) = rest.split_at_checked(len).unwrap_or((rest, &[]));
            out.push(Token::Word(word.iter().collect()));
            rest = remaining;
        } else {
            if !character.is_whitespace() {
                out.push(Token::Punct(character));
            }
            rest = tail;
        }
    }
    out
}

fn exports(text: &str) -> (Vec<Export>, Option<String>) {
    let tokens = tokens(text);
    let mut out = Vec::new();
    let mut non_literal = None;
    for (at, token) in tokens.iter().enumerate() {
        if *token != Token::Word("exports_files".to_owned())
            || tokens.get(at + 1) != Some(&Token::Punct('('))
        {
            continue;
        }
        match call(tokens.get(at + 2..).unwrap_or_default()) {
            Ok(export) => out.push(export),
            Err(error) => {
                let _unused1 = non_literal.get_or_insert_with(|| error.message().to_owned());
            }
        }
    }
    (out, non_literal)
}

fn call(tokens: &[Token]) -> Result<Export, dx_error::DxError> {
    let non_literal = |at: usize| {
        dx_error::DxError::failure(match tokens.get(at) {
            Some(Token::Word(word)) => word.clone(),
            Some(Token::Str(value)) => format!("\"{value}\""),
            Some(Token::Punct(character)) => character.to_string(),
            None => "end of file".to_owned(),
        })
    };
    let mut export = Export {
        files: Vec::new(),
        visibility: None,
    };
    let mut positional = 0i32;
    let mut at = 0;
    loop {
        match tokens.get(at) {
            Some(Token::Punct(')')) => return Ok(export),
            Some(Token::Punct('[')) => {
                let (values, next) = strings(tokens, at).ok_or_else(|| non_literal(at))?;
                match positional {
                    0 => export.files = values,
                    1 => export.visibility = Some(values),
                    _ => {}
                }
                positional += 1;
                at = next;
            }
            Some(Token::Word(key)) if tokens.get(at + 1) == Some(&Token::Punct('=')) => {
                let (values, next) = strings(tokens, at + 2).ok_or_else(|| non_literal(at + 2))?;
                match key.as_str() {
                    "srcs" => export.files = values,
                    "visibility" => export.visibility = Some(values),
                    _ => {}
                }
                at = next;
            }
            _ => return Err(non_literal(at)),
        }
        match tokens.get(at) {
            Some(Token::Punct(',')) => at += 1,
            Some(Token::Punct(')')) => {}
            _ => return Err(non_literal(at)),
        }
    }
}

fn strings(tokens: &[Token], at: usize) -> Option<(Vec<String>, usize)> {
    if tokens.get(at) != Some(&Token::Punct('[')) {
        return None;
    }
    let mut values = Vec::new();
    let mut at = at + 1;
    loop {
        match tokens.get(at)? {
            Token::Punct(']') => return Some((values, at + 1)),
            Token::Str(value) => values.push(value.clone()),
            Token::Word(_) | Token::Punct(_) => return None,
        }
        at += 1;
        match tokens.get(at)? {
            Token::Punct(',') => at += 1,
            Token::Punct(']') => {}
            Token::Str(_) | Token::Word(_) | Token::Punct(_) => return None,
        }
    }
}
