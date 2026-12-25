use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use core::iter::once;

use crate::results::{Results, UNKNOWN_CAUSE, Unbuilt};

const NOT_CHECKED: &str = "unchecked";

const SCOPE: &str = "scope";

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scope {
    os: String,
    arch: String,
    dirs: BTreeSet<String>,
}

impl Scope {
    pub(crate) fn new(os: &str, arch: &str, dirs: &[&str]) -> Self {
        Self {
            os: os.to_owned(),
            arch: arch.to_owned(),
            dirs: dirs.iter().map(|&dir| dir.to_owned()).collect(),
        }
    }

    pub(crate) fn same_dirs(&self, other: &Self) -> bool {
        self.dirs == other.dirs
    }

    pub(crate) fn same_platform(&self, other: &Self) -> bool {
        (&self.os, &self.arch) == (&other.os, &other.arch)
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCOPE}\t{}\t{}", self.os, self.arch)?;
        for dir in &self.dirs {
            write!(f, "\t{dir}")?;
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct List {
    scope: Scope,
    checked: BTreeSet<Check>,
    manual: BTreeSet<Check>,
    skipped: BTreeSet<String>,
    unbuilt: Unbuilt,
    unchecked: BTreeSet<String>,
}

#[derive(Debug, Default)]
struct Owners<'list> {
    usual: BTreeSet<&'list str>,
    manual: BTreeSet<&'list str>,
}

impl<'list> Owners<'list> {
    fn all(&self) -> BTreeSet<&'list str> {
        &self.usual | &self.manual
    }

    fn gone(&self, now: &Self) -> BTreeSet<&'list str> {
        let mut gone = BTreeSet::new();
        if now.usual.is_subset(&self.usual) {
            gone.extend(&self.usual - &now.usual);
        }
        if now.all().is_subset(&self.all()) {
            gone.extend(&self.all() - &now.all());
        }
        gone
    }
}

