extern crate alloc;

mod classmap;
mod content_hash;
mod declarations;
mod state;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cell::OnceCell;
use core::fmt;
use core::mem;
use declarations::Declared;
use dx_lock::{
    Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec, Upgrade,
};
use dx_version_order::{ComposerConstraint as Constraint, ComposerVersion as Version};
use serde_json::{Map, Value, json};
use state::State;
use std::fs;
use std::io::{self, Cursor};
use std::path::PathBuf;

pub const METADATA: &str = "https://repo.packagist.org/p2";
const NOTIFICATION_URL: &str = "https://packagist.org/downloads/";

const ROOT: &str = "the root";

const ROUNDS: usize = 64;

const TRIES: usize = 1000;

const DUPLICATE_CLASSES: &str = "composer_duplicate_classes";

const AUTOLOAD_KINDS: [&str; 4] = ["classmap", "files", "psr-0", "psr-4"];

const MANIFEST_FIELDS: [&str; 8] = [
    "name",
    "version",
    "version_normalized",
    "type",
    "autoload",
    "require",
    "replace",
    "provide",
];

type Chosen = BTreeMap<String, Pick>;
type Pick = Rc<Release>;
type Refused = BTreeSet<(String, Version)>;
type Wanted = BTreeMap<String, Vec<Link>>;

struct Locked {
    archive: Archive,
    classes: BTreeSet<String>,
    extra: BTreeMap<String, Value>,
    is_read: bool,
    roots: BTreeSet<String>,
    whole: BTreeSet<String>,
}

impl Locked {
    fn kept(entry: &Map<String, Value>, old: &Package) -> Option<Self> {
        let roots: BTreeSet<String> = autoload_roots(entry).into_keys().collect();
        let mut extra = old.extra.clone();
        let duplicates = extra.remove(DUPLICATE_CLASSES).unwrap_or_default();
        let classes = duplicates
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(old.provides.iter().map(String::as_str))
            .filter(|name| !roots.contains(*name))
            .map(str::to_owned)
            .collect();
        Some(Self {
            archive: old.archives.first()?.clone(),
            classes,
            extra,
            is_read: false,
            whole: roots
                .iter()
                .filter(|root| old.provides.contains(root))
                .cloned()
                .collect(),
            roots,
        })
    }

    fn root_of(&self, class: &str) -> Option<&String> {
        self.roots
            .iter()
            .filter(|root| is_within(class, root))
            .max_by_key(|root| root.len())
    }

    fn mapped(&self) -> impl Iterator<Item = &String> {
        self.classes
            .iter()
            .filter(|class| self.root_of(class).is_none())
    }

    fn listed<'locked>(
        &'locked self,
        shared: &'locked BTreeSet<String>,
    ) -> impl Iterator<Item = &'locked String> {
        self.classes
            .iter()
            .filter(|class| self.root_of(class).is_none_or(|root| shared.contains(root)))
    }

    fn provides(
        &mut self,
        name: &str,
        shared: &BTreeSet<String>,
        owners: &BTreeMap<String, String>,
    ) -> Vec<String> {
        let (own, duplicates): (Vec<String>, Vec<String>) = self
            .listed(shared)
            .cloned()
            .partition(|class| owners.get(class).is_none_or(|owner| owner == name));
        if !duplicates.is_empty() {
            let _old = self
                .extra
                .insert(DUPLICATE_CLASSES.to_owned(), json!(duplicates));
        }
        let provided: BTreeSet<String> =
            self.roots.difference(shared).cloned().chain(own).collect();
        provided.into_iter().collect()
    }
}

#[derive(Clone)]
struct Clash {
    error: Error,
    ways: Vec<Refused>,
}

struct Link {
    constraint: Rc<Constraint>,
    from: String,
    requirement: String,
}

struct Need {
    constraint: Result<Rc<Constraint>, Error>,
    name: String,
    requirement: String,
}

#[derive(Clone)]
struct Offer {
    by: Option<String>,
    constraint: String,
    name: String,
    replaces: bool,
}

enum Miss {
    NoRelease,
    Unusable(Clash),
}

pub struct Php<'download> {
    download: &'download dyn Download,
    manifest: String,
    version_file: PathBuf,
    state: String,
    extensions_file: Option<PathBuf>,
}

struct Release {
    conflicts: OnceCell<Vec<Need>>,
    entry: Map<String, Value>,
    index: usize,
    metadata: Rc<str>,
    needs: OnceCell<Vec<Need>>,
    runs: bool,
    version: Version,
}

struct Search<'run> {
    conflicts: Vec<Need>,
    kept: BTreeMap<String, Version>,
    php: Version,
    pinned: &'run str,
    refused: Refused,
    releases: BTreeMap<String, Result<Vec<Pick>, Error>>,
    tries: usize,
}

struct Settled {
    chosen: Chosen,
    misses: BTreeMap<String, Miss>,
    offers: Vec<Offer>,
    wanted: Wanted,
}

struct Walk {
    first: Option<Error>,
    open: Vec<Refused>,
    tried: BTreeSet<Refused>,
}

impl From<Vec<Refused>> for Walk {
    fn from(open: Vec<Refused>) -> Self {
        Self {
            first: None,
            open,
            tried: BTreeSet::new(),
        }
    }
}

impl Walk {
    fn branch(
        &mut self,
        refused: &Refused,
        ways: impl IntoIterator<Item = Refused, IntoIter: DoubleEndedIterator>,
    ) {
        self.open
            .extend(ways.into_iter().rev().map(|way| refused | &way));
    }
}

