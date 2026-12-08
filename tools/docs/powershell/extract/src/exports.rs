use crate::types::{Api, ExportKind, File, Function, Names};
use crate::{Duplicate, PowershellExtractError as ExtractError};
use alloc::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(super) struct Public<'lifetime> {
    pub(super) file: &'lifetime File,
    pub(super) function: &'lifetime Function,
}

pub(super) fn public_functions(api: &Api) -> Result<Vec<Public<'_>>, ExtractError> {
    if let Some(manifest) = api.manifest.as_ref()
        && let Some(root) = manifest.root_module.as_ref()
        && root.to_ascii_lowercase().ends_with(".dll")
    {
        return Err(ExtractError::BinaryRootModule {
            rel: manifest.rel.clone(),
            root: root.clone(),
        });
    }
    let all: Vec<Public<'_>> = api
        .files
        .iter()
        .flat_map(|file| {
            file.functions
                .iter()
                .map(move |function| Public { file, function })
        })
        .collect();
    let defined: Vec<Public<'_>> = all
        .iter()
        .filter(|public| in_module_scope(public.function))
        .copied()
        .collect();
    let mut chosen = exported_by_module(api, &all, &defined)?;
    if let Some(manifest) = api.manifest.as_ref() {
        match manifest.functions_to_export.clone() {
            None => {}
            Some(Names::All(star)) if star == "*" => {}
            Some(Names::All(other)) => {
                return Err(ExtractError::BadFunctionsToExport {
                    rel: manifest.rel.clone(),
                    value: other,
                });
            }
            Some(Names::List(patterns)) => {
                require_defined(&manifest.rel, &patterns, &all)?;
                chosen.retain(|public| {
                    patterns
                        .iter()
                        .any(|pattern| wildcard_match(pattern, &public.function.name))
                });
            }
        }
    }
    if chosen.is_empty() {
        return Err(ExtractError::NoExports);
    }
    reject_case_duplicates(&chosen)?;
    Ok(chosen)
}

fn exported_by_module<'api>(
    api: &'api Api,
    all: &[Public<'api>],
    defined: &[Public<'api>],
) -> Result<Vec<Public<'api>>, ExtractError> {
    let mut patterns: Vec<&str> = Vec::new();
    let mut literal = false;
    for file in &api.files {
        match file.exports.kind {
            ExportKind::None => {}
            ExportKind::Dynamic => {
                return Err(ExtractError::DynamicExport {
                    rel: file.rel.clone(),
                });
            }
            ExportKind::Literal => {
                literal = true;
                require_defined(&file.rel, &file.exports.functions, all)?;
                patterns.extend(file.exports.functions.iter().map(String::as_str));
            }
        }
    }
    if !literal {
        return Ok(defined.to_vec());
    }
    Ok(defined
        .iter()
        .filter(|public| {
            patterns
                .iter()
                .any(|pattern| wildcard_match(pattern, &public.function.name))
        })
        .copied()
        .collect())
}

fn in_module_scope(function: &Function) -> bool {
    !matches!(function.scope.as_deref(), Some("global" | "private"))
}

fn require_defined(
    rel: &str,
    patterns: &[String],
    defined: &[Public<'_>],
) -> Result<(), ExtractError> {
    for pattern in patterns {
        if has_wildcard(pattern) {
            continue;
        }
        if !defined
            .iter()
            .any(|public| wildcard_match(pattern, &public.function.name))
        {
            return Err(ExtractError::UndefinedExport {
                pattern: pattern.clone(),
                rel: rel.to_owned(),
            });
        }
    }
    Ok(())
}

fn reject_case_duplicates(chosen: &[Public<'_>]) -> Result<(), ExtractError> {
    let mut seen: BTreeMap<String, &Public<'_>> = BTreeMap::new();
    for public in chosen {
        let key = public.function.name.to_lowercase();
        if let Some(first) = seen.get(&key) {
            let reason = if first.function.name == public.function.name {
                "is defined twice"
            } else {
                "differs only by case from"
            };
            return Err(ExtractError::DuplicateFunction(Box::new(Duplicate {
                first: first.function.name.clone(),
                first_line: first.function.line,
                first_rel: first.file.rel.clone(),
                line: public.function.line,
                name: public.function.name.clone(),
                reason,
                rel: public.file.rel.clone(),
            })));
        }
        let _unused = seen.insert(key, public);
    }
    Ok(())
}

fn has_wildcard(pattern: &str) -> bool {
    pattern.contains(['*', '?'])
}

#[must_use]
pub(super) fn wildcard_match(pattern: &str, name: &str) -> bool {
    let pattern_chars: Vec<char> = pattern.to_lowercase().chars().collect();
    let name_chars: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pattern_at, mut name_at) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while name_at < name_chars.len() {
        match pattern_chars.get(pattern_at).copied() {
            Some('*') => {
                star = Some((pattern_at, name_at));
                pattern_at = pattern_at.saturating_add(1);
            }
            Some(ch) if ch == '?' || name_chars.get(name_at).copied() == Some(ch) => {
                pattern_at = pattern_at.saturating_add(1);
                name_at = name_at.saturating_add(1);
            }
            _ => match star {
                Some((star_pattern, star_name)) => {
                    pattern_at = star_pattern.saturating_add(1);
                    name_at = star_name.saturating_add(1);
                    star = Some((star_pattern, star_name.saturating_add(1)));
                }
                None => return false,
            },
        }
    }
    pattern_chars
        .get(pattern_at..)
        .is_some_and(|tail| tail.iter().all(|&ch| ch == '*'))
}
