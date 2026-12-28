use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::dependency_sets::DependencySet;
use dx_error::stdio::counted;

const SHOWN: usize = 5;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum FileKind {
    Lock,
    Manifest,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Unchecked {
    empty_scopes: BTreeSet<String>,
    excluded: BTreeSet<String>,
    excluded_images: BTreeSet<String>,
    go_modules: BTreeSet<String>,
    go_sets: BTreeSet<String>,
    lockless: BTreeSet<String>,
    modules: Option<&'static str>,
    npm_step: Option<String>,
    packages: BTreeMap<&'static str, usize>,
    unmapped: BTreeSet<String>,
    unowned: BTreeSet<String>,
    unread: BTreeSet<String>,
    unselected: BTreeSet<String>,
    unused: BTreeMap<String, (FileKind, usize)>,
}

fn listed<'item>(title: &str, items: impl Iterator<Item = &'item String>) -> Option<String> {
    let names: Vec<&str> = items.map(String::as_str).collect();
    (!names.is_empty()).then(|| format!("{title}: {}", names.join(", ")))
}

fn capped<'item>(
    title: &str,
    items: impl ExactSizeIterator<Item = &'item String>,
    shown: usize,
) -> Option<String> {
    let hidden = items.len().saturating_sub(shown);
    listed(title, items.take(shown)).map(|text| match hidden {
        0 => text,
        more => format!("{text} and {more} more (-v lists all)"),
    })
}

impl Unchecked {
    pub(crate) fn add_empty_scope(&mut self, scope: &str) {
        self.empty_scopes.extend([scope.to_owned()]);
    }

    pub(crate) fn add_excluded(&mut self, folder: &str) {
        self.excluded.extend([folder.to_owned()]);
    }

    pub(crate) fn add_excluded_image(&mut self, image: &str) {
        self.excluded_images.extend([image.to_owned()]);
    }

    pub(crate) fn add_go_module(&mut self, module: &str, set: &str) {
        self.go_modules.extend([format!("{module} (set {set})")]);
    }

    pub(crate) fn add_go_set(&mut self, set: &str) {
        self.go_sets.extend([set.to_owned()]);
    }

    pub(crate) fn add_lockless(&mut self, target: &str) {
        self.lockless.extend([target.to_owned()]);
    }

    pub(crate) fn add_modules(&mut self, reason: &'static str) {
        self.modules = Some(reason);
    }

    pub(crate) fn add_packages(&mut self, owner: &'static str, packages: usize) {
        let count = self.packages.entry(owner).or_default();
        *count = count.saturating_add(packages);
    }

    pub(crate) fn add_unowned(&mut self, path: &str, owner: &str) {
        self.unowned.extend([format!("{path} ({owner})")]);
    }

    pub(crate) fn add_unmapped(&mut self, set: &str) {
        self.unmapped.extend([set.to_owned()]);
    }

    pub(crate) fn add_unread(&mut self, repository: &str, target: &str) {
        self.unread
            .extend([format!("{repository} (used by {target})")]);
    }

    pub(crate) fn add_unselected(&mut self, set: &DependencySet) {
        self.unselected
            .extend([format!("{} (set {})", set.locks.join(", "), set.name)]);
    }

    pub(crate) fn set_npm_step(&mut self, path: &str, step: &str) {
        self.npm_step = Some(format!("; to check {path}, {step}"));
    }

    pub(crate) fn add_unused(&mut self, path: &str, note: &str, kind: FileKind) {
        let depth = path.split('/').count();
        let rank = self
            .unused
            .entry(format!("{path} ({note})"))
            .or_insert((kind, depth));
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
        let unused = capped(
            "not used by MODULE.bazel",
            ranked.iter().map(|entry| entry.1),
            shown,
        );
        let parts: Vec<String> = listed("scopes that match no target", self.empty_scopes.iter())
            .into_iter()
            .chain(listed(
                "targets that use no lock file of a dependency set",
                self.lockless.iter(),
            ))
            .chain(capped(
                "targets in folders with `# dx:exclude` (add the folder as a scope)",
                self.excluded.iter(),
                shown,
            ))
            .chain(capped(
                "images in folders with `# dx:exclude` (add the image as a scope)",
                self.excluded_images.iter(),
                shown,
            ))
            .chain(
                self.modules
                    .map(|reason| format!("Bazel modules ({reason}; run bazel mod deps --lockfile_mode=update)")),
            )
            .chain(packages)
            .chain(capped(
                "Go versions another module raises (MODULE.bazel has no use_repo for the set)",
                self.go_sets.iter(),
                shown,
            ))
            .chain(capped(
                "Go modules that Bazel takes from a Bazel module",
                self.go_modules.iter(),
                shown,
            ))
            .chain(capped(
                "dependency sets in the scope that none of its targets use (add the set name as a scope)",
                self.unselected.iter(),
                shown,
            ))
            .chain(listed("no dependency set", self.unowned.iter()))
            .chain(capped(
                "sets the scope may use (MODULE.bazel has no use_repo for them)",
                self.unmapped.iter(),
                shown,
            ))
            .chain(capped(
                "repositories Bazel has not downloaded",
                self.unread.iter(),
                shown,
            ))
            .chain(unused)
            .collect();
        let step = self.npm_step.as_deref().unwrap_or_default();
        (!parts.is_empty()).then(|| format!("not checked: {}{step}", parts.join("; ")))
    }
}
