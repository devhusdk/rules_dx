use crate::discover::Candidate;
use crate::policy::{Level, level};
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;

pub type Versions = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Movement {
    added: Vec<String>,
    package: String,
    removed: Vec<String>,
    set: String,
}

impl Movement {
    fn allowed(&self, ceiling: Level) -> bool {
        let released = !self.removed.iter().any(|old| old.contains('-'));
        self.added.iter().all(|new| {
            let step = self
                .removed
                .iter()
                .map(|old| level(old, new))
                .min()
                .unwrap_or(Level::Major);
            step <= ceiling && !(released && new.contains('-'))
        })
    }

    fn line(&self) -> String {
        let name = format!("{}:{}", self.set, self.package);
        let (old, new) = (self.removed.join(", "), self.added.join(", "));
        match (old.is_empty(), new.is_empty()) {
            (true, _) => format!("{name} added {new}"),
            (_, true) => format!("{name} removed {old}"),
            _ => format!("{name} {old} -> {new}"),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Moves {
    pub found: Vec<Movement>,
    pub unread: Vec<String>,
}

impl Moves {
    #[must_use]
    #[inline]
    pub fn allow(&self, limit: Option<Level>) -> bool {
        limit.is_some_and(|ceiling| {
            (self.unread.is_empty() || ceiling == Level::Major)
                && self.found.iter().all(|movement| movement.allowed(ceiling))
        })
    }

    #[inline]
    pub fn compare(
        &mut self,
        set: &str,
        before: &Versions,
        after: &Versions,
        chosen: &[&Candidate],
    ) {
        let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        for name in names {
            let old = before.get(name).cloned().unwrap_or_default();
            let new = after.get(name).cloned().unwrap_or_default();
            let mut removed: BTreeSet<String> = old.difference(&new).cloned().collect();
            let mut added: BTreeSet<String> = new.difference(&old).cloned().collect();
            for candidate in chosen.iter().filter(|item| item.package == *name) {
                let _gone = removed.remove(&candidate.current);
                let _came = added.remove(&candidate.latest);
            }
            if removed.is_empty() && added.is_empty() {
                continue;
            }
            self.found.push(Movement {
                added: added.into_iter().collect(),
                package: name.clone(),
                removed: removed.into_iter().collect(),
                set: set.to_owned(),
            });
        }
    }

    #[must_use]
    #[inline]
    pub fn text(&self) -> String {
        let mut text = String::new();
        if !self.found.is_empty() {
            text.push_str("\nThe lock tool also moved:\n\n");
            for movement in &self.found {
                writeln!(text, "- {}", movement.line()).unwrap_or_default();
            }
        }
        for file in &self.unread {
            writeln!(
                text,
                "\ndx could not read which other packages moved in `{file}`."
            )
            .unwrap_or_default();
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Registry;
    use crate::pr::{Item, plan};

    type Entries = &'static [(&'static str, &'static str)];

    fn versions(entries: &[(&str, &str)]) -> Versions {
        let mut found = Versions::new();
        for (name, version) in entries {
            let _new = found
                .entry((*name).to_owned())
                .or_default()
                .insert((*version).to_owned());
        }
        found
    }

    #[test]
    fn each_move_counts_toward_the_automerge_level() {
        let candidate = Candidate {
            set: "cargo".into(),
            package: "chosen".into(),
            current: "1.0.0".into(),
            latest: "1.0.1".into(),
            published: None,
            prerelease: false,
            repo: None,
            tags: None,
        };
        let item = Item {
            candidate,
            registry: Registry::Crates,
            untagged: false,
        };
        let group = plan(&[item], &[]);
        let chosen: Vec<&Candidate> = group[0]
            .items
            .iter()
            .map(|entry| &entry.candidate)
            .collect();
        let cases: [(Entries, Entries, &str, [bool; 3]); 6] = [
            (
                &[("chosen", "1.0.0")],
                &[("chosen", "1.0.1")],
                "",
                [true, true, true],
            ),
            (
                &[("dep", "1.0.0")],
                &[("dep", "1.0.2")],
                "cargo:dep 1.0.0 -> 1.0.2",
                [true, true, true],
            ),
            (
                &[("dep", "1.0.0")],
                &[("dep", "1.1.0")],
                "cargo:dep 1.0.0 -> 1.1.0",
                [false, true, true],
            ),
            (
                &[],
                &[("dep", "1.0.0")],
                "cargo:dep added 1.0.0",
                [false, false, true],
            ),
            (
                &[("dep", "1.0.0")],
                &[],
                "cargo:dep removed 1.0.0",
                [true, true, true],
            ),
            (
                &[("dep", "1.0.0")],
                &[("dep", "1.0.1-rc.1")],
                "cargo:dep 1.0.0 -> 1.0.1-rc.1",
                [false, false, false],
            ),
        ];
        for (before, after, line, allowed) in cases {
            let mut moves = Moves::default();
            moves.compare("cargo", &versions(before), &versions(after), &chosen);
            let listed: Vec<String> = moves.found.iter().map(Movement::line).collect();
            assert_eq!(listed.join("; "), line);
            let levels = [Level::Patch, Level::Minor, Level::Major];
            assert_eq!(
                levels.map(|limit| moves.allow(Some(limit))),
                allowed,
                "{line}"
            );
            assert!(!moves.allow(None));
        }
    }
}
