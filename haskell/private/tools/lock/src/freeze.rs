use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Freeze {
    after: String,
    before: String,
    flags: BTreeMap<String, Option<String>>,
    versions: BTreeMap<String, String>,
}

impl Freeze {
    #[inline]
    pub fn merge(&mut self, other: Self) {
        if self.versions.is_empty() {
            *self = other;
            return;
        }
        for (name, version) in other.versions {
            let _pinned = self.versions.entry(name).or_insert(version);
        }
        for (name, flags) in other.flags {
            match self.flags.entry(name) {
                Entry::Vacant(free) => {
                    let _added = free.insert(flags);
                }
                Entry::Occupied(mut found) => {
                    if *found.get() != flags {
                        drop(found.insert(None));
                    }
                }
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut freeze = Self::default();
        let mut field = false;
        for line in text.split_inclusive('\n') {
            if !line.starts_with([' ', '\t']) {
                field = line.starts_with("constraints:");
            }
            if !field {
                if freeze.versions.is_empty() {
                    freeze.before.push_str(line);
                } else {
                    freeze.after.push_str(line);
                }
                continue;
            }
            let item = line
                .strip_prefix("constraints:")
                .unwrap_or(line)
                .trim()
                .trim_end_matches(',');
            let Some((name, value)) = item.split_once(' ') else {
                continue;
            };
            if let Some(package) = name.strip_prefix("any.") {
                drop(freeze.versions.insert(package.to_owned(), value.to_owned()));
            } else {
                drop(freeze.flags.insert(name.to_owned(), Some(value.to_owned())));
            }
        }
        freeze
    }

    #[inline]
    #[must_use]
    pub fn pins(&self) -> String {
        constraints(
            self.versions
                .iter()
                .map(|(name, version)| format!("any.{name} {version}")),
        )
    }

    #[inline]
    #[must_use]
    pub fn text(&self) -> String {
        let names: BTreeSet<&String> = self.versions.keys().chain(self.flags.keys()).collect();
        let items = names.into_iter().flat_map(|name| {
            let version = self.versions.get(name);
            let flags = self.flags.get(name).and_then(Option::as_ref);
            [
                version.map(|found| format!("any.{name} {found}")),
                flags.map(|found| format!("{name} {found}")),
            ]
        });
        format!(
            "{}{}{}",
            self.before,
            constraints(items.flatten()),
            self.after
        )
    }
}

#[inline]
pub(crate) fn constraints<I>(items: I) -> String
where
    I: Iterator<Item = String>,
{
    let body = items.collect::<Vec<_>>().join(",\n             ");
    if body.is_empty() {
        return body;
    }
    format!("constraints: {body}\n")
}
