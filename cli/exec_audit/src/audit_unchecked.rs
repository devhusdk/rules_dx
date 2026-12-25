use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::stdio::counted;

const SHOWN: usize = 5;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum FileKind {
    Lock,
    Manifest,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Unchecked {
    npm_steps: BTreeMap<(FileKind, usize, String), String>,
    packages: BTreeMap<&'static str, usize>,
    unowned: BTreeSet<String>,
    unused: BTreeMap<String, (FileKind, usize)>,
}

fn listed<'item>(title: &str, items: impl Iterator<Item = &'item String>) -> Option<String> {
    let names: Vec<&str> = items.map(String::as_str).collect();
    (!names.is_empty()).then(|| format!("{title}: {}", names.join(", ")))
}

fn depth(path: &str) -> usize {
    path.split('/').count()
}

impl Unchecked {
    pub(crate) fn add_npm_step(&mut self, path: &str, step: &str, kind: FileKind) {
        self.npm_steps
            .extend([((kind, depth(path), path.to_owned()), step.to_owned())]);
    }

    pub(crate) fn add_packages(&mut self, owner: &'static str, packages: usize) {
        let count = self.packages.entry(owner).or_default();
        *count = count.saturating_add(packages);
    }

    pub(crate) fn add_unowned(&mut self, path: &str, owner: &str) {
        self.unowned.extend([format!("{path} ({owner})")]);
    }

    pub(crate) fn add_unused(&mut self, path: &str, note: &str, kind: FileKind) {
        let found = (kind, depth(path));
        let rank = self
            .unused
            .entry(format!("{path} ({note})"))
            .or_insert(found);
        rank.0 = rank.0.min(kind);
    }

    pub(crate) fn detail(&self, base: &str, is_clean: bool, list_all: bool) -> String {
        let shown = if list_all { usize::MAX } else { SHOWN };
        match self.text(shown) {
            Some(note) if is_clean => format!("no findings; {note}"),
            Some(note) => format!("{base}; {note}"),
            None => base.to_owned(),
        }
    }

    pub(crate) fn note(&self) -> Option<String> {
        self.text(usize::MAX)
    }

    fn text(&self, shown: usize) -> Option<String> {
        let packages = self
            .packages
            .iter()
            .map(|(owner, count)| format!("{owner}, {}", counted(*count, "package", "packages")));
        let mut ranked: Vec<(&(FileKind, usize), &String)> = self
            .unused
            .iter()
            .map(|(name, rank)| (rank, name))
            .collect();
        ranked.sort_unstable();
        let hidden = ranked.len().saturating_sub(shown);
        let unused = listed(
            "not used by MODULE.bazel",
            ranked.iter().take(shown).map(|entry| entry.1),
        )
        .map(|text| match hidden {
            0 => text,
            more => format!("{text} and {more} more (-v lists all)"),
        });
        let parts: Vec<String> = packages
            .chain(listed("no dependency set", self.unowned.iter()))
            .chain(unused)
            .collect();
        let step = self
            .npm_steps
            .first_key_value()
            .map_or_else(String::new, |(file, step)| {
                format!("; to check {}, {step}", file.2)
            });
        (!parts.is_empty()).then(|| format!("not checked: {}{step}", parts.join("; ")))
    }
}
