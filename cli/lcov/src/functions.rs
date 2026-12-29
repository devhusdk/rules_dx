use crate::go_build::built_elsewhere;
use crate::lang::has_suffix;
use crate::rust_cfg::{compiled_out, element_end, is_punct, start_line};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use regex::Regex;
use std::sync::LazyLock;

const INCLUDES: [&str; 3] = ["include", "include_bytes", "include_str"];

fn go_has_functions(source: &str) -> bool {
    static SCAN: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)"(?:\\.|[^"\\])*"|`[^`]*`|'(?:\\.|[^'\\])*'|//[^\n]*|/\*.*?\*/|(?P<func>\bfunc\b)"#,
        )
        .ok()
    });
    SCAN.as_ref().is_none_or(|scan| {
        scan.captures_iter(source)
            .any(|found| found.name("func").is_some())
    })
}

pub(crate) fn may_have_functions(cell: &str, path: &str, source: &str) -> bool {
    if has_suffix(path, ".go") {
        !built_elsewhere(cell, path, source) && go_has_functions(source)
    } else if has_suffix(path, ".rs") {
        rust_has_functions(cell, source)
    } else {
        true
    }
}

fn rust_has_functions(cell: &str, source: &str) -> bool {
    let Ok(stream) = source.parse() else {
        return true;
    };
    stream_has_functions(stream, &compiled_out(cell, source))
}

fn stream_has_functions(stream: TokenStream, skipped: &[(u32, u32)]) -> bool {
    let mut before_bang = false;
    let mut after_name = false;
    let mut includes = false;
    let mut tokens = stream.into_iter().peekable();
    while let Some(token) = tokens.next() {
        let line = start_line(&token);
        if skipped
            .iter()
            .any(|&(first, last)| first <= line && line <= last)
        {
            continue;
        }
        let names_function = matches!(token, TokenTree::Ident(ref name) if name == "fn")
            && matches!(tokens.peek(), Some(TokenTree::Ident(_)));
        if names_function {
            let end = element_end(&mut tokens);
            if matches!(end, Some(TokenTree::Group(body)) if body.delimiter() == Delimiter::Brace) {
                return true;
            }
            continue;
        }
        if before_bang && includes && matches!(token, TokenTree::Group(_)) {
            before_bang = false;
            continue;
        }
        let macro_call = before_bang && !matches!(token, TokenTree::Punct(_));
        before_bang = after_name && is_punct(&token, '!');
        after_name = matches!(token, TokenTree::Ident(_));
        if let TokenTree::Ident(ref name) = token {
            includes = INCLUDES.iter().any(|include| name == include);
        }
        let closure = is_punct(&token, '|');
        let nested = match token {
            TokenTree::Group(group) => stream_has_functions(group.stream(), skipped),
            TokenTree::Ident(_) | TokenTree::Literal(_) | TokenTree::Punct(_) => false,
        };
        if macro_call || closure || nested {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[path = "functions_tests.rs"]
mod functions_tests;
