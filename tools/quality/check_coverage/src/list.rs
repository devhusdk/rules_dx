use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;

use crate::results::Results;

const NOT_CHECKED: &str = "unchecked";

const SKIPPED: &str = "skipped";

const UNBUILT: &str = "unbuilt";

type What<'list> = (&'list str, &'list str, &'list str);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Check {
    pub path: String,
    pub tool: String,
    pub kind: String,
    pub owner: String,
}

impl Check {
    pub(crate) fn new([path, tool, kind, owner]: [&str; 4]) -> Self {
        Self {
            path: path.to_owned(),
            tool: tool.to_owned(),
            kind: kind.to_owned(),
            owner: owner.to_owned(),
        }
    }

    fn what(&self) -> What<'_> {
        (&self.path, &self.tool, &self.kind)
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\t{}\t{}\t{}",
            self.path, self.tool, self.kind, self.owner
        )
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct List {
    checked: BTreeSet<Check>,
    manual: BTreeSet<Check>,
    skipped: BTreeSet<String>,
    unbuilt: BTreeSet<String>,
    unchecked: BTreeSet<String>,
}

impl List {
    pub(crate) fn new(
        usual: Results,
        manual: Results,
        checkable: &[String],
    ) -> Result<Self, String> {
        let mut skipped = usual.skipped;
        skipped.extend(manual.skipped);
        let mut list = Self {
            checked: usual.checked,
            manual: manual.checked,
            skipped,
            unbuilt: manual.unbuilt,
            unchecked: BTreeSet::new(),
        };
        let covered: BTreeSet<&str> = list.checks().map(|check| check.path.as_str()).collect();
        list.unchecked = checkable
            .iter()
            .filter(|path| !covered.contains(path.as_str()))
            .cloned()
            .collect();
        list.with_checks()
    }

    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut list = Self::default();
        for line in text.lines() {
            if let Some((SKIPPED, target)) = line.split_once('\t') {
                let _new = list.skipped.insert(target.to_owned());
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let _new = match *fields.as_slice() {
                ["checked", path, tool, kind, owner] => {
                    list.checked.insert(Check::new([path, tool, kind, owner]))
                }
                ["manual", path, tool, kind, owner] => {
                    list.manual.insert(Check::new([path, tool, kind, owner]))
                }
                [UNBUILT, label] => list.unbuilt.insert(label.to_owned()),
                [NOT_CHECKED, path] => list.unchecked.insert(path.to_owned()),
                _ => return Err(format!("unknown line {line:?}")),
            };
        }
        list.with_checks()
    }

    fn with_checks(self) -> Result<Self, String> {
        if self.checked.is_empty() {
            return Err("the list has no checks".to_owned());
        }
        Ok(self)
    }

    fn checks(&self) -> impl Iterator<Item = &Check> {
        self.checked.iter().chain(&self.manual)
    }

    fn owners(&self) -> BTreeMap<What<'_>, BTreeSet<&str>> {
        let mut owners: BTreeMap<What<'_>, BTreeSet<&str>> = BTreeMap::new();
        for check in self.checks() {
            let _new = owners.entry(check.what()).or_default().insert(&check.owner);
        }
        owners
    }

    fn gaps(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let skipped = self.skipped.iter().map(|gap| (SKIPPED, gap.as_str()));
        let unbuilt = self.unbuilt.iter().map(|gap| (UNBUILT, gap.as_str()));
        skipped.chain(unbuilt)
    }

    fn covers(&self, gap: &str) -> bool {
        let (label, note) = gap.split_once('\t').unwrap_or((gap, ""));
        let subject = note.split(':').next().unwrap_or(note);
        let (tool, files) = subject.split_once(" on ").unwrap_or((subject, ""));
        let paths: BTreeSet<&str> = self
            .checks()
            .filter(|check| check.owner == label && (tool.is_empty() || check.tool == tool))
            .map(|check| check.path.as_str())
            .collect();
        !paths.is_empty()
            && !self.skipped.contains(gap)
            && !self.unbuilt.contains(label)
            && files.split_whitespace().all(|file| paths.contains(file))
    }

    pub(crate) fn summary(&self) -> String {
        format!(
            "{} checks, {} checks of manual targets, {} checkable files without a check, {} targets or tools skipped on this platform, {} manual targets that do not build",
            self.checked.len(),
            self.manual.len(),
            self.unchecked.len(),
            self.skipped.len(),
            self.unbuilt.len()
        )
    }
}

