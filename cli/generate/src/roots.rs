#[cfg(test)]
#[path = "roots_tests.rs"]
mod roots_tests;
use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use dx_atomic_fs::path_io::{self, PathIoError};
use std::fs;
use std::io;
use std::path::Path;

use crate::sync::{SyncError, SyncReport, io_error, is_absent};
use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};
use crate::{bases_dir, config_dir, own_files, root_config_names, root_file};

pub const GITIGNORE: &str = ".gitignore";

const BLOCK_BEGIN: &str = "# dx:begin";

const BLOCK_END: &str = "# dx:end";

const GO_LINTERS: [&str; 3] = ["errcheck", "govet", "staticcheck"];

const GO_MOD: &str = "go.mod";

const MANIFEST: &str = "pyproject.toml";

const UNLISTABLE: &str = "\"'\\,#%:`";

#[derive(Debug, Default)]
pub struct Detected {
    pub configs: BTreeSet<String>,
    pub families: BTreeSet<String>,
}

impl From<BTreeSet<String>> for Detected {
    #[inline]
    fn from(families: BTreeSet<String>) -> Self {
        Self {
            configs: BTreeSet::new(),
            families,
        }
    }
}

#[inline]
#[must_use]
pub fn is_clippy_name(name: &str) -> bool {
    crate::CLIPPY_FILES.contains(&name)
}

#[inline]
#[must_use]
pub fn is_config_name(name: &str) -> bool {
    name == MANIFEST || root_config_names().any(|own| own == name)
}

#[inline]
#[must_use]
pub fn is_listed_name(name: &str) -> bool {
    [GO_MOD, MANIFEST].contains(&name)
        || root_config_names()
            .filter_map(|own| own.rsplit('/').next())
            .any(|own| own == name)
}

#[inline]
pub fn made_by_dx(root: &Path) -> Result<BTreeSet<&'static str>, PathIoError> {
    let mut made = BTreeSet::new();
    for config in with_root_text() {
        let path = root.join(config.root_name);
        if !path.is_file() {
            continue;
        }
        let Some(found) = path_io::read_if_exists(&path)? else {
            continue;
        };
        if found == config.root_text.as_bytes()
            || path_io::read_if_exists(&root.join(record_path(config)))? == Some(found)
        {
            let _new = made.insert(config.root_name);
        }
    }
    Ok(made)
}

fn with_root_text() -> impl Iterator<Item = &'static ToolConfig> {
    TOOL_CONFIGS
        .iter()
        .filter(|config| !config.root_text.is_empty())
}

pub(crate) fn record_path(config: &ToolConfig) -> String {
    format!("{}/{}/root.{}", bases_dir(), config_dir(config), config.ext)
}

#[derive(Debug, Default)]
pub(crate) struct Roots {
    delete: Vec<&'static str>,
    ignore: Option<String>,
    pub(crate) listed: BTreeSet<String>,
    made: Vec<&'static ToolConfig>,
    notes: Vec<String>,
    owned: BTreeSet<String>,
}

