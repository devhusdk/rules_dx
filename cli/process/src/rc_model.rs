use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::{sections, tokenize};

const WORKSPACE_RC: &str = ".bazelrc";

const WORKSPACE_PREFIX: &str = "%workspace%/";

const NO_RC: &str = "/dev/null";

const SEPARATORS: [char; 3] = [' ', '\t', '\r'];

const QUOTING: [char; 4] = ['"', '\'', '\\', '#'];

const PLATFORM_CONFIGS: [&str; 5] = ["freebsd", "linux", "macos", "openbsd", "windows"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RcModel {
    pub files: Vec<(PathBuf, Vec<u8>)>,
    pub sections: Option<BTreeMap<String, Vec<String>>>,
}

#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Scope<'scope> {
    pub ignores: &'scope dyn Fn(&str, &str) -> bool,
    pub options: &'scope [String],
}

impl fmt::Debug for Scope<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scope")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl<'scope> Scope<'scope> {
    #[must_use]
    #[inline]
    pub fn new(options: &'scope [String], ignores: &'scope dyn Fn(&str, &str) -> bool) -> Self {
        Self { ignores, options }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missing {
    Fails,
    Skips,
}

#[derive(Debug)]
struct Unmodelled;

struct Reader<'files> {
    files: Vec<(PathBuf, Vec<u8>)>,
    read_bytes: &'files dyn Fn(&Path) -> io::Result<Vec<u8>>,
    sections: BTreeMap<String, Vec<String>>,
    stack: Vec<PathBuf>,
    workspace: &'files Path,
}

impl Reader<'_> {
    fn file(&mut self, path: &Path, missing: Missing) -> Result<(), Unmodelled> {
        if self.stack.iter().any(|open| open == path) {
            return Err(Unmodelled);
        }
        let bytes = match (self.read_bytes)(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound && missing == Missing::Skips => {
                return Ok(());
            }
            Err(_) => return Err(Unmodelled),
        };
        let text = String::from_utf8(bytes.clone()).map_err(|_invalid| Unmodelled)?;
        self.files.push((path.to_path_buf(), bytes));
        self.stack.push(path.to_path_buf());
        let joined = text.replace("\\\r\n", "").replace("\\\n", "");
        for raw in joined.split('\n') {
            let line = raw.trim_matches(is_rc_space);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (command, rest) = line.split_once(SEPARATORS).unwrap_or((line, ""));
            if command.contains(QUOTING) {
                return Err(Unmodelled);
            }
            let rest = rest.trim_start_matches(SEPARATORS);
            match command {
                "import" => self.import(rest, Missing::Fails)?,
                "try-import" => self.import(rest, Missing::Skips)?,
                "try-import-if-bazel-version" => return Err(Unmodelled),
                _ => self
                    .sections
                    .entry(command.to_owned())
                    .or_default()
                    .push(rest.to_owned()),
            }
        }
        drop(self.stack.pop());
        Ok(())
    }

    fn import(&mut self, target: &str, missing: Missing) -> Result<(), Unmodelled> {
        if target.contains(QUOTING) || target.contains(SEPARATORS) {
            return Err(Unmodelled);
        }
        let relative = target.strip_prefix(WORKSPACE_PREFIX).ok_or(Unmodelled)?;
        let parts: Vec<&str> = relative.split('/').collect();
        if parts
            .iter()
            .any(|part| part.is_empty() || matches!(*part, "." | ".."))
        {
            return Err(Unmodelled);
        }
        let mut path = self.workspace.to_path_buf();
        path.extend(parts);
        self.file(&path, missing)
    }
}

const fn is_rc_space(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | ' ')
}

#[must_use]
#[inline]
pub fn workspace_model(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_bytes: &dyn Fn(&Path) -> io::Result<Vec<u8>>,
    read_file: &dyn Fn(&Path) -> Option<String>,
    startup: &[String],
    scope: Scope<'_>,
) -> RcModel {
    let mut reader = Reader {
        files: Vec::new(),
        read_bytes,
        sections: BTreeMap::new(),
        stack: Vec::new(),
        workspace,
    };
    let mut roots = vec![(workspace.join(WORKSPACE_RC), Missing::Skips)];
    for explicit in sections::explicit_rc_files(env_get, startup) {
        if explicit != Path::new(NO_RC) && roots.iter().all(|(root, _)| *root != explicit) {
            roots.push((explicit, Missing::Fails));
        }
    }
    let read: Result<(), Unmodelled> = roots
        .iter()
        .try_for_each(|(root, missing)| reader.file(root, *missing));
    let sections = read.ok().map(|()| {
        let bazel: Vec<_> = reader
            .sections
            .into_iter()
            .map(|(command, entries)| {
                let entries = entries
                    .into_iter()
                    .map(|entry| {
                        let tokens = tokenize(&entry);
                        (entry, tokens)
                    })
                    .collect::<Vec<_>>();
                (command, entries)
            })
            .collect();
        let views: Vec<(&str, Vec<sections::Line>)> = [("dx", &[][..]), ("dx startup", startup)]
            .into_iter()
            .map(|(view, explicit)| {
                (
                    view,
                    sections::load_rc(env_get, workspace, read_file, true, explicit),
                )
            })
            .collect();
        let mut named = configs_named(scope.options);
        named.extend(
            bazel
                .iter()
                .flat_map(|(_, entries)| entries)
                .flat_map(|(_, tokens)| configs_named(tokens)),
        );
        named.extend(
            views
                .iter()
                .flat_map(|(_, lines)| lines)
                .flat_map(|line| configs_named(line.tokens())),
        );
        let applies = |command: &str, config: Option<&str>, tokens: &[String]| {
            let foreign = config.is_some_and(|name| {
                PLATFORM_CONFIGS.contains(&name)
                    && name != std::env::consts::OS
                    && !named.contains(name)
            });
            let ignored =
                !tokens.is_empty() && tokens.iter().all(|token| (scope.ignores)(command, token));
            !foreign && !ignored
        };
        let mut sections = BTreeMap::new();
        for (header, entries) in bazel {
            let (command, config) = header
                .split_once(':')
                .map_or((header.as_str(), None), |(command, config)| {
                    (command, Some(config))
                });
            let kept: Vec<String> = entries
                .into_iter()
                .filter(|(_, tokens)| applies(command, config, tokens))
                .map(|(entry, _)| entry)
                .collect();
            if !kept.is_empty() {
                drop(sections.insert(format!("bazel {header}"), kept));
            }
        }
        for (view, lines) in views {
            let kept: Vec<sections::Line> = lines
                .into_iter()
                .filter(|line| applies(line.command(), line.config(), line.tokens()))
                .collect();
            sections.extend(
                sections::grouped(&kept)
                    .into_iter()
                    .map(|(group, entries)| (format!("{view} {group}"), entries)),
            );
        }
        sections
    });
    RcModel {
        files: reader.files,
        sections,
    }
}

fn configs_named(tokens: &[String]) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    let mut rest = tokens.iter();
    while let Some(token) = rest.next() {
        if let Some(name) = token.strip_prefix("--config=") {
            let _new = named.insert(name.to_owned());
        } else if token == "--config" {
            named.extend(rest.next().cloned());
        }
    }
    named
}

#[cfg(test)]
#[path = "rc_model_tests.rs"]
mod rc_model_tests;