impl List {
    pub(crate) fn new(
        scope: Scope,
        usual: Results,
        manual: Results,
        checkable: &[String],
    ) -> Result<Self, String> {
        let mut skipped = usual.skipped;
        skipped.extend(manual.skipped);
        let mut list = Self {
            scope,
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

    pub(crate) const fn scope(&self) -> &Scope {
        &self.scope
    }

    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        let first: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
        let [SCOPE, os, arch, ref dirs @ ..] = *first.as_slice() else {
            return Err(format!(
                "the first line does not name the platform and directories: {:?}",
                first.join("\t")
            ));
        };
        let mut list = Self {
            scope: Scope::new(os, arch, dirs),
            checked: BTreeSet::new(),
            manual: BTreeSet::new(),
            skipped: BTreeSet::new(),
            unbuilt: Unbuilt::new(),
            unchecked: BTreeSet::new(),
        };
        for line in lines {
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
                [UNBUILT, label, cause, ref more @ ..] => {
                    let causes = once(cause).chain(more.iter().copied());
                    list.unbuilt
                        .insert(label.to_owned(), causes.map(str::to_owned).collect())
                        .is_none()
                }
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

    fn owners(&self) -> BTreeMap<What<'_>, Owners<'_>> {
        let mut owners: BTreeMap<What<'_>, Owners<'_>> = BTreeMap::new();
        for check in &self.checked {
            let _new = owners
                .entry(check.what())
                .or_default()
                .usual
                .insert(&check.owner);
        }
        for check in &self.manual {
            let _new = owners
                .entry(check.what())
                .or_default()
                .manual
                .insert(&check.owner);
        }
        owners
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
            && !self.unbuilt.contains_key(label)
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
        writeln!(f, "{}", self.scope)?;
        for check in &self.checked {
            writeln!(f, "checked\t{check}")?;
        }
        for check in &self.manual {
            writeln!(f, "manual\t{check}")?;
        }
        for target in &self.skipped {
            writeln!(f, "{SKIPPED}\t{target}")?;
        }
        for (label, causes) in &self.unbuilt {
            writeln!(f, "{}", unbuilt_line(label, causes))?;
        }
        for path in &self.unchecked {
            writeln!(f, "{NOT_CHECKED}\t{path}")?;
        }
        Ok(())
    }
}

fn unbuilt_line(label: &str, causes: &BTreeSet<String>) -> String {
    format!("{UNBUILT}\t{label}\t{}", joined(causes, "\t"))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub lost: Vec<String>,
    pub owners: Vec<String>,
    pub unchecked: Vec<String>,
}

pub(crate) fn changes(before: &List, after: &List) -> Changes {
    let new = after.owners();
    let mut found = Changes {
        unchecked: after
            .unchecked
            .difference(&before.unchecked)
            .map(|path| format!("{NOT_CHECKED}\t{path}"))
            .collect(),
        ..Changes::default()
    };
    for (what, old) in before.owners() {
        let (path, tool, kind) = what;
        let line = |state: &str, owners: &BTreeSet<&str>| {
            format!("{state}\t{path}\t{tool}\t{kind}\t{}", joined(owners, " "))
        };
        let Some(now) = new.get(&what) else {
            found.lost.push(line("lost", &old.all()));
            continue;
        };
        let gone = old.gone(now);
        if !old.usual.is_empty() && now.usual.is_empty() {
            found
                .lost
                .push(line("lost, only manual targets have it", &old.usual));
        } else if !gone.is_empty() {
            found
                .lost
                .push(line("lost, only its other targets have it", &gone));
        } else if old.all() != now.all() {
            found.owners.push(format!(
                "{} -> {}",
                line("owner", &old.all()),
                joined(&now.all(), " ")
            ));
        }
    }
    found
}

fn joined<T: AsRef<str>>(texts: &BTreeSet<T>, separator: &str) -> String {
    texts
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join(separator)
}

pub(crate) fn not_covered(list: &List, others: &[&List]) -> Vec<String> {
    let missing = |gap: &str| !others.iter().any(|other| other.covers(gap));
    let skipped = list
        .skipped
        .iter()
        .filter(|gap| missing(gap))
        .map(|gap| format!("{SKIPPED}\t{gap}"));
    let unbuilt = list
        .unbuilt
        .iter()
        .filter(|(label, _)| missing(label))
        .map(|(label, causes)| unbuilt_line(label, causes));
    skipped.chain(unbuilt).collect()
}

pub(crate) fn never_built(before: &List, after: &List) -> BTreeSet<String> {
    before
        .unbuilt
        .iter()
        .filter(|(label, causes)| {
            !causes.contains(UNKNOWN_CAUSE) && after.unbuilt.get(*label) == Some(causes)
        })
        .map(|(label, causes)| unbuilt_line(label, causes))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Check, List, Scope};
    use crate::results::Results;

    #[test]
    fn a_list_is_sorted_and_names_the_files_without_a_check() {
        let list = List::new(
            Scope::new("linux", "x86_64", &["b", "a"]),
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
                unbuilt: [(
                    "//a:bad".to_owned(),
                    ["Validate //a:lib", "ANALYSIS_FAILURE //a:x"]
                        .map(str::to_owned)
                        .into(),
                )]
                .into(),
            },
            &["d.py", "e.py", "b.py", "c.md"].map(str::to_owned),
        )
        .expect("list");
        let text = list.to_string();
        assert_eq!(
            text,
            "scope\tlinux\tx86_64\ta\tb\n\
             checked\ta.py\truff\tformat\t//a:lib\n\
             checked\ta.py\truff\tlint\t//a:corpus\n\
             checked\ta.py\truff\tlint\t//a:lib\n\
             checked\tb.py\tty\ttypecheck\t//a:b\n\
             manual\ta.py\truff\tlint\t//a:manual\n\
             manual\te.py\truff\tlint\t//a:e\n\
             skipped\t//a:mac\ttool: skipped, no build\n\
             skipped\t//a:windows\n\
             unbuilt\t//a:bad\tANALYSIS_FAILURE //a:x\tValidate //a:lib\n\
             unchecked\tc.md\n\
             unchecked\td.py\n"
        );
        assert_eq!(List::parse(&text), Ok(list));
    }
}
