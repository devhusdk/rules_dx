use crate::AdoptError;
use crate::module_pin::read_build_file;
use dx_atomic_fs::path_io::if_exists;
use globset::{GlobBuilder, GlobMatcher};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs;
use std::io;
use std::path::Path;

fn clean_rel(path: &str) -> &str {
    let mut rest = path.trim_matches('/');
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped.trim_start_matches('/');
    }
    if rest.is_empty() { "." } else { rest }
}

pub(super) fn dir_label(dir: &str, file: &str) -> String {
    format!("//{dir}:{file}")
}

pub(crate) struct Excludes<'root> {
    by_dir: HashMap<String, Vec<GlobMatcher>>,
    root: &'root Path,
}

impl<'root> Excludes<'root> {
    pub(crate) fn new(root: &'root Path) -> Self {
        Self {
            by_dir: HashMap::new(),
            root,
        }
    }

    pub(crate) fn covers(&mut self, dir: &str) -> Result<bool, AdoptError> {
        let mut ancestors = vec![String::new()];
        for part in dir.split('/').filter(|part| !part.is_empty()) {
            let parent = ancestors.last().map_or("", String::as_str);
            let path = in_dir(parent, part);
            ancestors.push(path.clone());
            for ancestor in &ancestors {
                let excluded = match self.by_dir.entry(ancestor.clone()) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(unread) => unread.insert(gazelle_excludes(self.root, ancestor)?),
                };
                if excluded.iter().any(|glob| glob.is_match(&path)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn gazelle_excludes(root: &Path, dir: &str) -> Result<Vec<GlobMatcher>, AdoptError> {
    let Some((_, build)) = read_build_file(root, dir)? else {
        return Ok(Vec::new());
    };
    Ok(build
        .lines()
        .filter_map(|line| line.trim().strip_prefix("# gazelle:exclude"))
        .filter_map(|rest| rest.split_whitespace().next().map(clean_rel))
        .filter_map(|pattern| {
            GlobBuilder::new(&doublestar(&in_dir(dir, pattern)))
                .empty_alternates(true)
                .literal_separator(true)
                .build()
                .ok()
        })
        .map(|glob| glob.compile_matcher())
        .collect())
}

fn doublestar(pattern: &str) -> String {
    let mut pattern = pattern.to_owned();
    while pattern.contains("/**/**") {
        pattern = pattern.replace("/**/**", "/**");
    }
    let mut parts = pattern.split("/**").peekable();
    let mut glob = parts.next().unwrap_or_default().to_owned();
    while let Some(part) = parts.next() {
        let ends = if part.is_empty() {
            parts.peek().is_none()
        } else {
            part.starts_with([',', '}'])
        };
        glob.push_str(if ends { "{,/**}" } else { "/**" });
        glob.push_str(part);
    }
    glob
}

pub(crate) fn in_dir(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

pub(crate) fn hub_name(hub: &str, dir: &str, is_taken: &dyn Fn(&str) -> bool) -> String {
    let base = if dir.is_empty() {
        hub.to_owned()
    } else {
        let suffix = dir.replace(
            |ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '-' | '.' | '_'),
            "_",
        );
        format!("{hub}_{suffix}")
    };
    let mut name = base.clone();
    let mut number = 2u32;
    while is_taken(&name) {
        name = format!("{base}_{number}");
        number = number.saturating_add(1);
    }
    name
}

pub(super) fn identifier(name: &str) -> String {
    name.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_")
}

pub(super) fn joined(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in rel.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

pub(crate) fn skipped_dir(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with("bazel-")
        || matches!(
            name,
            "node_modules" | "target" | "testdata" | "fixtures" | "fixture"
        )
}

pub(super) fn root_label(file: &str) -> String {
    format!("//:{file}")
}

pub(crate) fn root_match(root: &Path, pattern: &str) -> io::Result<Option<String>> {
    Ok(root_matches(root, pattern)?.into_iter().next())
}

pub(super) fn root_matches(root: &Path, pattern: &str) -> io::Result<Vec<String>> {
    let Some(suffix) = pattern.strip_prefix('*') else {
        let found = if_exists(fs::metadata(root.join(pattern)))?;
        return Ok(found
            .is_some_and(|meta| meta.is_file())
            .then(|| pattern.to_owned())
            .into_iter()
            .collect());
    };
    let Some(entries) = if_exists(fs::read_dir(root))? else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for listed in entries {
        let entry = listed?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(suffix) && name != suffix && entry.file_type()?.is_file() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}