impl fmt::Debug for Php<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Php")
            .field("manifest", &self.manifest)
            .field("version_file", &self.version_file)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl<'download> Php<'download> {
    fn read(&self, name: &str, entry: &Map<String, Value>) -> Result<Locked, Error> {
        let dist = entry
            .get("dist")
            .and_then(Value::as_object)
            .ok_or_else(|| Error::new(format!("{name} has no dist")))?;
        let url = dist.get("url").and_then(Value::as_str).unwrap_or_default();
        if dist.get("type").and_then(Value::as_str) != Some("zip") || !url.starts_with("https://") {
            return Err(Error::new(format!(
                "{name} has no https zip dist; source-only packages are not supported"
            )));
        }
        let bytes = self
            .download
            .bytes(url)
            .map_err(|error| Error::new(format!("{name}: {url}: {error}")))?;
        let names = dx_archive::zip_names(Cursor::new(&bytes))
            .map_err(|error| Error::new(format!("{name}: {url}: {error}")))?;
        if let Some(reason) = names
            .iter()
            .find_map(|member| dx_portable_name::member_name_error(member.trim_end_matches('/')))
        {
            return Err(Error::new(format!("{name}: {url}: {reason}")));
        }
        let archive = Archive {
            kind: "zip".to_owned(),
            platform: String::new(),
            sha256: dx_digest::sha256_hex(&bytes),
            sha512: String::new(),
            strip_prefix: dx_archive::top_dir(&names).unwrap_or_default().to_owned(),
            urls: vec![url.to_owned()],
        };
        let Declared {
            mut classes,
            functions,
        } = classmap::names(entry, &archive.strip_prefix, names.len(), &bytes)
            .map_err(|error| Error::new(format!("{name}: {url}: {error}")))?;
        let roots = autoload_roots(entry);
        for (prefix, dirs) in &roots {
            for dir in dirs {
                classes.extend(
                    names
                        .iter()
                        .filter_map(|member| class_in(prefix, &archive.strip_prefix, dir, member)),
                );
            }
        }
        Ok(Locked {
            archive,
            classes,
            extra: BTreeMap::from([
                ("composer_functions".to_owned(), json!(functions)),
                ("composer_manifest".to_owned(), manifest(entry)),
            ]),
            is_read: true,
            roots: roots.into_keys().collect(),
            whole: BTreeSet::new(),
        })
    }

    fn locked(
        &self,
        chosen: &Chosen,
        known: Option<&Lock>,
    ) -> Result<(BTreeMap<String, Locked>, BTreeSet<String>), Error> {
        let mut locked: BTreeMap<String, Locked> = chosen
            .iter()
            .filter_map(|(name, package)| {
                let version = package.entry.get("version").and_then(Value::as_str)?;
                let url = package.entry.get("dist")?.get("url")?.as_str()?;
                let kept = unchanged(known, name, version, url)?;
                Some((name.clone(), Locked::kept(&package.entry, kept)?))
            })
            .collect();
        loop {
            let shared = shared_namespaces(chosen, &locked);
            let unread: Vec<(&String, &Pick)> = chosen
                .iter()
                .filter(|(name, _)| {
                    locked
                        .get(*name)
                        .is_none_or(|package| needs_reading(package, &shared, &locked))
                })
                .collect();
            if unread.is_empty() {
                return Ok((locked, shared));
            }
            for (name, package) in unread {
                drop(locked.insert(name.clone(), self.read(name, &package.entry)?));
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, php_version: PathBuf, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            version_file: php_version,
            state: spec.state.first().cloned().unwrap_or_default(),
            extensions_file: None,
        }
    }

    #[inline]
    #[must_use]
    pub fn checking_extensions(mut self, loaded: PathBuf) -> Self {
        self.extensions_file = Some(loaded);
        self
    }

    fn kept_versions(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
    ) -> Result<BTreeMap<String, Version>, Error> {
        if let Some(lock) = old {
            return Ok(lock
                .packages
                .iter()
                .filter_map(|package| {
                    Some((package.name.clone(), parse_version(&package.version)?))
                })
                .collect());
        }
        let state = self.read_state(scratch)?;
        Ok(["packages", "packages-dev"]
            .into_iter()
            .filter_map(|key| state.get(key)?.as_array())
            .flatten()
            .filter_map(|package| {
                Some((
                    package_name(package)?,
                    parse_version(package.get("version")?.as_str()?)?,
                ))
            })
            .collect())
    }

    fn read_state(&self, scratch: &Scratch) -> Result<Value, Error> {
        let failed = |error: &dyn fmt::Display| Error::new(format!("{}: {error}", self.state));
        match fs::read(scratch.set().join(&self.state)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| failed(&error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Value::Null),
            Err(error) => Err(failed(&error)),
        }
    }

    fn write_state(&self, scratch: &Scratch, state: &str) -> Result<(), Error> {
        dx_atomic_fs::write_scratch(&scratch.set().join(&self.state), state.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }

    fn releases(&self, name: &str, php: &Version) -> Result<Vec<Pick>, Error> {
        let bytes = self
            .download
            .bytes(&format!("{METADATA}/{name}.json"))
            .map_err(|error| {
                if error.is_missing() {
                    Error::missing(format!(
                        "{name}: {error} on Packagist, the only repository the lock reads"
                    ))
                } else {
                    Error::new(format!("{name}: {error}"))
                }
            })?;
        let releases = expand(name, &bytes)?;
        let metadata: Rc<str> = String::from_utf8_lossy(&bytes).into();
        let mut found: Vec<Pick> = releases
            .into_iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let version = parse_version(entry.get("version")?.as_str()?)?;
                Some(Rc::new(Release {
                    conflicts: OnceCell::new(),
                    needs: OnceCell::new(),
                    runs: runs_on(php, &entry),
                    entry,
                    index,
                    metadata: Rc::clone(&metadata),
                    version,
                }))
            })
            .collect();
        found.sort_by(|left, right| right.version.cmp(&left.version));
        Ok(found)
    }

    fn select(
        &self,
        roots: &[Need],
        root_offers: &[Offer],
        conflicts: Vec<Need>,
        kept: BTreeMap<String, Version>,
    ) -> Result<Chosen, Error> {
        let pinned = fs::read_to_string(&self.version_file)
            .map_err(|error| Error::new(format!("{}: {error}", self.version_file.display())))?;
        let pinned = pinned.trim();
        let php = Version::parse(pinned)
            .ok_or_else(|| Error::new(format!("PHP {pinned:?} is not a version")))?;
        for Need {
            constraint,
            name,
            requirement,
        } in roots
        {
            if !is_php(name) && is_platform(name) {
                continue;
            }
            let constraint = constraint.as_ref().map_err(Clone::clone)?;
            if is_php(name) && !constraint.allows(&php) {
                return Err(Error::new(format!(
                    "{ROOT} requires {name} {requirement}, but the pinned PHP is {pinned}"
                )));
            }
        }
        for Need {
            constraint,
            name,
            requirement,
        } in &conflicts
        {
            let constraint = constraint.as_ref().map_err(Clone::clone)?;
            if is_php(name) && constraint.allows(&php) {
                return Err(Error::new(format!(
                    "{ROOT} conflicts with {name} {requirement}, but the pinned PHP is {pinned}"
                )));
            }
        }
        let mut search = Search {
            conflicts,
            kept,
            php,
            pinned,
            refused: Refused::new(),
            releases: BTreeMap::new(),
            tries: TRIES,
        };
        let mut walk = Walk::from(vec![Refused::new()]);
        let mut older = None;
        let mut passed: Vec<(Chosen, Error)> = Vec::new();
        while let Some(chosen) = self.next_set(roots, root_offers, &mut search, &mut walk)? {
            if let Some((error, ways)) = search.unreadable(roots, root_offers, &chosen) {
                walk.branch(&search.refused, ways);
                passed.push((chosen, error));
                continue;
            }
            let refused = search.refused.clone();
            let mut newest = chosen;
            let mut climbed = Vec::new();
            while !passed.iter().any(|better| is_older(&newest, &better.0)) {
                let Some(better) = self.newer_set(roots, root_offers, &mut search, &newest)? else {
                    return Ok(newest);
                };
                if let Some((error, _)) = search.unreadable(roots, root_offers, &better) {
                    passed.push((better, error));
                } else if climbed.iter().any(|set| same(set, &better)) {
                    return Ok(newest);
                } else {
                    climbed.push(mem::replace(&mut newest, better));
                }
            }
            search.refused = refused;
            if let Some((better, error)) = passed.iter().find(|better| is_older(&newest, &better.0))
            {
                let _first = older.get_or_insert_with(|| downgrade(&newest, better, error));
                walk.branch(&search.refused, search.newer(better));
                let error = error.clone();
                passed.push((newest, error));
            }
        }
        let first = older
            .or_else(|| Some(passed.into_iter().next()?.1))
            .or(walk.first)
            .unwrap_or_else(|| Error::new("no set of releases fits"));
        Err(if walk.open.is_empty() {
            first
        } else {
            Error::new(format!(
                "{first}; the search stopped before it tried every older release"
            ))
        })
    }

    fn next_set(
        &self,
        roots: &[Need],
        root_offers: &[Offer],
        search: &mut Search<'_>,
        walk: &mut Walk,
    ) -> Result<Option<Chosen>, Error> {
        let mut start = Chosen::new();
        while let Some(refused) = walk.open.pop() {
            if walk.tried.contains(&refused) {
                continue;
            }
            let Some(tries) = search.tries.checked_sub(1) else {
                walk.open.push(refused);
                break;
            };
            search.tries = tries;
            let _new = walk.tried.insert(refused.clone());
            search.refused = refused;
            let outcome = self.settle(roots, root_offers, search, mem::take(&mut start))?;
            if let Some(error) = search.absent(roots, root_offers) {
                return Err(error);
            }
            let clash = match outcome {
                Ok(settled) => match search.clash(&settled) {
                    Some(clash) => {
                        start = settled.chosen;
                        clash
                    }
                    None => return Ok(Some(settled.chosen)),
                },
                Err(clash) => clash,
            };
            walk.branch(&search.refused, clash.ways);
            let _first = walk.first.get_or_insert(clash.error);
        }
        Ok(None)
    }

    fn newer_set(
        &self,
        roots: &[Need],
        root_offers: &[Offer],
        search: &mut Search<'_>,
        chosen: &Chosen,
    ) -> Result<Option<Chosen>, Error> {
        search.refused = Refused::new();
        let below: Refused = chosen
            .iter()
            .flat_map(|(name, package)| {
                search
                    .usable(name, &[])
                    .filter(|release| release.version < package.version)
                    .map(|release| (name.clone(), release.version.clone()))
            })
            .collect();
        let mut walk = Walk::from(Vec::new());
        walk.branch(&below, search.newer(search.unkept(chosen)));
        while let Some(better) = self.next_set(roots, root_offers, search, &mut walk)? {
            if is_older(chosen, &better) {
                return Ok(Some(better));
            }
            walk.branch(&search.refused, search.newer(search.unkept(&better)));
        }
        if walk.open.is_empty() {
            Ok(None)
        } else {
            Err(Error::new(
                "a set fits, but the search stopped before it tried every newer release; stricter requirements in composer.json shorten the search",
            ))
        }
    }

    fn settle(
        &self,
        roots: &[Need],
        root_offers: &[Offer],
        search: &mut Search<'_>,
        start: Chosen,
    ) -> Result<Result<Settled, Clash>, Error> {
        let mut chosen = start;
        chosen.retain(|name, package| {
            !search
                .refused
                .contains(&(name.clone(), package.version.clone()))
        });
        let mut last: BTreeMap<String, Version> = BTreeMap::new();
        let mut refusals: BTreeMap<(String, Version), String> = BTreeMap::new();
        let mut moved = None;
        let mut stuck = None;
        for pass in 0..ROUNDS {
            let offers = all_offers(root_offers, &chosen);
            let wanted = wanted(roots, &offers, &chosen, pass >= ROUNDS / 2);
            let mut next = Chosen::new();
            let mut misses = BTreeMap::new();
            for (name, links) in &wanted {
                if !search.releases.contains_key(name) {
                    let releases = match self.releases(name, &search.php) {
                        Err(error) if !error.is_missing() => return Err(error),
                        releases => releases,
                    };
                    drop(search.releases.insert(name.clone(), releases));
                }
                match search.pick(name, links) {
                    Ok(package) => drop(next.insert(name.clone(), package)),
                    Err(miss) => drop(misses.insert(name.clone(), miss)),
                }
            }
            for (name, package) in &next {
                if let Some(previous) = last.insert(name.clone(), package.version.clone())
                    && previous != package.version
                {
                    let refusing = wanted
                        .get(name)
                        .into_iter()
                        .flatten()
                        .find(|link| !link.constraint.allows(&previous));
                    if let Some(link) = refusing {
                        let text = format!("{} requires {name} {}", link.from, link.requirement);
                        let _old = refusals.insert((name.clone(), previous.clone()), text);
                    }
                    let mut versions = [previous, package.version.clone()];
                    versions.sort();
                    moved = Some(versions.map(|version| (name.clone(), version)));
                }
            }
            let settled = same(&next, &chosen);
            let round = Settled {
                chosen,
                misses,
                offers,
                wanted,
            };
            if settled {
                return Ok(Ok(round));
            }
            if !round.misses.is_empty() {
                stuck = Some(round);
            }
            chosen = next;
        }
        if let Some(releases) = moved {
            return Ok(Err(Clash {
                error: search.unsettled(&releases, &refusals),
                ways: releases.map(|release| Refused::from([release])).to_vec(),
            }));
        }
        Ok(Err(stuck
            .and_then(|round| search.clash(&round))
            .unwrap_or_else(|| Clash {
                error: Error::new(format!(
                    "the requirements on {} do not settle",
                    chosen.keys().cloned().collect::<Vec<_>>().join(", ")
                )),
                ways: Vec::new(),
            })))
    }
}

