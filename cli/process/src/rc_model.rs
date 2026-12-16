use alloc::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::sections;

const WORKSPACE_RC: &str = ".bazelrc";

const WORKSPACE_PREFIX: &str = "%workspace%/";

const NO_RC: &str = "/dev/null";

const SEPARATORS: [char; 3] = [' ', '\t', '\r'];

const QUOTING: [char; 4] = ['"', '\'', '\\', '#'];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RcModel {
    pub files: Vec<(PathBuf, Vec<u8>)>,
    pub sections: Option<BTreeMap<String, Vec<String>>>,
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
        let mut sections: BTreeMap<String, Vec<String>> = reader
            .sections
            .into_iter()
            .map(|(command, entries)| (format!("bazel {command}"), entries))
            .collect();
        for (view, explicit) in [("dx", &[][..]), ("dx startup", startup)] {
            let lines = sections::load_rc(env_get, workspace, read_file, true, explicit);
            sections.extend(
                sections::grouped(&lines)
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

#[cfg(test)]
#[path = "rc_model_tests.rs"]
mod rc_model_tests;
