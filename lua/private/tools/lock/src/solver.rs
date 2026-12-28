use alloc::collections::{BTreeMap, BTreeSet, VecDeque};

use dx_lock::{Error, Lock, Package};
use serde_json::Value as Json;

use crate::{DEPS, Lua, MANIFEST, Need, Version, describe, locked_needs, package_of};

#[derive(Clone)]
struct Rock {
    needs: Vec<Need>,
    package: Package,
}

struct Chosen {
    is_fallback: bool,
    rock: Rock,
}

#[derive(Clone)]
struct Want {
    by: Option<String>,
    need: Need,
    source: String,
}

struct Conflict {
    reason: Option<String>,
    rocks: BTreeSet<String>,
}

pub(crate) struct Solver<'a> {
    chosen: BTreeMap<String, Chosen>,
    index: Option<Json>,
    lua: &'a Lua<'a>,
    old: Option<&'a Lock>,
    read: BTreeMap<(String, String), Result<Rock, String>>,
    roots: Vec<(String, Need)>,
}

impl<'a> Solver<'a> {
    pub(crate) fn new(
        lua: &'a Lua<'a>,
        old: Option<&'a Lock>,
        mut roots: Vec<(String, Need)>,
    ) -> Self {
        roots.sort_by(|left, right| (&left.1.name, &left.0).cmp(&(&right.1.name, &right.0)));
        Self {
            chosen: BTreeMap::new(),
            index: None,
            lua,
            old,
            read: BTreeMap::new(),
            roots,
        }
    }

    pub(crate) fn solve(mut self) -> Result<Vec<Package>, Error> {
        if let Some(conflict) = self.settle()? {
            return Err(Error::new(conflict.reason.unwrap_or_default()));
        }
        Ok(self
            .chosen
            .into_values()
            .map(|chosen| chosen.rock.package)
            .collect())
    }

    fn settle(&mut self) -> Result<Option<Conflict>, Error> {
        let Some(name) = self.undecided() else {
            return Ok(None);
        };
        let wants = self.wants(&name);
        let mut conflict = Conflict {
            reason: None,
            rocks: wants.iter().filter_map(|want| want.by.clone()).collect(),
        };
        let mut is_fallback = conflict
            .rocks
            .iter()
            .any(|by| self.chosen.get(by).is_some_and(|chosen| chosen.is_fallback));
        let kept = self
            .kept(&name)
            .map(|package| package.version.clone())
            .filter(|version| allowed(&wants, version));
        for is_listed in [false, true] {
            let versions = if is_listed {
                match self.releases(&name)? {
                    Ok(found) => found
                        .into_iter()
                        .rev()
                        .filter(|version| {
                            kept.as_ref() != Some(version) && allowed(&wants, version)
                        })
                        .collect(),
                    Err(reason) if is_fallback => {
                        conflict.explain(reason);
                        break;
                    }
                    Err(reason) => return Err(Error::new(reason)),
                }
            } else {
                Vec::from_iter(kept.clone())
            };
            for version in versions {
                let rock = match self.rock(&name, &version)? {
                    Ok(rock) => rock,
                    Err(reason) if is_fallback => {
                        conflict.explain(reason);
                        continue;
                    }
                    Err(reason) => return Err(Error::new(reason)),
                };
                let _undecided = self
                    .chosen
                    .insert(name.clone(), Chosen { is_fallback, rock });
                let found = match self.clash(&name) {
                    Some(clash) => clash,
                    None => match self.settle()? {
                        None => return Ok(None),
                        Some(inner) => inner,
                    },
                };
                let _undone = self.chosen.remove(&name);
                if !found.rocks.contains(&name) {
                    return Ok(Some(found));
                }
                conflict.rocks.extend(found.rocks);
                conflict.explain(found.reason.unwrap_or_default());
                is_fallback = true;
            }
        }
        let _own = conflict.rocks.remove(&name);
        conflict.explain(format!(
            "{name} has no release that satisfies its dependencies: {}",
            listed(&wants)
        ));
        Ok(Some(conflict))
    }