impl Resolver for Php<'_> {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let document: Value = serde_json::from_str(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = document.as_object().cloned().unwrap_or_default();
        let production = links(&root, "require");
        let required: BTreeSet<(String, String)> = production
            .clone()
            .into_iter()
            .chain(links(&root, "require-dev"))
            .collect();
        let roots = Need::all(ROOT, required);
        let root_offers = offers(None, &root);
        let conflicts = Need::conflicts(ROOT, &root);
        let chosen = self.select(
            &roots,
            &root_offers,
            conflicts,
            self.kept_versions(scratch, old)?,
        )?;
        let stability = document
            .get("minimum-stability")
            .and_then(Value::as_str)
            .unwrap_or("stable");
        if stability != "stable" {
            return Err(Error::new(format!(
                "minimum-stability {stability:?} is not supported; only stable releases lock"
            )));
        }
        let offered = all_offers(&root_offers, &chosen);
        let production_set = production_closure(&production, &chosen, &offered)?;
        let (mut locked, shared) = self.locked(&chosen, known)?;
        let owners = class_owners(&load_order(&chosen), &locked, &shared);
        let mut packages = Vec::new();
        let mut state = State::after(&self.read_state(scratch)?);
        for (name, package) in &chosen {
            let version = package
                .entry
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let dev = !production_set.contains(name);
            let mut found = locked
                .remove(name)
                .ok_or_else(|| Error::new(format!("{name} was not read")))?;
            let provides = found.provides(name, &shared, &owners);
            packages.push(Package {
                archives: vec![found.archive],
                deps: edges(&chosen, &offered, &production_set, name)?,
                dev,
                extra: found.extra,
                name: name.clone(),
                provides,
                version,
            });
            let (pretty, entry) = state.package(name, &package.metadata, package.index);
            let section = if dev {
                &mut state.dev
            } else {
                &mut state.packages
            };
            drop(section.insert(pretty, entry));
        }
        self.write_state(scratch, &state.text(&text, stability))?;
        Ok(Resolution { packages })
    }

    #[inline]
    fn upgrade(&self, scratch: &Scratch, upgrade: &Upgrade<'_>) -> Result<(), Error> {
        let mut state = self.read_state(scratch)?;
        for key in ["packages", "packages-dev"] {
            if let Some(packages) = state.get_mut(key).and_then(Value::as_array_mut) {
                packages.retain(|package| {
                    package_name(package).is_none_or(|name| !upgrade.includes(&name))
                });
            }
        }
        self.write_state(scratch, &state.to_string())
    }

    #[inline]
    fn toolchain_inputs(&self) -> Vec<PathBuf> {
        vec![self.version_file.clone()]
    }

    #[inline]
    fn warnings(&self, lock: &Lock) -> Vec<String> {
        let Some(path) = &self.extensions_file else {
            return Vec::new();
        };
        match fs::read_to_string(path) {
            Ok(loaded) => missing_extensions(&loaded, lock),
            Err(error) => vec![format!(
                "PHP extensions not checked: {}: {error}",
                path.display()
            )],
        }
    }
}