impl Roots {
    pub(crate) fn plan(
        root: &Path,
        configs: BTreeSet<String>,
        selected: &[&'static ToolConfig],
    ) -> Result<Self, SyncError> {
        let ignore = path_io::read_if_exists(&root.join(GITIGNORE))?;
        let ignored = ignore
            .as_deref()
            .map_or_else(|| Ok(Block::default()), Block::parse);
        let made = made_by_dx(root)?;
        let mut roots = Self {
            owned: configs,
            ..Self::default()
        };
        let mut kept = BTreeSet::new();
        for name in selected.iter().flat_map(|config| read_names(config)) {
            if roots.owned.contains(name) {
                if made.contains(name) {
                    let _old = roots.owned.remove(name);
                    roots.notes.push(format!(
                        "dx: {name}: dx makes this file, so git need not track it. Run `git rm --cached {name}`."
                    ));
                }
                continue;
            }
            if made.contains(name) || !is_present(&root.join(name))? {
                continue;
            }
            if ignored.as_ref().is_ok_and(|block| block.names(name)) && root.join(name).is_file() {
                roots.notes.push(format!(
                    "dx: {name}: you changed this, so it is now yours. Commit {name} and {GITIGNORE}."
                ));
                let _new = roots.owned.insert(name.to_owned());
            } else if kept.insert(name) {
                roots.notes.push(format!(
                    "dx: warning: dx check does not use {name}, because git ignores it or it is no file"
                ));
            }
        }
        for config in with_root_text() {
            let name = config.root_name;
            if kept.contains(name) || roots.owned.contains(name) {
                continue;
            }
            let wanted = selected.iter().any(|tool| tool.id == config.id)
                && root_file(config, &roots.owned).is_none();
            let unread = if wanted {
                unread_file(root, config)?
            } else {
                None
            };
            if let Some(found) = &unread {
                roots.notes.push(format!(
                    "dx: warning: dx check does not read {found}; move its rules to {name}"
                ));
            }
            if wanted && unread.is_none() {
                roots.made.push(config);
            } else if made.contains(name) {
                roots.delete.push(name);
            }
        }
        match ignored {
            Ok(block) => {
                let names: Vec<&str> = roots.made.iter().map(|config| config.root_name).collect();
                roots.ignore = block.with(&names);
            }
            Err(problem) => roots.notes.push(format!(
                "dx: warning: {GITIGNORE} is left as it is: {problem}"
            )),
        }
        roots.list(selected);
        roots.warn_of_tables(root, selected)?;
        Ok(roots)
    }

    fn list(&mut self, selected: &[&'static ToolConfig]) {
        let mut listed = BTreeSet::new();
        for config in selected {
            listed.extend(
                read_names(config)
                    .find(|name| self.owned.contains(*name))
                    .map(str::to_owned),
            );
            listed.extend(
                self.owned
                    .iter()
                    .filter(|path| {
                        nested_in(config, path)
                            || (GO_LINTERS.contains(&config.id) && base_name(path) == GO_MOD)
                    })
                    .cloned(),
            );
        }
        for path in listed {
            if path
                .chars()
                .all(|ch| ch.is_ascii_graphic() && !UNLISTABLE.contains(ch))
            {
                let _new = self.listed.insert(path);
            } else {
                self.notes.push(format!(
                    "dx: warning: dx check does not use {path:?}, because of the characters in its path"
                ));
            }
        }
    }

    fn warn_of_tables(
        &mut self,
        root: &Path,
        selected: &[&'static ToolConfig],
    ) -> Result<(), SyncError> {
        for config in selected
            .iter()
            .filter(|config| !config.pyproject_table.is_empty())
        {
            let table = format!("[tool.{}]", config.pyproject_table);
            let below = format!("[tool.{}.", config.pyproject_table);
            for path in self
                .owned
                .iter()
                .filter(|path| path.rsplit('/').next() == Some(MANIFEST))
            {
                let Some(bytes) = path_io::read_if_exists(&root.join(path))? else {
                    continue;
                };
                if String::from_utf8_lossy(&bytes)
                    .lines()
                    .any(|line| line.starts_with(&table) || line.starts_with(&below))
                {
                    self.notes.push(format!(
                        "dx: warning: dx check does not read {table} in {path}; move it to a {} in the same folder",
                        config.root_name
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn records(&self) -> impl Iterator<Item = (String, Vec<u8>)> {
        self.made
            .iter()
            .map(|config| (record_path(config), config.root_text.as_bytes().to_vec()))
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.made
            .iter()
            .map(|config| (config.root_name, config.root_text))
    }

    pub(crate) fn apply(
        mut self,
        root: &Path,
        write: bool,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        report.warnings.append(&mut self.notes);
        let ignore = self.ignore.as_deref().map(|text| (GITIGNORE, text));
        for (name, text) in ignore.into_iter().chain(self.files()) {
            let path = root.join(name);
            if dx_atomic_fs::holds(&path, text.as_bytes()) {
                continue;
            }
            if write {
                dx_atomic_fs::write_atomic(&path, text.as_bytes()).map_err(io_error(&path))?;
            }
            report.written.push(name.to_owned());
        }
        for name in self.delete {
            if !write {
                report.deleted.push(name.to_owned());
                continue;
            }
            let path = root.join(name);
            match fs::remove_file(&path) {
                Ok(()) => report.deleted.push(name.to_owned()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(io_error(&path)(error)),
            }
        }
        Ok(())
    }
}

fn is_present(path: &Path) -> Result<bool, SyncError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if is_absent(&error) => Ok(false),
        Err(error) => Err(io_error(path)(error)),
    }
}

fn unread_file(root: &Path, config: &ToolConfig) -> Result<Option<String>, SyncError> {
    let own: BTreeSet<&str> = own_files(config).collect();
    let unread: Vec<&str> = config
        .files
        .iter()
        .copied()
        .filter(|name| !own.contains(name))
        .collect();
    if unread.is_empty() {
        return Ok(None);
    }
    let Some(entries) = path_io::if_exists(fs::read_dir(root)).map_err(io_error(root))? else {
        return Ok(None);
    };
    let mut found = None;
    for entry in entries {
        let entry = entry.map_err(io_error(root))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if unread.iter().any(|pattern| {
            pattern
                .strip_suffix('*')
                .map_or(name == **pattern, |prefix| name.starts_with(prefix))
        }) && found.as_ref().is_none_or(|first| name < *first)
            && entry.path().is_file()
        {
            found = Some(name);
        }
    }
    Ok(found)
}

fn base_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn is_clippy(config: &ToolConfig) -> bool {
    config.kind == "flags"
}

fn read_names(config: &'static ToolConfig) -> impl Iterator<Item = &'static str> {
    let flags = is_clippy(config).then_some(crate::CLIPPY_FILES);
    own_files(config).chain(flags.into_iter().flatten())
}

#[inline]
#[must_use]
pub fn is_nested_config(path: &str) -> bool {
    TOOL_CONFIGS.iter().any(|config| nested_in(config, path))
}

fn nested_in(config: &'static ToolConfig, path: &str) -> bool {
    (is_clippy(config) || !config.root_text.is_empty())
        && !config.root_only
        && path
            .rsplit_once('/')
            .is_some_and(|(_, base)| read_names(config).any(|name| name == base))
}

#[derive(Debug, Default)]
struct Block<'text> {
    after: &'text str,
    before: &'text str,
    entries: &'text str,
    text: &'text str,
}

impl<'text> Block<'text> {
    fn parse(bytes: &'text [u8]) -> Result<Self, String> {
        let text = core::str::from_utf8(bytes).map_err(|error| error.to_string())?;
        let mut offset = 0;
        let mut begin = None;
        for line in text.split_inclusive('\n') {
            let end = offset + line.len();
            match line.trim_end() {
                BLOCK_BEGIN if begin.is_none() => begin = Some((offset, end)),
                BLOCK_END => {
                    if let Some((start, inner)) = begin {
                        return Ok(Self {
                            after: text.get(end..).unwrap_or_default(),
                            before: text.get(..start).unwrap_or_default(),
                            entries: text.get(inner..offset).unwrap_or_default(),
                            text,
                        });
                    }
                }
                _ => {}
            }
            offset = end;
        }
        if begin.is_some() {
            return Err(format!("it has {BLOCK_BEGIN} without {BLOCK_END}"));
        }
        Ok(Self {
            before: text,
            text,
            ..Self::default()
        })
    }

    fn names(&self, name: &str) -> bool {
        self.entries
            .lines()
            .any(|line| line.trim_end().strip_prefix('/') == Some(name))
    }

    fn with(&self, names: &[&str]) -> Option<String> {
        let newline = if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut text = self.before.to_owned();
        if !names.is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str(newline);
            }
            let entries = names.iter().map(|name| Cow::from(format!("/{name}")));
            for line in iter::once(Cow::from(BLOCK_BEGIN))
                .chain(entries)
                .chain(iter::once(Cow::from(BLOCK_END)))
            {
                text.push_str(&line);
                text.push_str(newline);
            }
        }
        text.push_str(self.after);
        (text != self.text).then_some(text)
    }
}

pub(crate) fn planned_configs(planned: &BTreeMap<String, String>) -> impl Iterator<Item = String> {
    planned
        .keys()
        .filter(|path| path.rsplit('/').next().is_some_and(is_listed_name))
        .cloned()
}