    fn undecided(&self) -> Option<String> {
        let mut open: VecDeque<&str> = self
            .roots
            .iter()
            .map(|(_, need)| need.name.as_str())
            .collect();
        let mut seen = BTreeSet::new();
        while let Some(name) = open.pop_front() {
            if !seen.insert(name) {
                continue;
            }
            let Some(chosen) = self.chosen.get(name) else {
                return Some(name.to_owned());
            };
            open.extend(chosen.rock.needs.iter().map(|need| need.name.as_str()));
        }
        None
    }

    fn wants(&self, name: &str) -> Vec<Want> {
        let roots = self.roots.iter().map(|(file, need)| Want {
            by: None,
            need: need.clone(),
            source: file.clone(),
        });
        let rocks = self.chosen.iter().flat_map(|(by, chosen)| {
            chosen.rock.needs.iter().map(move |need| Want {
                by: Some(by.clone()),
                need: need.clone(),
                source: format!("{by} {}", chosen.rock.package.version),
            })
        });
        roots
            .chain(rocks)
            .filter(|want| want.need.name == name)
            .collect()
    }

    fn clash(&self, name: &str) -> Option<Conflict> {
        let needs = &self.chosen.get(name)?.rock.needs;
        needs.iter().find_map(|need| {
            let version = &self.chosen.get(&need.name)?.rock.package.version;
            if need.allows(&Version::parse(version)) {
                return None;
            }
            Some(Conflict {
                reason: Some(format!(
                    "{} {version} does not satisfy every dependency on {}: {}",
                    need.name,
                    need.name,
                    listed(&self.wants(&need.name))
                )),
                rocks: BTreeSet::from([name.to_owned(), need.name.clone()]),
            })
        })
    }

    fn kept(&self, name: &str) -> Option<&'a Package> {
        self.old?
            .packages
            .iter()
            .find(|package| package.name == name && package.extra.contains_key("lua_modules"))
    }

    fn releases(&mut self, name: &str) -> Result<Result<Vec<String>, String>, Error> {
        let index = match self.index.take() {
            Some(index) => index,
            None => serde_json::from_str(&self.lua.text(MANIFEST)?)
                .map_err(|error| Error::new(format!("{MANIFEST}: {error}")))?,
        };
        let found = Lua::releases(&index, name);
        self.index = Some(index);
        Ok(found)
    }

    fn rock(&mut self, name: &str, version: &str) -> Result<Result<Rock, String>, Error> {
        let key = (name.to_owned(), version.to_owned());
        if let Some(known) = self.read.get(&key) {
            return Ok(known.clone());
        }
        let kept = self.kept(name).filter(|package| {
            package.version == version
                && (package.deps.is_empty() || package.extra.contains_key(DEPS))
        });
        let package = if let Some(package) = kept {
            Ok(package.clone())
        } else {
            let text = self.lua.text(&format!("{name}-{version}.rockspec"))?;
            describe(name, version, &text).map(|described| package_of(name, version, described))
        };
        let found = match package {
            Ok(package) => Ok(Rock {
                needs: locked_needs(&package)?,
                package,
            }),
            Err(reason) => Err(reason),
        };
        let _new = self.read.insert(key, found.clone());
        Ok(found)
    }
}

impl Conflict {
    fn explain(&mut self, reason: String) {
        let _first = self.reason.get_or_insert(reason);
    }
}

fn allowed(wants: &[Want], version: &str) -> bool {
    let version = Version::parse(version);
    wants.iter().all(|want| want.need.allows(&version))
}

fn listed(wants: &[Want]) -> String {
    let lines: Vec<String> = wants
        .iter()
        .map(|want| format!("{} needs {}", want.source, want.need))
        .collect();
    lines.join("; ")
}