fn missing_extensions(loaded: &str, lock: &Lock) -> Vec<String> {
    let loaded: BTreeSet<String> = loaded.lines().map(str::to_ascii_lowercase).collect();
    lock.packages
        .iter()
        .filter_map(|package| {
            let require = package.extra.get("composer_manifest")?.get("require")?;
            let missing: Vec<&str> = require
                .as_object()?
                .keys()
                .filter_map(|name| name.strip_prefix("ext-"))
                .filter(|name| !loaded.contains(&name.to_ascii_lowercase()))
                .collect();
            (!missing.is_empty()).then(|| {
                format!(
                    "{} {} requires PHP extensions that the pinned PHP on this machine does not \
                     provide: {}. Every target that depends on it fails to build. Remove the \
                     package from composer.json, or keep it out of deps with \
                     \"# gazelle:dx_ignore_import php <import>\" in the BUILD.bazel file",
                    package.name,
                    package.version,
                    missing.join(", ")
                )
            })
        })
        .collect()
}

impl Need {
    fn all(from: &str, requirements: impl IntoIterator<Item = (String, String)>) -> Vec<Self> {
        Self::read(requirements, |name, requirement| {
            required(from, name, requirement)
        })
    }

    fn conflicts(from: &str, entry: &Map<String, Value>) -> Vec<Self> {
        let checked = links(entry, "conflict")
            .into_iter()
            .filter(|link| is_php(&link.0) || !is_platform(&link.0));
        Self::read(checked, |name, conflict| {
            releases_in(conflict)
                .map_err(|error| Error::new(format!("{from} conflicts with {name}: {error}")))
        })
    }

    fn only_branches(&self) -> bool {
        self.constraint
            .as_ref()
            .is_ok_and(|constraint| constraint.is_empty())
    }

    fn read(
        links: impl IntoIterator<Item = (String, String)>,
        parse: impl Fn(&str, &str) -> Result<Constraint, Error>,
    ) -> Vec<Self> {
        links
            .into_iter()
            .map(|(name, requirement)| Self {
                constraint: parse(&name, &requirement).map(Rc::new),
                name,
                requirement,
            })
            .collect()
    }
}

impl Release {
    fn conflicts(&self, name: &str) -> &[Need] {
        self.conflicts
            .get_or_init(|| Need::conflicts(name, &self.entry))
    }

    fn needs(&self, name: &str) -> &[Need] {
        self.needs
            .get_or_init(|| Need::all(name, links(&self.entry, "require")))
    }
}

