use std::io;
use std::path::Path;

use crate::ModuleFile;
use crate::text::{check_safe, line_ending, splice, text_at};
use crate::types::{Call, ModuleError, Str, Value};
use dx_atomic_fs::path_io::{PathIoError, read_if_exists};

pub const REPO_BAZEL: &str = "REPO.bazel";

const BAZELIGNORE: &str = ".bazelignore";

const IGNORE_DIRECTORIES: &str = "ignore_directories";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct IgnoredDirs {
    patterns: Vec<String>,
    prefixes: Vec<String>,
}

impl IgnoredDirs {
    #[inline]
    pub fn read(workspace: &Path) -> Result<Self, PathIoError> {
        let read = |name: &str| {
            read_if_exists(&workspace.join(name))
                .map(|bytes| String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned())
        };
        let mut ignored =
            Self::of_repo_bazel(&read(REPO_BAZEL)?).map_err(|error| PathIoError::Read {
                path: workspace.join(REPO_BAZEL),
                source: io::Error::new(io::ErrorKind::InvalidData, error),
            })?;
        ignored.prefixes = read(BAZELIGNORE)?
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .map(|line| line.trim_start_matches("./").trim_end_matches('/'))
            .filter(|line| !matches!(*line, "" | "."))
            .map(str::to_owned)
            .collect();
        Ok(ignored)
    }

    fn of_repo_bazel(source: &str) -> Result<Self, ModuleError> {
        let file = repo_file(source)?;
        let patterns = ignore_call(&file)?
            .map(|(_, items)| items.into_iter().map(|item| item.value.clone()).collect())
            .unwrap_or_default();
        Ok(Self {
            patterns,
            prefixes: Vec::new(),
        })
    }

    #[inline]
    #[must_use]
    pub fn ignores(&self, dir: &str) -> bool {
        let names = split(dir);
        !dir.is_empty()
            && (self.prefixes.iter().any(|prefix| {
                dir.strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            }) || self
                .patterns
                .iter()
                .any(|pattern| matches_prefix(&split(pattern), &names, matches_name)))
    }

    fn covers(&self, wanted: &str) -> bool {
        self.patterns
            .iter()
            .any(|pattern| matches_prefix(&split(pattern), &split(wanted), covers_name))
    }

    #[inline]
    #[must_use]
    pub fn ignores_file(&self, path: &str) -> bool {
        path.rsplit_once('/')
            .is_some_and(|(dir, _)| self.ignores(dir))
    }
}

#[inline]
pub fn with_ignored_dirs(source: &str, wanted: &[&str]) -> Result<String, ModuleError> {
    let ignored = IgnoredDirs::of_repo_bazel(source)?;
    let missing: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|pattern| !ignored.covers(pattern))
        .collect();
    if missing.is_empty() {
        return Ok(source.to_owned());
    }
    for pattern in &missing {
        check_safe(pattern)?;
    }
    let eol = line_ending(source);
    let lines = missing
        .iter()
        .flat_map(|pattern| [eol, "    \"", pattern, "\","])
        .collect::<String>();
    let file = repo_file(source)?;
    let Some((call, _)) = ignore_call(&file)? else {
        let gap = match source {
            "" => "",
            _ if source.ends_with('\n') => eol,
            _ => &eol.repeat(2),
        };
        return Ok(format!(
            "{source}{gap}{IGNORE_DIRECTORIES}([{lines}{eol}]){eol}"
        ));
    };
    let open = text_at(source, call.span.clone())?
        .find('[')
        .map(|at| call.span.start + at + 1)
        .ok_or_else(|| unreadable(call.line))?;
    let own_lines = text_at(source, open..)?
        .trim_start_matches(' ')
        .starts_with(['\r', '\n', '#']);
    let text = if own_lines {
        lines
    } else {
        missing
            .iter()
            .flat_map(|pattern| ["\"", pattern, "\", "])
            .collect()
    };
    let out = splice(source, open, &text)?;
    let added = IgnoredDirs::of_repo_bazel(&out)?;
    if added.patterns.len() == ignored.patterns.len() + missing.len() {
        Ok(out)
    } else {
        Err(unreadable(call.line))
    }
}

fn repo_file(source: &str) -> Result<ModuleFile, ModuleError> {
    ModuleFile::parse(source).map_err(|error| match error {
        ModuleError::Syntax { line, message } => ModuleError::StarlarkSyntax { line, message },
        other => other,
    })
}

const fn unreadable(line: usize) -> ModuleError {
    ModuleError::ComputedIgnore { line }
}

fn ignore_call(file: &ModuleFile) -> Result<Option<(&Call, Vec<&Str>)>, ModuleError> {
    let calls: Vec<&Call> = file.calls_named(IGNORE_DIRECTORIES).collect();
    let named = file.identifier_reads()?.get(IGNORE_DIRECTORIES).copied();
    let call = match *calls.as_slice() {
        [] if named.is_none() => return Ok(None),
        [call] if named == Some(1) => call,
        _ => return Err(unreadable(calls.last().map_or(1, |call| call.line))),
    };
    let literals = match *call.positional.as_slice() {
        [Value::List(ref items)] if call.named.is_empty() && !call.unpacked => items
            .iter()
            .map(|item| {
                item.as_str_literal().filter(|literal| {
                    call.span.start < literal.span.start && literal.span.end < call.span.end
                })
            })
            .collect::<Option<Vec<_>>>(),
        _ => None,
    }
    .ok_or_else(|| unreadable(call.line))?;
    if let Some(bad) = literals.iter().find(|literal| !is_pattern(&literal.value)) {
        return Err(ModuleError::IgnorePattern {
            line: call.line,
            pattern: bad.value.clone(),
        });
    }
    Ok(Some((call, literals)))
}

fn is_pattern(pattern: &str) -> bool {
    !pattern.contains(['[', ']', '{', '}', '\\'])
        && pattern.split('/').all(|name| match name {
            "" | "." | ".." => false,
            "**" => true,
            _ if name.contains(['*', '?']) => !name.contains(['(', ')']) && !name.contains("**"),
            _ => true,
        })
}

fn split(path: &str) -> Vec<&str> {
    path.split('/').collect()
}

fn matches_prefix(pattern: &[&str], names: &[&str], matches: fn(&str, &str) -> bool) -> bool {
    match pattern.split_first() {
        None => true,
        Some((&"**", rest)) => (0..=names.len()).any(|skip| {
            names
                .get(skip..)
                .is_some_and(|names| matches_prefix(rest, names, matches))
        }),
        Some((&first, rest)) => names.split_first().is_some_and(|(name, names)| {
            matches(first, name) && matches_prefix(rest, names, matches)
        }),
    }
}

fn covers_name(pattern: &str, wanted: &str) -> bool {
    if wanted.contains(['*', '?']) {
        wanted != "**" && (pattern == "*" || pattern == wanted)
    } else {
        matches_name(pattern, wanted)
    }
}

fn matches_name(pattern: &str, name: &str) -> bool {
    pattern == "*"
        || (!(name.starts_with('.') && pattern.starts_with(['*', '?'])) && wildcard(pattern, name))
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let mut wanted = pattern.chars();
    let mut found = name.chars();
    match wanted.next() {
        None => name.is_empty(),
        Some('*') => {
            wildcard(wanted.as_str(), name)
                || (found.next().is_some() && wildcard(pattern, found.as_str()))
        }
        Some(want) => {
            found.next().is_some_and(|got| want == '?' || want == got)
                && wildcard(wanted.as_str(), found.as_str())
        }
    }
}