impl fmt::Display for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for check in &self.checked {
            writeln!(f, "checked\t{check}")?;
        }
        for check in &self.manual {
            writeln!(f, "manual\t{check}")?;
        }
        for target in &self.skipped {
            writeln!(f, "{SKIPPED}\t{target}")?;
        }
        for label in &self.unbuilt {
            writeln!(f, "{UNBUILT}\t{label}")?;
        }
        for path in &self.unchecked {
            writeln!(f, "{NOT_CHECKED}\t{path}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub lost: Vec<String>,
    pub owners: Vec<String>,
    pub unchecked: Vec<String>,
}

pub(crate) fn changes(before: &List, after: &List) -> Changes {
    let old = before.owners();
    let new = after.owners();
    let usual: BTreeSet<What<'_>> = before.checked.iter().map(Check::what).collect();
    let still_usual: BTreeSet<What<'_>> = after.checked.iter().map(Check::what).collect();
    let mut found = Changes {
        unchecked: after
            .unchecked
            .difference(&before.unchecked)
            .map(|path| format!("{NOT_CHECKED}\t{path}"))
            .collect(),
        ..Changes::default()
    };
    for (what, owners) in &old {
        let (path, tool, kind) = what;
        let line = |state: &str| format!("{state}\t{path}\t{tool}\t{kind}\t{}", joined(owners));
        match new.get(what) {
            None => found.lost.push(line("lost")),
            Some(_) if usual.contains(what) && !still_usual.contains(what) => {
                found.lost.push(line("lost, only manual targets have it"));
            }
            Some(now) if now != owners => {
                found
                    .owners
                    .push(format!("{} -> {}", line("owner"), joined(now)));
            }
            Some(_) => {}
        }
    }
    found
}

fn joined(owners: &BTreeSet<&str>) -> String {
    owners.iter().copied().collect::<Vec<_>>().join(" ")
}

pub(crate) fn not_covered(list: &List, others: &[&List]) -> Vec<String> {
    list.gaps()
        .filter(|(_, gap)| !others.iter().any(|other| other.covers(gap)))
        .map(|(state, gap)| format!("{state}\t{gap}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Check, List};
    use crate::results::Results;

    #[test]
    fn a_list_is_sorted_and_names_the_files_without_a_check() {
        let list = List::new(
            Results {
                checked: [
                    Check::new(["b.py", "ty", "typecheck", "//a:b"]),
                    Check::new(["a.py", "ruff", "lint", "//a:lib"]),
                    Check::new(["a.py", "ruff", "lint", "//a:corpus"]),
                    Check::new(["a.py", "ruff", "format", "//a:lib"]),
                ]
                .into(),
                skipped: ["//a:windows".to_owned()].into(),
                ..Results::default()
            },
            Results {
                checked: [
                    Check::new(["e.py", "ruff", "lint", "//a:e"]),
                    Check::new(["a.py", "ruff", "lint", "//a:manual"]),
                ]
                .into(),
                skipped: ["//a:mac\ttool: skipped, no build".to_owned()].into(),
                unbuilt: ["//a:bad".to_owned()].into(),
            },
            &["d.py", "e.py", "b.py", "c.md"].map(str::to_owned),
        )
        .expect("list");
        let text = list.to_string();
        assert_eq!(
            text,
            "checked\ta.py\truff\tformat\t//a:lib\n\
             checked\ta.py\truff\tlint\t//a:corpus\n\
             checked\ta.py\truff\tlint\t//a:lib\n\
             checked\tb.py\tty\ttypecheck\t//a:b\n\
             manual\ta.py\truff\tlint\t//a:manual\n\
             manual\te.py\truff\tlint\t//a:e\n\
             skipped\t//a:mac\ttool: skipped, no build\n\
             skipped\t//a:windows\n\
             unbuilt\t//a:bad\n\
             unchecked\tc.md\n\
             unchecked\td.py\n"
        );
        assert_eq!(List::parse(&text), Ok(list));
    }
}