impl Search<'_> {
    fn absent(&self, roots: &[Need], root_offers: &[Offer]) -> Option<Error> {
        let offered = |name: &str| {
            root_offers.iter().any(|offer| offer.name == name)
                || self.releases.values().flatten().flatten().any(|release| {
                    ["replace", "provide"]
                        .iter()
                        .any(|key| link(&release.entry, key, name).is_some())
                })
        };
        roots.iter().find_map(|need| {
            let error = self.releases.get(&need.name)?.as_ref().err()?;
            (!offered(&need.name)).then(|| error.clone())
        })
    }

    fn blamed<'links>(&self, name: &str, links: &'links [Link]) -> Vec<&'links Link> {
        let mut core: Vec<&Link> = links.iter().collect();
        core.sort_by_key(|link| link.from == ROOT);
        for link in links.iter().filter(|link| link.from != ROOT) {
            let rest: Vec<&Link> = core
                .iter()
                .copied()
                .filter(|other| other.from != link.from)
                .collect();
            if !rest.is_empty() && self.usable(name, &rest).next().is_none() {
                core = rest;
            }
        }
        core
    }

    fn clash(&self, settled: &Settled) -> Option<Clash> {
        let fewest = |clashes: Vec<Clash>| clashes.into_iter().min_by_key(|clash| clash.ways.len());
        let missing = |(name, miss): (&String, &Miss)| match miss {
            Miss::NoRelease => {
                let links = settled.wanted.get(name).map_or(&[][..], Vec::as_slice);
                Clash {
                    error: self.no_release(name, links),
                    ways: self.ways(settled, name, links),
                }
            }
            Miss::Unusable(clash) => clash.clone(),
        };
        let mut clashes = self.replaced(settled);
        let any_replaced = !clashes.is_empty();
        clashes.extend(
            settled
                .misses
                .iter()
                .filter(|miss| !any_replaced || settled.replacer(miss.0).is_none())
                .map(missing),
        );
        fewest(clashes)
            .or_else(|| self.locked_twice(settled))
            .or_else(|| self.conflicting(settled))
    }

    fn conflicting(&self, settled: &Settled) -> Option<Clash> {
        let root = self.conflicts.iter().map(|conflict| (ROOT, conflict));
        let every = root.chain(settled.chosen.iter().flat_map(|(from, package)| {
            package
                .conflicts(from)
                .iter()
                .map(move |conflict| (from.as_str(), conflict))
        }));
        for (from, conflict) in every {
            let Ok(constraint) = &conflict.constraint else {
                continue;
            };
            let (name, text) = (conflict.name.as_str(), conflict.requirement.as_str());
            if name == from {
                continue;
            }
            let (other, refused): (String, Refused) = if let Some(package) =
                settled.chosen.get(name)
                && constraint.allows(&package.version)
            {
                let refused = self
                    .usable(name, &[])
                    .filter(|release| constraint.allows(&release.version))
                    .map(|release| (name.to_owned(), release.version.clone()))
                    .collect();
                (settled.label(name), refused)
            } else if let Some(offer) = settled.replacer(name)
                && let by = offer.by.as_deref().unwrap_or(ROOT)
                && by != from
                && meets(&offer.constraint, constraint)
            {
                let refused = self.refusal(by, |entry| {
                    offered(entry, "replace", name, constraint) == Some(true)
                });
                let label = settled.label(by);
                let range = &offer.constraint;
                (format!("{label}, which replaces {name} {range},"), refused)
            } else {
                continue;
            };
            let declaring = self.refusal(from, |entry| link(entry, "conflict", name) == Some(text));
            return Some(Clash {
                error: Error::new(format!(
                    "{} conflicts with {name} {text}, so {other} cannot be locked with it",
                    settled.label(from)
                )),
                ways: [refused, declaring]
                    .into_iter()
                    .filter(|way| !way.is_empty())
                    .collect(),
            });
        }
        None
    }

    fn newer<'chosen>(
        &self,
        chosen: impl IntoIterator<Item = (&'chosen String, &'chosen Pick)>,
    ) -> Vec<Refused> {
        chosen
            .into_iter()
            .filter_map(|(name, package)| {
                let (newer, older): (Vec<_>, Vec<_>) = self
                    .usable(name, &[])
                    .partition(|release| release.version > package.version);
                (!newer.is_empty()).then(|| {
                    older
                        .into_iter()
                        .map(|release| (name.clone(), release.version.clone()))
                        .collect()
                })
            })
            .collect()
    }

    fn no_release(&self, name: &str, links: &[Link]) -> Error {
        let from: BTreeSet<&str> = links.iter().map(|link| link.from.as_str()).collect();
        let from = from.into_iter().collect::<Vec<_>>().join(", ");
        if let Some(Err(error)) = self.releases.get(name) {
            return Error::missing(format!(
                "{error}; it is required by {from}. If another package provides it, require that package in composer.json"
            ));
        }
        let other_php = self
            .releases
            .get(name)
            .and_then(|found| found.as_ref().ok())
            .into_iter()
            .flatten()
            .any(|release| {
                links
                    .iter()
                    .all(|link| link.constraint.allows(&release.version))
            });
        Error::new(if other_php {
            format!(
                "{name}: no release that satisfies {from} runs on the pinned PHP {}",
                self.pinned
            )
        } else {
            format!("{name}: no stable release satisfies {from}")
        })
    }

    fn pick(&self, name: &str, links: &[Link]) -> Result<Pick, Miss> {
        let links: Vec<&Link> = links.iter().collect();
        let kept = self.kept.get(name);
        let release = self
            .usable(name, &links)
            .find(|release| kept == Some(&release.version))
            .or_else(|| self.usable(name, &links).next())
            .ok_or(Miss::NoRelease)?;
        for need in release.needs(name) {
            if !is_platform(&need.name) && need.only_branches() {
                let (dep, requirement) = (&need.name, &need.requirement);
                let error = Error::new(format!(
                    "{name} requires {dep} {requirement}, which allows no stable release"
                ));
                return Err(Miss::Unusable(Clash {
                    error,
                    ways: vec![self.requirers(name, dep, requirement)],
                }));
            }
        }
        Ok(Rc::clone(release))
    }

    fn replaced(&self, settled: &Settled) -> Vec<Clash> {
        let mut out = Vec::new();
        for (name, links) in &settled.wanted {
            let Some(offer) = settled.replacer(name) else {
                continue;
            };
            let by = offer.by.as_deref().unwrap_or(ROOT);
            for link in links {
                if settled.replacer(&link.from).is_some() {
                    continue;
                }
                let (fitting, clashing): (Vec<_>, Vec<_>) = self
                    .usable(by, &[])
                    .filter_map(|release| {
                        let fits = offered(&release.entry, "replace", name, &link.constraint)?;
                        Some((fits, release))
                    })
                    .partition(|release| release.0);
                let wanted_by = settled.wanted.get(by).map_or(&[][..], Vec::as_slice);
                let another = fitting.iter().any(|release| {
                    wanted_by
                        .iter()
                        .all(|by_link| by_link.constraint.allows(&release.1.version))
                });
                let refused = clashing
                    .into_iter()
                    .map(|release| (by.to_owned(), release.1.version.clone()))
                    .collect();
                let mut ways: Vec<Refused> =
                    [refused, self.requirers(&link.from, name, &link.requirement)]
                        .into_iter()
                        .filter(|way| !way.is_empty())
                        .collect();
                if !another {
                    ways.reverse();
                }
                out.push(Clash {
                    error: Error::new(format!(
                        "{} replaces {name} {}, but {} requires {name} {}",
                        settled.label(by),
                        offer.constraint,
                        settled.label(&link.from),
                        link.requirement
                    )),
                    ways,
                });
            }
        }
        out
    }

    fn locked_twice(&self, settled: &Settled) -> Option<Clash> {
        let mut replaced: BTreeMap<&str, &str> = BTreeMap::new();
        for offer in settled.offers.iter().filter(|offer| offer.replaces) {
            let name = offer.name.as_str();
            let by = offer.by.as_deref().unwrap_or(ROOT);
            let replacing = |package: &str| {
                self.refusal(package, |entry| link(entry, "replace", name).is_some())
            };
            if settled.chosen.contains_key(name) {
                return Some(Clash {
                    error: Error::new(format!("{by} replaces {name}, so both cannot be locked")),
                    ways: [replacing(by), self.refusal(name, |_| true)]
                        .into_iter()
                        .filter(|way| !way.is_empty())
                        .collect(),
                });
            }
            if let Some(first) = replaced.insert(name, by) {
                return Some(Clash {
                    error: Error::new(format!(
                        "{first} and {by} both replace {name}, so both cannot be locked"
                    )),
                    ways: [by, first]
                        .into_iter()
                        .map(replacing)
                        .filter(|way| !way.is_empty())
                        .collect(),
                });
            }
        }
        None
    }

    fn refusal(&self, name: &str, refuse: impl Fn(&Map<String, Value>) -> bool) -> Refused {
        self.usable(name, &[])
            .filter(|release| refuse(&release.entry))
            .map(|release| (name.to_owned(), release.version.clone()))
            .collect()
    }

    fn requirers(&self, from: &str, name: &str, requirement: &str) -> Refused {
        self.refusal(from, |entry| {
            link(entry, "require", name) == Some(requirement)
        })
    }

    fn unkept<'chosen>(
        &self,
        chosen: &'chosen Chosen,
    ) -> impl Iterator<Item = (&'chosen String, &'chosen Pick)> {
        chosen
            .iter()
            .filter(|(name, package)| self.kept.get(name.as_str()) != Some(&package.version))
    }

    fn unreadable(
        &self,
        roots: &[Need],
        root_offers: &[Offer],
        chosen: &Chosen,
    ) -> Option<(Error, Vec<Refused>)> {
        let mut first = None;
        let mut unusable = Refused::new();
        for (name, package) in chosen {
            if is_only_plugin(&package.entry) {
                let _error = first.get_or_insert_with(|| {
                    Error::new(format!(
                        "{} is a composer-plugin package that autoloads no code, and Composer plugins never run here",
                        label(chosen, name)
                    ))
                });
                unusable.append(&mut self.refusal(name, is_only_plugin));
            }
            for (need, error) in unread_requirements(name, package) {
                let _error = first.get_or_insert_with(|| error.clone());
                unusable.append(&mut self.requirers(name, &need.name, &need.requirement));
            }
            for conflict in package.conflicts(name) {
                let Err(error) = &conflict.constraint else {
                    continue;
                };
                let _error = first.get_or_insert_with(|| error.clone());
                unusable.append(&mut self.refusal(name, |entry| {
                    link(entry, "conflict", &conflict.name) == Some(&conflict.requirement)
                }));
            }
        }
        if let Some(error) = first {
            return Some((error, vec![unusable]));
        }
        let offers = all_offers(root_offers, chosen);
        let (offer, error) = requirements(roots, chosen).find_map(|(_, need)| {
            let constraint = need.constraint.as_ref().ok()?;
            met_by(&offers, chosen, &BTreeSet::new(), &need.name, constraint).err()
        })?;
        let key = if offer.replaces { "replace" } else { "provide" };
        let by = self.refusal(offer.by.as_deref().unwrap_or(ROOT), |entry| {
            link(entry, key, &offer.name) == Some(&offer.constraint)
        });
        let asked: Vec<_> = requirements(roots, chosen)
            .filter(|link| link.1.name == offer.name)
            .collect();
        let from = if asked.iter().any(|link| link.0 == ROOT) {
            Refused::new()
        } else {
            asked
                .iter()
                .flat_map(|link| self.requirers(link.0, &link.1.name, &link.1.requirement))
                .collect()
        };
        let ways = [by, from]
            .into_iter()
            .filter(|way| !way.is_empty())
            .collect();
        Some((error, ways))
    }

    fn unsettled(
        &self,
        releases: &[(String, Version); 2],
        refusals: &BTreeMap<(String, Version), String>,
    ) -> Error {
        let [older, newer] = releases;
        let name = &newer.0;
        let shown = |version: &Version| {
            self.releases
                .get(name)
                .and_then(|found| found.as_ref().ok())
                .into_iter()
                .flatten()
                .find(|release| release.version == *version)
                .and_then(|release| release.entry.get("version")?.as_str())
                .unwrap_or_default()
        };
        let why = [newer, older]
            .into_iter()
            .find_map(|release| {
                let text = refusals.get(release)?;
                Some(format!("{text}, which refuses {}", shown(&release.1)))
            })
            .unwrap_or_else(|| format!("{} and {} alternate", shown(&older.1), shown(&newer.1)));
        Error::new(format!("{name} does not settle on one version: {why}"))
    }

    fn usable<'search>(
        &'search self,
        name: &'search str,
        links: &'search [&Link],
    ) -> impl Iterator<Item = &'search Pick> {
        self.releases
            .get(name)
            .and_then(|found| found.as_ref().ok())
            .into_iter()
            .flatten()
            .filter(move |release| {
                release.runs
                    && links
                        .iter()
                        .all(|link| link.constraint.allows(&release.version))
                    && !self
                        .refused
                        .contains(&(name.to_owned(), release.version.clone()))
            })
    }

    fn ways(&self, settled: &Settled, name: &str, links: &[Link]) -> Vec<Refused> {
        let blamed = self.blamed(name, links);
        let offers = |entry: &Map<String, Value>| {
            ["replace", "provide"].iter().any(|key| {
                blamed
                    .iter()
                    .any(|wanted| offered(entry, key, name, &wanted.constraint) == Some(true))
            })
        };
        let mut ways: Vec<(&str, Refused)> = blamed
            .iter()
            .map(|link| {
                let way = self.requirers(&link.from, name, &link.requirement);
                (link.from.as_str(), way)
            })
            .chain(
                settled
                    .chosen
                    .keys()
                    .filter(|package| {
                        self.usable(package, &[])
                            .any(|release| offers(&release.entry))
                    })
                    .map(|package| {
                        let way = self.refusal(package, |entry| !offers(entry));
                        (package.as_str(), way)
                    }),
            )
            .filter(|way| !way.1.is_empty())
            .collect();
        ways.sort_by_key(|way| {
            settled
                .wanted
                .get(way.0)
                .is_some_and(|found| found.iter().any(|link| link.from == ROOT))
        });
        ways.into_iter().map(|way| way.1).collect()
    }
}

