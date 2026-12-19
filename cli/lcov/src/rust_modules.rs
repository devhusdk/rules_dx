use crate::LcovError;
use crate::lang::has_suffix;
use crate::rust_cfg::{compiled_out, is_attribute, is_punct, start_line};
use alloc::collections::{BTreeMap, BTreeSet};
use proc_macro2::{Delimiter, TokenStream, TokenTree};

struct Declaration {
    line: u32,
    name: String,
    path: Option<String>,
}

fn declarations(stream: TokenStream) -> Vec<Declaration> {
    let mut found = Vec::new();
    let mut path = None;
    let mut tokens = stream.into_iter().peekable();
    while let Some(token) = tokens.next() {
        if is_attribute(&token) {
            if let TokenTree::Group(attribute) = token {
                path = path_attribute(attribute.stream()).or(path);
            }
        } else if matches!(token, TokenTree::Ident(ref word) if word == "mod") {
            let name = tokens.next().map(|word| word.to_string());
            let declared = tokens.next_if(|next| is_punct(next, ';')).is_some();
            let path = path.take();
            if let Some(name) = name.filter(|_| declared) {
                found.push(Declaration {
                    line: start_line(&token),
                    name,
                    path,
                });
            }
        } else if is_punct(&token, ';')
            || matches!(token, TokenTree::Group(ref body) if body.delimiter() == Delimiter::Brace)
        {
            path = None;
        }
    }
    found
}

fn join(dir: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

pub(crate) fn other_platform_modules(
    cell: &str,
    paths: &BTreeSet<&str>,
    load_source: &dyn Fn(&str) -> Result<String, LcovError>,
) -> BTreeSet<String> {
    let mut modules: BTreeMap<String, bool> = BTreeMap::new();
    for &path in paths.iter().filter(|path| has_suffix(path, ".rs")) {
        let Ok(source) = load_source(path) else {
            continue;
        };
        let Ok(stream) = source.parse() else {
            continue;
        };
        let skipped = compiled_out(cell, &source);
        for declaration in declarations(stream) {
            let Some(module) = resolve(path, &declaration, paths) else {
                continue;
            };
            let elsewhere = skipped
                .iter()
                .any(|&(first, last)| (first..=last).contains(&declaration.line));
            let only_elsewhere = modules.entry(module).or_insert(true);
            *only_elsewhere = *only_elsewhere && elsewhere;
        }
    }
    modules
        .into_iter()
        .filter_map(|(module, only_elsewhere)| only_elsewhere.then_some(module))
        .collect()
}

fn path_attribute(attribute: TokenStream) -> Option<String> {
    let mut tokens = attribute.into_iter();
    let named = matches!(tokens.next(), Some(TokenTree::Ident(name)) if name == "path");
    let assigned = tokens.next().is_some_and(|token| is_punct(&token, '='));
    let value = tokens.next().filter(|_| named && assigned)?.to_string();
    Some(value.trim_matches('"').to_owned())
}

fn resolve(parent: &str, declaration: &Declaration, paths: &BTreeSet<&str>) -> Option<String> {
    let (dir, file) = parent.rsplit_once('/').unwrap_or(("", parent));
    let stem = file.split_once('.').map_or(file, |(stem, _)| stem);
    let name = &declaration.name;
    let candidates = declaration.path.as_ref().map_or_else(
        || {
            vec![
                format!("{stem}/{name}.rs"),
                format!("{stem}/{name}/mod.rs"),
                format!("{name}.rs"),
                format!("{name}/mod.rs"),
            ]
        },
        |path| vec![path.clone()],
    );
    candidates
        .iter()
        .filter_map(|candidate| join(dir, candidate))
        .find(|candidate| paths.contains(candidate.as_str()))
}
