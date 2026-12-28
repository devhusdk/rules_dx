use crate::declarations::{Declared, declared};
use dx_archive::{EntryKind, Format, Limits};
use serde_json::{Map, Value};
use std::io::{self, Cursor};

struct Classmap {
    excluded: Vec<String>,
    files: Vec<String>,
    roots: Vec<String>,
}

impl Classmap {
    fn of(entry: &Map<String, Value>) -> Self {
        let paths = |key| {
            entry
                .get("autoload")
                .and_then(|autoload| autoload.get(key))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|path| {
                    path.split(['/', '\\'])
                        .filter(|part| !matches!(*part, "" | "."))
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .collect()
        };
        Self {
            excluded: paths("exclude-from-classmap"),
            files: paths("files"),
            roots: paths("classmap"),
        }
    }

    fn loads(&self, path: &str) -> bool {
        let is_source = path
            .rsplit_once('.')
            .is_some_and(|(_, extension)| matches!(extension, "php" | "inc"));
        let is_visible = |rest: &[u8]| {
            !rest
                .split(|byte| *byte == b'/')
                .any(|part| part.starts_with(b"."))
        };
        is_source
            && self.roots.iter().any(|root| {
                if root.is_empty() {
                    is_visible(path.as_bytes())
                } else {
                    below(root.as_bytes(), path.as_bytes()).is_some_and(is_visible)
                }
            })
            && !self
                .excluded
                .iter()
                .any(|glob| below(glob.as_bytes(), path.as_bytes()).is_some())
    }
}

fn below<'path>(glob: &[u8], path: &'path [u8]) -> Option<&'path [u8]> {
    match glob {
        [] if path.is_empty() => Some(path),
        [] => path.strip_prefix(b"/"),
        [b'*', b'*', rest @ ..] => wildcard(rest, path, path.len()),
        [b'*', rest @ ..] => {
            let part = path.iter().position(|byte| *byte == b'/');
            wildcard(rest, path, part.unwrap_or(path.len()))
        }
        [byte, rest @ ..] => below(rest, path.strip_prefix(&[*byte])?),
    }
}

fn wildcard<'path>(glob: &[u8], path: &'path [u8], longest: usize) -> Option<&'path [u8]> {
    (1..=longest).find_map(|length| below(glob, path.get(length..)?))
}

pub(crate) fn names(
    entry: &Map<String, Value>,
    strip_prefix: &str,
    members: usize,
    zip: &[u8],
) -> io::Result<Declared> {
    let classmap = Classmap::of(entry);
    let mut found = Declared::default();
    if classmap.roots.is_empty() && classmap.files.is_empty() {
        return Ok(found);
    }
    let limits = Limits {
        max_entries: members,
        ..Limits::default()
    };
    dx_archive::visit(Cursor::new(zip), Format::Zip, limits, |name, kind, body| {
        let path = name
            .strip_prefix(strip_prefix)
            .unwrap_or(name)
            .trim_start_matches('/');
        let mapped = classmap.loads(path);
        let included = classmap.files.iter().any(|file| file == path);
        if kind == EntryKind::File && (mapped || included) {
            let mut source = Vec::new();
            let _read = body.read_to_end(&mut source)?;
            let Declared { classes, functions } = declared(&source);
            if mapped {
                found.classes.extend(classes);
            }
            if included {
                found.functions.extend(functions);
            }
        }
        Ok(())
    })?;
    Ok(found)
}