impl Settled {
    fn label(&self, name: &str) -> String {
        label(&self.chosen, name)
    }

    fn replacer(&self, name: &str) -> Option<&Offer> {
        self.offers
            .iter()
            .find(|offer| offer.replaces && offer.name == name)
    }
}

fn all_offers(root: &[Offer], chosen: &Chosen) -> Vec<Offer> {
    root.iter()
        .cloned()
        .chain(
            chosen
                .iter()
                .flat_map(|(name, package)| offers(Some(name), &package.entry)),
        )
        .collect()
}

fn downgrade(chosen: &Chosen, better: &Chosen, error: &Error) -> Error {
    let older: Vec<String> = chosen
        .iter()
        .filter(|(name, package)| {
            better
                .get(*name)
                .is_some_and(|other| package.version < other.version)
        })
        .map(|(name, _)| label(chosen, name))
        .collect();
    Error::new(format!(
        "{error}; to lock {} instead, require that in composer.json",
        older.join(", ")
    ))
}

fn edges(
    chosen: &Chosen,
    offers: &[Offer],
    production: &BTreeSet<String>,
    name: &str,
) -> Result<Vec<String>, Error> {
    let mut out = BTreeSet::new();
    let requires = chosen
        .get(name)
        .map(|package| links(&package.entry, "require"))
        .unwrap_or_default();
    for (dep, requirement) in requires {
        if is_platform(&dep) {
            continue;
        }
        let constraint = required(name, &dep, &requirement)?;
        let package = match met_by(offers, chosen, production, &dep, &constraint)
            .map_err(|unread| unread.1)?
        {
            Some(offer) => offer.by.clone(),
            None => Some(dep),
        };
        out.extend(package.filter(|found| found != name));
    }
    Ok(out.into_iter().collect())
}

#[inline]
pub fn expand(name: &str, bytes: &[u8]) -> Result<Vec<Map<String, Value>>, Error> {
    let document: Value = serde_json::from_slice(bytes)
        .map_err(|error| Error::new(format!("{name}: metadata: {error}")))?;
    let list = document
        .get("packages")
        .and_then(|packages| packages.get(name))
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new(format!("{name}: metadata lists no versions")))?;
    let minified = document.get("minified").is_some();
    let mut out: Vec<Map<String, Value>> = Vec::new();
    for item in list {
        let Some(entry) = item.as_object() else {
            return Err(Error::new(format!("{name}: metadata has a bad version")));
        };
        let mut full = if minified {
            out.last().cloned().unwrap_or_default()
        } else {
            Map::new()
        };
        for (key, value) in entry {
            if value.as_str() == Some("__unset") {
                drop(full.remove(key));
            } else {
                drop(full.insert(key.clone(), value.clone()));
            }
        }
        out.push(full);
    }
    Ok(out)
}

fn is_empty(value: &Value) -> bool {
    value.is_null()
        || value.as_str().is_some_and(str::is_empty)
        || value.as_array().is_some_and(Vec::is_empty)
        || value.as_object().is_some_and(Map::is_empty)
}

fn is_older(chosen: &Chosen, better: &Chosen) -> bool {
    let mut both = chosen
        .iter()
        .filter_map(|(name, package)| Some((&package.version, &better.get(name)?.version)));
    both.clone().any(|(version, other)| version < other)
        && both.all(|(version, other)| version <= other)
}

fn is_php(name: &str) -> bool {
    matches!(name, "php" | "php-64bit")
}

