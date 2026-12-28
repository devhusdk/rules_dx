use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};

use dx_lock::{Error, Upgrade};
use dx_lockfiles::cabal_freeze::{self, Constraint};

pub(crate) const ANY: &str = "any.";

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
    pub fn parse(text: &str) -> Result<Self, Error> {
        let found = read(text)?;
        let mut freeze = Self {
            after: found.after,
            before: found.before,
            ..Self::default()
        };
        for Constraint { name, scope, value } in found.constraints {
            if scope == ANY {
                drop(freeze.versions.insert(name, value));
            } else {
                drop(freeze.flags.insert(format!("{scope}{name}"), Some(value)));
            }
        }
        Ok(freeze)
    }

    #[inline]
    #[must_use]
    pub fn pins(&self) -> String {
        constraints(
            self.versions
                .iter()
                .map(|(name, version)| format!("{ANY}{name} {version}")),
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
                version.map(|found| format!("{ANY}{name} {found}")),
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

pub(crate) fn read(text: &str) -> Result<cabal_freeze::Freeze, Error> {
    cabal_freeze::freeze(text).map_err(|error| Error::new(format!("the freeze file: {error}")))
}

pub(crate) fn without(text: &str, upgrade: &Upgrade<'_>) -> Result<String, Error> {
    Ok(constraints(
        read(text)?
            .constraints
            .iter()
            .filter(|constraint| !upgrade.includes(&constraint.name))
            .map(|item| format!("{}{} {}", item.scope, item.name, item.value)),
    ))
}
