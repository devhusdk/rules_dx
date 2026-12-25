use alloc::collections::BTreeSet;
use core::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Check {
    pub path: String,
    pub tool: String,
    pub kind: String,
}

impl Check {
    fn new(path: &str, tool: &str, kind: &str) -> Self {
        Self {
            path: path.to_owned(),
            tool: tool.to_owned(),
            kind: kind.to_owned(),
        }
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\t{}\t{}", self.path, self.tool, self.kind)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct List {
    checked: BTreeSet<Check>,
    manual: BTreeSet<Check>,
    unbuilt: BTreeSet<String>,
    unchecked: BTreeSet<String>,
}

impl List {
    pub(crate) fn new(
        checked: BTreeSet<Check>,
        mut manual: BTreeSet<Check>,
        unbuilt: BTreeSet<String>,
        checkable: &[String],
    ) -> Result<Self, String> {
        manual.retain(|check| !checked.contains(check));
        let covered: BTreeSet<&str> = checked
            .iter()
            .chain(&manual)
            .map(|check| check.path.as_str())
            .collect();
        let unchecked = checkable
            .iter()
            .filter(|path| !covered.contains(path.as_str()))
            .cloned()
            .collect();
        Self {
            checked,
            manual,
            unbuilt,
            unchecked,
        }
        .with_checks()
    }

    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut list = Self::default();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let _new = match fields.as_slice() {
                ["checked", path, tool, kind] => list.checked.insert(Check::new(path, tool, kind)),
                ["manual", path, tool, kind] => list.manual.insert(Check::new(path, tool, kind)),
                ["unbuilt", label] => list.unbuilt.insert((*label).to_owned()),
                ["unchecked", path] => list.unchecked.insert((*path).to_owned()),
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

    pub(crate) fn summary(&self) -> String {
        format!(
            "{} checks, {} checks of manual fixtures only, {} checkable files without a check, {} manual fixtures that do not build",
            self.checked.len(),
            self.manual.len(),
            self.unchecked.len(),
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
        for label in &self.unbuilt {
            writeln!(f, "unbuilt\t{label}")?;
        }
        for path in &self.unchecked {
            writeln!(f, "unchecked\t{path}")?;
        }
        Ok(())
    }
}

pub(crate) fn lost(before: &List, after: &List) -> Vec<String> {
    let checked = before.checked.difference(&after.checked);
    let manual = before
        .manual
        .iter()
        .filter(|check| !after.manual.contains(check) && !after.checked.contains(check));
    let unbuilt = after.unbuilt.difference(&before.unbuilt);
    checked
        .map(|check| format!("checked\t{check}"))
        .chain(manual.map(|check| format!("manual\t{check}")))
        .chain(unbuilt.map(|label| format!("unbuilt\t{label}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Check, List};

    #[test]
    fn a_list_is_sorted_and_names_the_files_without_a_check() {
        let list = List::new(
            [
                Check::new("b.py", "ty", "typecheck"),
                Check::new("a.py", "ruff", "lint"),
                Check::new("a.py", "ruff", "format"),
            ]
            .into(),
            [
                Check::new("e.py", "ruff", "lint"),
                Check::new("a.py", "ruff", "lint"),
            ]
            .into(),
            ["//a:bad".to_owned()].into(),
            &["d.py", "e.py", "b.py", "c.md"].map(str::to_owned),
        )
        .expect("list");
        let text = list.to_string();
        assert_eq!(
            text,
            "checked\ta.py\truff\tformat\n\
             checked\ta.py\truff\tlint\n\
             checked\tb.py\tty\ttypecheck\n\
             manual\te.py\truff\tlint\n\
             unbuilt\t//a:bad\n\
             unchecked\tc.md\n\
             unchecked\td.py\n"
        );
        assert_eq!(List::parse(&text), Ok(list));
    }
}