fn is_only_plugin(entry: &Map<String, Value>) -> bool {
    let autoloads = |kind: &str| {
        entry
            .get("autoload")
            .and_then(|autoload| autoload.get(kind))
            .is_some_and(|found| !is_empty(found))
    };
    entry.get("type").and_then(Value::as_str) == Some("composer-plugin")
        && !AUTOLOAD_KINDS.iter().any(|kind| autoloads(kind))
}

#[inline]
#[must_use]
pub fn is_platform(name: &str) -> bool {
    matches!(
        name,
        "php" | "php-64bit" | "php-ipv6" | "php-zts" | "php-debug" | "hhvm"
    ) || !name.contains('/')
        && ["ext-", "lib-", "composer-"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

fn label(chosen: &Chosen, name: &str) -> String {
    chosen.get(name).map_or_else(
        || name.to_owned(),
        |package| {
            let version = package.entry.get("version").and_then(Value::as_str);
            format!("{name} {}", version.unwrap_or_default())
        },
    )
}

fn link<'entry>(entry: &'entry Map<String, Value>, key: &str, name: &str) -> Option<&'entry str> {
    let requirement = entry.get(key)?.get(name)?.as_str()?;
    Some(own_version(entry, requirement))
}

fn links(entry: &Map<String, Value>, key: &str) -> BTreeMap<String, String> {
    entry
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let constraint = own_version(entry, value.as_str()?);
            Some((name.clone(), constraint.to_owned()))
        })
        .collect()
}

#[inline]
#[must_use]
pub fn manifest(entry: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    for key in MANIFEST_FIELDS {
        if let Some(value) = entry.get(key).filter(|value| !is_empty(value)) {
            drop(out.insert(key.to_owned(), value.clone()));
        }
    }
    if !out.contains_key("type") {
        drop(out.insert("type".to_owned(), json!("library")));
    }
    Value::Object(out)
}

fn meets(offered: &str, constraint: &Constraint) -> bool {
    range(offered).map_or(true, |found| constraint.overlaps(&found))
}

fn met_by<'offers>(
    offers: &'offers [Offer],
    chosen: &Chosen,
    preferred: &BTreeSet<String>,
    name: &str,
    constraint: &Constraint,
) -> Result<Option<&'offers Offer>, (&'offers Offer, Error)> {
    let find = |replaces: bool| {
        let mut found = None;
        let mut unread = None;
        for offer in offers {
            if offer.name != name || offer.replaces != replaces {
                continue;
            }
            let offered = match range(&offer.constraint) {
                Ok(offered) => offered,
                Err(error) => {
                    let by = label(chosen, offer.by.as_deref().unwrap_or(ROOT));
                    let verb = if replaces { "replaces" } else { "provides" };
                    let _error = unread.get_or_insert_with(|| {
                        (offer, Error::new(format!("{by} {verb} {name}: {error}")))
                    });
                    continue;
                }
            };
            if !constraint.overlaps(&offered) {
                continue;
            }
            if offer.by.as_ref().is_none_or(|by| preferred.contains(by)) {
                return Ok(Some(offer));
            }
            found = found.or(Some(offer));
        }
        match (found, unread) {
            (None, Some(unread)) => Err(unread),
            (found, _) => Ok(found),
        }
    };
    if let Some(offer) = find(true)? {
        return Ok(Some(offer));
    }
    if chosen
        .get(name)
        .is_some_and(|package| constraint.allows(&package.version))
    {
        return Ok(None);
    }
    find(false)
}

fn autoload_roots(entry: &Map<String, Value>) -> BTreeMap<String, Vec<&str>> {
    let mut roots: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let psr4 = entry
        .get("autoload")
        .and_then(|autoload| autoload.get("psr-4"))
        .and_then(Value::as_object);
    for (prefix, dirs) in psr4.into_iter().flatten() {
        let prefix = prefix.trim_end_matches('\\');
        if prefix.is_empty() {
            continue;
        }
        let dirs = match dirs {
            Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
            one => Vec::from_iter(one.as_str()),
        };
        roots.entry(prefix.to_owned()).or_default().extend(dirs);
    }
    roots
}

fn is_within(class: &str, namespace: &str) -> bool {
    class
        .strip_prefix(namespace)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

fn shared_namespaces(chosen: &Chosen, locked: &BTreeMap<String, Locked>) -> BTreeSet<String> {
    let classes: BTreeSet<&String> = locked.values().flat_map(Locked::mapped).collect();
    let mut seen = BTreeSet::new();
    chosen
        .values()
        .flat_map(|package| autoload_roots(&package.entry).into_keys())
        .filter(|prefix| !seen.insert(prefix.clone()) || classes.contains(prefix))
        .collect()
}

fn needs_reading(
    package: &Locked,
    shared: &BTreeSet<String>,
    locked: &BTreeMap<String, Locked>,
) -> bool {
    !package.is_read
        && (!package.whole.is_disjoint(shared)
            || locked.values().flat_map(Locked::mapped).any(|class| {
                package
                    .root_of(class)
                    .is_some_and(|root| !shared.contains(root))
            }))
}

fn load_order(chosen: &Chosen) -> Vec<&str> {
    let mut users: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (name, package) in chosen {
        for required in links(&package.entry, "require").into_keys() {
            users.entry(required).or_default().push(name);
        }
    }
    let mut weights = BTreeMap::new();
    let mut order: Vec<&str> = chosen.keys().map(String::as_str).collect();
    order.sort_by_cached_key(|name| (load_weight(name, &users, &mut weights), *name));
    order.reverse();
    order
}

fn load_weight<'name>(
    name: &'name str,
    users: &BTreeMap<String, Vec<&'name str>>,
    weights: &mut BTreeMap<&'name str, i64>,
) -> i64 {
    if let Some(weight) = weights.get(name) {
        return *weight;
    }
    let _cycle = weights.insert(name, 0);
    let mut weight = 0_i64;
    for user in users.get(name).into_iter().flatten() {
        weight = weight
            .saturating_add(load_weight(user, users, weights))
            .saturating_sub(1);
    }
    let _computing = weights.insert(name, weight);
    weight
}

fn class_owners(
    order: &[&str],
    locked: &BTreeMap<String, Locked>,
    shared: &BTreeSet<String>,
) -> BTreeMap<String, String> {
    let ordered = || {
        order
            .iter()
            .filter_map(|name| Some((*name, locked.get(*name)?)))
    };
    let mut owners = BTreeMap::new();
    let mapped: BTreeSet<&String> = locked.values().flat_map(Locked::mapped).collect();
    for (name, package) in ordered() {
        for class in &package.classes {
            let is_claimed = package
                .root_of(class)
                .is_some_and(|root| shared.contains(root) || mapped.contains(class));
            if is_claimed && !owners.contains_key(class) {
                drop(owners.insert(class.clone(), name.to_owned()));
            }
        }
    }
    for (name, package) in ordered() {
        for class in package.mapped() {
            if !owners.contains_key(class) {
                drop(owners.insert(class.clone(), name.to_owned()));
            }
        }
    }
    owners
}

fn class_in(prefix: &str, strip_prefix: &str, dir: &str, member: &str) -> Option<String> {
    let below = strip_prefix
        .split('/')
        .chain(dir.split('/'))
        .filter(|part| !matches!(*part, "" | "."))
        .try_fold(member, |rest, part| {
            rest.strip_prefix(part)?.strip_prefix('/')
        })?;
    let class = below.strip_suffix(".php")?;
    let is_name = |part: &str| {
        !part.starts_with(|first: char| first.is_ascii_digit())
            && !part.is_empty()
            && part
                .chars()
                .all(|letter| letter == '_' || letter.is_ascii_alphanumeric() || !letter.is_ascii())
    };
    class
        .split('/')
        .all(is_name)
        .then(|| format!("{prefix}\\{}", class.replace('/', "\\")))
}

fn offered(
    entry: &Map<String, Value>,
    key: &str,
    name: &str,
    constraint: &Constraint,
) -> Option<bool> {
    Some(meets(link(entry, key, name)?, constraint))
}

fn offers(by: Option<&str>, entry: &Map<String, Value>) -> Vec<Offer> {
    [("replace", true), ("provide", false)]
        .into_iter()
        .flat_map(|(key, replaces)| {
            links(entry, key)
                .into_iter()
                .map(move |(name, constraint)| (name, constraint, replaces))
        })
        .filter(|link| by != Some(link.0.as_str()))
        .map(|(name, constraint, replaces)| Offer {
            by: by.map(str::to_owned),
            constraint,
            name,
            replaces,
        })
        .collect()
}

fn own_version<'entry>(entry: &'entry Map<String, Value>, constraint: &'entry str) -> &'entry str {
    if constraint == "self.version" {
        entry
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("1.0.0")
    } else {
        constraint
    }
}

fn package_name(package: &Value) -> Option<String> {
    Some(package.get("name")?.as_str()?.to_ascii_lowercase())
}

fn parse_version(text: &str) -> Option<Version> {
    Version::parse(text).filter(|version| !version.is_prerelease())
}

fn production_closure(
    production: &BTreeMap<String, String>,
    chosen: &Chosen,
    offers: &[Offer],
) -> Result<BTreeSet<String>, Error> {
    let mut reached = BTreeSet::new();
    let mut queue: Vec<(String, String, String)> = production
        .iter()
        .map(|(name, constraint)| (ROOT.to_owned(), name.clone(), constraint.clone()))
        .collect();
    let mut provided = Vec::new();
    loop {
        let (link, wait) = if let Some(link) = queue.pop() {
            (link, true)
        } else if let Some(link) = provided.pop() {
            (link, false)
        } else {
            return Ok(reached);
        };
        if is_platform(&link.1) {
            continue;
        }
        let constraint = required(&link.0, &link.1, &link.2)?;
        let offer =
            met_by(offers, chosen, &reached, &link.1, &constraint).map_err(|unread| unread.1)?;
        if wait && offer.is_some_and(|found| !found.replaces) {
            provided.push(link);
            continue;
        }
        let package = offer.map_or(Some(link.1), |found| found.by.clone());
        if let Some(name) = package
            && reached.insert(name.clone())
            && let Some(found) = chosen.get(&name)
        {
            for (dep, requirement) in links(&found.entry, "require") {
                queue.push((name.clone(), dep, requirement));
            }
        }
    }
}

fn range(text: &str) -> Result<Constraint, String> {
    let constraint = Constraint::parse(text)?;
    match constraint.branch() {
        Some(branch) => Err(format!(
            "{branch:?} is a branch, and only stable releases lock"
        )),
        None => Ok(constraint),
    }
}

fn releases_in(text: &str) -> Result<Constraint, String> {
    Constraint::parse(text).map(Constraint::without_branches)
}

fn required(from: &str, name: &str, requirement: &str) -> Result<Constraint, Error> {
    let parsed = if from == ROOT {
        range(requirement).and_then(|constraint| match constraint.prerelease() {
            Some(stability) if !is_php(name) => Err(format!(
                "{requirement:?} asks for {stability} versions, and only stable releases lock"
            )),
            _ => Ok(constraint),
        })
    } else {
        releases_in(requirement)
    };
    parsed.map_err(|error| Error::new(format!("{from} requires {name}: {error}")))
}

fn requirements<'set>(
    roots: &'set [Need],
    chosen: &'set Chosen,
) -> impl Iterator<Item = (&'set str, &'set Need)> {
    let root = roots.iter().map(|need| (ROOT, need));
    root.chain(chosen.iter().flat_map(|(from, package)| {
        package
            .needs(from)
            .iter()
            .map(move |need| (from.as_str(), need))
    }))
    .filter(|link| !is_platform(&link.1.name))
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "php_lock",
        ["--php-version", "--php-extensions"],
        args,
        |[php_version, extensions], rest| {
            dx_lock::run_hub("composer", Spec::from, rest, |_, spec, http| {
                Box::new(Php::new(spec, php_version, http).checking_extensions(extensions))
            })
        },
    )
}

fn runs_on(php: &Version, entry: &Map<String, Value>) -> bool {
    let all = |key: &str, allowed: bool| {
        links(entry, key)
            .iter()
            .filter(|link| is_php(link.0))
            .all(|link| releases_in(link.1).map_or(true, |found| found.allows(php) == allowed))
    };
    all("require", true) && all("conflict", false)
}

fn same(left: &Chosen, right: &Chosen) -> bool {
    left.len() == right.len()
        && left.iter().all(|(name, package)| {
            right
                .get(name)
                .is_some_and(|other| other.version == package.version)
        })
}

fn unchanged<'lock>(
    known: Option<&'lock Lock>,
    name: &str,
    version: &str,
    url: &str,
) -> Option<&'lock Package> {
    known?
        .locked(name, version, url)
        .filter(|package| package.extra.contains_key("composer_manifest"))
}

fn unread_requirements<'release>(
    name: &str,
    package: &'release Release,
) -> impl Iterator<Item = (&'release Need, &'release Error)> {
    package
        .needs(name)
        .iter()
        .filter(|need| is_php(&need.name) || !is_platform(&need.name))
        .filter_map(|need| Some((need, need.constraint.as_ref().err()?)))
}

fn wanted(roots: &[Need], offers: &[Offer], chosen: &Chosen, keep_offering: bool) -> Wanted {
    let mut wanted = Wanted::new();
    let mut queue: Vec<(&str, &Need)> = roots.iter().map(|need| (ROOT, need)).collect();
    let mut visited = BTreeSet::new();
    while let Some((from, need)) = queue.pop() {
        let name = need.name.as_str();
        if is_platform(name) {
            continue;
        }
        let Ok(constraint) = &need.constraint else {
            continue;
        };
        let offer = met_by(offers, chosen, &BTreeSet::new(), name, constraint)
            .unwrap_or_else(|unread| Some(unread.0));
        let package = if let Some(found) = offer {
            let Some(by) = found.by.as_deref().filter(|_| keep_offering) else {
                continue;
            };
            let _links = wanted.entry(by.to_owned()).or_default();
            by
        } else {
            wanted.entry(name.to_owned()).or_default().push(Link {
                constraint: Rc::clone(constraint),
                from: from.to_owned(),
                requirement: need.requirement.clone(),
            });
            name
        };
        if visited.insert(package)
            && let Some(found) = chosen.get(package)
        {
            queue.extend(found.needs(package).iter().map(|dep| (package, dep)));
        }
    }
    wanted
}
