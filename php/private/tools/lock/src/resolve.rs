#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cmp::Ordering;
use core::fmt::{self, Write as _};
use core::mem;
use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use dx_semver::Version;
use md5::{Digest as _, Md5};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::{self, Cursor, Write as _};
use std::path::PathBuf;

pub const METADATA: &str = "https://repo.packagist.org/p2";

const ROOT: &str = "the root";

const ROUNDS: usize = 64;

const TRIES: usize = 1000;

const BRANCH: u64 = 9_999_999;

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

const RELEVANT: [&str; 10] = [
    "name",
    "version",
    "require",
    "require-dev",
    "conflict",
    "replace",
    "provide",
    "minimum-stability",
    "prefer-stable",
    "repositories",
];

type Bound = [u64; 4];
type Chosen = BTreeMap<String, Pick>;
type Comparator = (Op, Version);
type Refused = BTreeSet<(String, Version)>;
type Roots = BTreeSet<(String, String)>;
type Wanted = BTreeMap<String, Vec<Link>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Op {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
}

#[derive(Clone)]
struct Clash {
    error: Error,
    ways: Vec<Refused>,
}

struct Link {
    constraint: Constraint,
    from: String,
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

struct Pick {
    entry: Rc<Map<String, Value>>,
    version: Version,
}

enum Fault {
    Branch(String),
    Unread(String),
}

struct Partial {
    bound: Bound,
    branch: bool,
    count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Constraint(Vec<Vec<Comparator>>);

pub struct Php<'download> {
    download: &'download dyn Download,
    manifest: String,
    version_file: PathBuf,
    state: String,
}

struct Release {
    entry: Rc<Map<String, Value>>,
    runs: bool,
    version: Version,
}

struct Search<'run> {
    kept: BTreeMap<&'run str, Version>,
    php: Version,
    pinned: &'run str,
    refused: Refused,
    releases: BTreeMap<String, Result<Vec<Release>, Error>>,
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

impl Constraint {
    #[inline]
    #[must_use]
    pub fn allows(&self, version: &Version) -> bool {
        self.0
            .iter()
            .any(|all| all.iter().all(|comparator| satisfies(version, comparator)))
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.0.iter().any(|all| {
            other.0.iter().any(|others| {
                all.iter()
                    .all(|left| others.iter().all(|right| compatible(left, right)))
            })
        })
    }

    #[inline]
    pub fn parse(text: &str) -> Result<Self, String> {
        alternatives(text)
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
            .map_err(Fault::text)
    }

    fn stable(text: &str) -> Result<Self, String> {
        alternatives(text)
            .filter(|found| !matches!(found, Err(Fault::Branch(_))))
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
            .map_err(Fault::text)
    }
}

impl From<String> for Fault {
    fn from(text: String) -> Self {
        Self::Unread(text)
    }
}

impl Fault {
    fn text(self) -> String {
        match self {
            Self::Branch(text) => {
                format!("{text:?} is a branch, and only stable releases lock")
            }
            Self::Unread(text) => text,
        }
    }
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
    fn archive(&self, name: &str, entry: &Map<String, Value>) -> Result<Archive, Error> {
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
        Ok(Archive {
            kind: "zip".to_owned(),
            platform: String::new(),
            sha256: dx_digest::sha256_hex(&bytes),
            strip_prefix: dx_archive::top_dir(&names).unwrap_or_default().to_owned(),
            urls: vec![url.to_owned()],
        })
    }

    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, php_version: PathBuf, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            version_file: php_version,
            state: spec.state.first().cloned().unwrap_or_default(),
        }
    }

    fn releases(&self, name: &str, php: &Version) -> Result<Vec<Release>, Error> {
        let bytes = self
            .download
            .bytes(&format!("{METADATA}/{name}.json"))
            .map_err(|error| {
                let text = format!("{name}: {error}");
                if error.is_missing() {
                    Error::missing(text)
                } else {
                    Error::new(text)
                }
            })?;
        let mut found: Vec<Release> = expand(name, &bytes)?
            .into_iter()
            .filter_map(|entry| {
                let version = parse_version(entry.get("version")?.as_str()?)?;
                Some(Release {
                    runs: runs_on(php, &entry),
                    entry: Rc::new(entry),
                    version,
                })
            })
            .collect();
        found.sort_by(|left, right| right.version.cmp(&left.version));
        Ok(found)
    }

    fn select(
        &self,
        roots: &Roots,
        root_offers: &[Offer],
        old: Option<&Lock>,
    ) -> Result<Chosen, Error> {
        let pinned = fs::read_to_string(&self.version_file)
            .map_err(|error| Error::new(format!("{}: {error}", self.version_file.display())))?;
        let pinned = pinned.trim();
        let php =
            Version::parse(pinned).map_err(|error| Error::new(format!("PHP {pinned}: {error}")))?;
        for (name, requirement) in roots {
            if !is_php(name) && is_platform(name) {
                continue;
            }
            let constraint = required(ROOT, name, requirement)?;
            if is_php(name) && !constraint.allows(&php) {
                return Err(Error::new(format!(
                    "{ROOT} requires {name} {requirement}, but the pinned PHP is {pinned}"
                )));
            }
        }
        let kept = old
            .into_iter()
            .flat_map(|lock| &lock.packages)
            .filter_map(|package| Some((package.name.as_str(), parse_version(&package.version)?)))
            .collect();
        let mut search = Search {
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
        roots: &Roots,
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
        roots: &Roots,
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
        roots: &Roots,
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
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let document: Value = serde_json::from_str(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = document.as_object().cloned().unwrap_or_default();
        let production = links(&root, "require");
        let roots: Roots = production
            .clone()
            .into_iter()
            .chain(links(&root, "require-dev"))
            .collect();
        let root_offers = offers(None, &root);
        let chosen = self.select(&roots, &root_offers, old)?;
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
        let mut packages = Vec::new();
        let mut locked: Vec<Value> = Vec::new();
        let mut locked_dev: Vec<Value> = Vec::new();
        for (name, package) in &chosen {
            let version = package
                .entry
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let url = package
                .entry
                .get("dist")
                .and_then(|dist| dist.get("url"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let dev = !production_set.contains(name);
            let kept = unchanged(old, name, &version, url)
                .and_then(|kept| Some((kept.archives.first()?.clone(), kept.extra.clone())));
            let (archive, extra) = if let Some(found) = kept {
                found
            } else {
                let extra =
                    BTreeMap::from([("composer_manifest".to_owned(), manifest(&package.entry))]);
                (self.archive(name, &package.entry)?, extra)
            };
            packages.push(Package {
                archives: vec![archive],
                deps: edges(&chosen, &offered, &production_set, name)?,
                dev,
                extra,
                name: name.clone(),
                provides: namespaces(&package.entry),
                version,
            });
            if dev {
                locked_dev.push(state_entry(&package.entry));
            } else {
                locked.push(state_entry(&package.entry));
            }
        }
        let state = lock_state(&document, stability, &locked, &locked_dev);
        fs::write(scratch.set().join(&self.state), to_php_json(&state))
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
    }

    #[inline]
    fn toolchain_inputs(&self) -> Vec<PathBuf> {
        vec![self.version_file.clone()]
    }
}

impl Search<'_> {
    fn absent(&self, roots: &Roots, root_offers: &[Offer]) -> Option<Error> {
        let offered = |name: &str| {
            root_offers.iter().any(|offer| offer.name == name)
                || self.releases.values().flatten().flatten().any(|release| {
                    ["replace", "provide"]
                        .iter()
                        .any(|key| link(&release.entry, key, name).is_some())
                })
        };
        roots.iter().find_map(|(name, _)| {
            let error = self.releases.get(name)?.as_ref().err()?;
            (!offered(name)).then(|| error.clone())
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
        fewest(clashes).or_else(|| self.locked_twice(settled))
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
        let Release { entry, version, .. } = self
            .usable(name, &links)
            .find(|release| kept == Some(&release.version))
            .or_else(|| self.usable(name, &links).next())
            .ok_or(Miss::NoRelease)?;
        let entry = Rc::clone(entry);
        let version = version.clone();
        for (dep, requirement) in self::links(&entry, "require") {
            if !is_platform(&dep) && only_branches(&requirement) {
                let error = Error::new(format!(
                    "{name} requires {dep} {requirement}, which allows no stable release"
                ));
                return Err(Miss::Unusable(Clash {
                    error,
                    ways: vec![self.requirers(name, &dep, &requirement)],
                }));
            }
        }
        Ok(Pick { entry, version })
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
        roots: &Roots,
        root_offers: &[Offer],
        chosen: &Chosen,
    ) -> Option<(Error, Vec<Refused>)> {
        let mut first = None;
        let mut unusable = Refused::new();
        for (name, package) in chosen {
            if is_plugin(&package.entry) {
                let _error = first.get_or_insert_with(|| {
                    Error::new(format!(
                        "{} is a composer-plugin package",
                        label(chosen, name)
                    ))
                });
                unusable.append(&mut self.refusal(name, is_plugin));
            }
            for (dep, requirement, error) in unread_requirements(name, &package.entry) {
                let _error = first.get_or_insert(error);
                unusable.append(&mut self.requirers(name, &dep, &requirement));
            }
        }
        if let Some(error) = first {
            return Some((error, vec![unusable]));
        }
        let offers = all_offers(root_offers, chosen);
        let (offer, error) =
            requirements(roots, chosen).find_map(|(from, name, requirement)| {
                let constraint = required(&from, &name, &requirement).ok()?;
                met_by(&offers, chosen, &BTreeSet::new(), &name, &constraint).err()
            })?;
        let key = if offer.replaces { "replace" } else { "provide" };
        let by = self.refusal(offer.by.as_deref().unwrap_or(ROOT), |entry| {
            link(entry, key, &offer.name) == Some(&offer.constraint)
        });
        let asked: Vec<_> = requirements(roots, chosen)
            .filter(|link| link.1 == offer.name)
            .collect();
        let from = if asked.iter().any(|link| link.0 == ROOT) {
            Refused::new()
        } else {
            asked
                .iter()
                .flat_map(|link| self.requirers(&link.0, &link.1, &link.2))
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
    ) -> impl Iterator<Item = &'search Release> {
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

fn alternatives(text: &str) -> impl Iterator<Item = Result<Vec<Comparator>, Fault>> {
    let several = text.contains('|');
    text.replace("||", "|")
        .split('|')
        .map(|part| {
            let part = part.trim();
            if several && part.is_empty() {
                Err(format!("{text:?} has an empty alternative").into())
            } else {
                conjunction(part)
            }
        })
        .collect::<Vec<_>>()
        .into_iter()
}

fn atom(text: &str) -> Result<Vec<Comparator>, Fault> {
    let head = text.split('@').next().unwrap_or(text);
    if matches!(head, "*" | "") {
        return Ok(Vec::new());
    }
    for (prefix, op) in [
        (">=", Op::Ge),
        ("<=", Op::Le),
        ("!=", Op::Ne),
        ("<>", Op::Ne),
        (">", Op::Gt),
        ("<", Op::Lt),
        ("==", Op::Eq),
        ("=", Op::Eq),
    ] {
        if let Some(rest) = head.strip_prefix(prefix) {
            let bound = rest.trim();
            if is_branch(bound) {
                match op {
                    Op::Eq => return Err(Fault::Branch(text.to_owned())),
                    Op::Ne => return Ok(Vec::new()),
                    Op::Ge | Op::Gt | Op::Le | Op::Lt => {}
                }
            }
            let release = bound
                .strip_suffix("-dev")
                .filter(|_| matches!(op, Op::Ge | Op::Lt) && branch_series(bound).is_none());
            return Ok(vec![comparator(
                op,
                partial(release.unwrap_or(bound))?.bound,
            )?]);
        }
    }
    if let Some(rest) = head.strip_prefix('^') {
        let low = partial(rest)?;
        let at = (0..low.count)
            .find(|&at| low.bound.get(at).is_some_and(|&part| part != 0))
            .unwrap_or_else(|| low.count.saturating_sub(1));
        return Ok(vec![
            comparator(Op::Ge, low.bound)?,
            comparator(Op::Lt, bump(low.bound, at)?)?,
        ]);
    }
    if let Some(rest) = head.strip_prefix('~') {
        let low = partial(rest)?;
        let fixed = low.count.saturating_sub(if low.branch { 1 } else { 2 });
        return Ok(vec![
            comparator(Op::Ge, low.bound)?,
            comparator(Op::Lt, bump(low.bound, fixed)?)?,
        ]);
    }
    if is_branch(head) {
        return Err(Fault::Branch(text.to_owned()));
    }
    let low = partial(head)?;
    if head.contains(['*', 'x', 'X']) {
        return Ok(vec![
            comparator(Op::Ge, low.bound)?,
            comparator(Op::Lt, bump(low.bound, last_part(low.count)?)?)?,
        ]);
    }
    Ok(vec![comparator(Op::Eq, low.bound)?])
}

fn branch_series(text: &str) -> Option<&str> {
    let series = text.strip_suffix("dev")?;
    series
        .strip_suffix(['.', '-'])
        .unwrap_or(series)
        .strip_suffix(['*', 'x', 'X'])?
        .strip_suffix('.')
}

fn bump(version: Bound, index: usize) -> Result<Bound, String> {
    let next = version
        .get(index)
        .ok_or_else(|| format!("version part {index} is out of range"))?
        .saturating_add(1);
    let mut out = [0u64; 4];
    for (at, (slot, part)) in out.iter_mut().zip(version).enumerate() {
        *slot = match at.cmp(&index) {
            Ordering::Less => part,
            Ordering::Equal => next,
            Ordering::Greater => 0,
        };
    }
    Ok(out)
}

fn comparator(op: Op, bound: Bound) -> Result<Comparator, String> {
    let text = bound.map(|part| part.to_string()).join(".");
    Version::parse(&text)
        .map(|version| (op, version))
        .map_err(|error| error.to_string())
}

fn compatible(left: &Comparator, right: &Comparator) -> bool {
    match (left.0, right.0) {
        (Op::Eq, _) => satisfies(&left.1, right),
        (_, Op::Eq) => satisfies(&right.1, left),
        (Op::Ge, Op::Le) => left.1 <= right.1,
        (Op::Le, Op::Ge) => left.1 >= right.1,
        (Op::Ge | Op::Gt, Op::Le | Op::Lt) => left.1 < right.1,
        (Op::Le | Op::Lt, Op::Ge | Op::Gt) => left.1 > right.1,
        (Op::Ne, _)
        | (_, Op::Ne)
        | (Op::Ge | Op::Gt, Op::Ge | Op::Gt)
        | (Op::Le | Op::Lt, Op::Le | Op::Lt) => true,
    }
}

fn conjunction(text: &str) -> Result<Vec<Comparator>, Fault> {
    let mut words: Vec<String> = Vec::new();
    let mut pending = String::new();
    for word in text.split([' ', ',']).filter(|word| !word.is_empty()) {
        pending.push_str(word);
        if !word.chars().all(|ch| matches!(ch, '<' | '>' | '=' | '!')) {
            words.push(mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        words.push(pending);
    }
    let mut out = Vec::new();
    let mut rest = words.as_slice();
    while let Some((first, tail)) = rest.split_first() {
        if let Some((dash, after)) = tail.split_first()
            && dash == "-"
            && let Some((last, remaining)) = after.split_first()
        {
            let high = partial(last)?;
            out.push(comparator(Op::Ge, partial(first)?.bound)?);
            out.push(if high.count < 3 {
                comparator(Op::Lt, bump(high.bound, last_part(high.count)?)?)?
            } else {
                comparator(Op::Le, high.bound)?
            });
            rest = remaining;
        } else {
            out.extend(atom(first)?);
            rest = tail;
        }
    }
    Ok(out)
}

#[inline]
#[must_use]
pub fn content_hash(json: &Value) -> String {
    let mut content = Map::new();
    for key in RELEVANT.iter().chain(&["extra"]) {
        if let Some(value) = json.get(*key) {
            drop(content.insert((*key).to_owned(), value.clone()));
        }
    }
    if let Some(platform) = json.get("config").and_then(|config| config.get("platform")) {
        drop(content.insert("config".to_owned(), json!({ "platform": platform })));
    }
    let text = serde_json::to_string(&Value::Object(content)).unwrap_or_default();
    let digest = Md5::digest(text.replace('/', "\\/").as_bytes());
    digest.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap_or_default();
        hex
    })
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

fn is_branch(text: &str) -> bool {
    let name = text.split('#').next().unwrap_or(text);
    name.starts_with("dev-") || name.ends_with("-dev") || branch_series(name).is_some()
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

fn is_plugin(entry: &Map<String, Value>) -> bool {
    entry.get("type").and_then(Value::as_str) == Some("composer-plugin")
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

fn last_part(count: usize) -> Result<usize, String> {
    count
        .checked_sub(1)
        .ok_or_else(|| "a wildcard version needs a leading part".to_owned())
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

fn lock_state(document: &Value, stability: &str, locked: &[Value], locked_dev: &[Value]) -> Value {
    json!({
        "_readme": [
            "This file locks the dependencies of your project to a known state",
            "Read more about it at https://getcomposer.org/doc/01-basic-usage.md#installing-dependencies",
            "This file is @generated automatically",
        ],
        "content-hash": content_hash(document),
        "packages": locked,
        "packages-dev": locked_dev,
        "aliases": [],
        "minimum-stability": stability,
        "stability-flags": [],
        "prefer-stable": document.get("prefer-stable").and_then(Value::as_bool).unwrap_or(false),
        "prefer-lowest": false,
        "platform": platform_requirements(document, "require"),
        "platform-dev": platform_requirements(document, "require-dev"),
        "plugin-api-version": "2.6.0",
    })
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
            let offered = match Constraint::parse(&offer.constraint) {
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

#[inline]
#[must_use]
pub fn namespaces(entry: &Map<String, Value>) -> Vec<String> {
    let mut out: Vec<String> = entry
        .get("autoload")
        .and_then(|autoload| autoload.get("psr-4"))
        .and_then(Value::as_object)
        .map(|map| {
            map.keys()
                .map(|key| key.trim_end_matches('\\').to_owned())
                .filter(|key| !key.is_empty())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.dedup();
    out
}

fn offered(
    entry: &Map<String, Value>,
    key: &str,
    name: &str,
    constraint: &Constraint,
) -> Option<bool> {
    let found = Constraint::parse(link(entry, key, name)?);
    Some(found.map_or(true, |offered| constraint.overlaps(&offered)))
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

fn partial(text: &str) -> Result<Partial, String> {
    let trimmed = text.strip_prefix('v').unwrap_or(text);
    let series = branch_series(trimmed);
    let mut bound = [if series.is_some() { BRANCH } else { 0 }; 4];
    let mut count = 0usize;
    for part in series.unwrap_or(trimmed).split('.') {
        let Some(slot) = bound.get_mut(count) else {
            return Err(format!("{trimmed:?} has more than four parts"));
        };
        if matches!(part, "*" | "x" | "X") {
            if series.is_some() {
                return Err(format!("{trimmed:?} is not a release version"));
            }
            break;
        }
        *slot = part
            .parse()
            .map_err(|error| format!("{trimmed:?} is not a release version: {error}"))?;
        count = count.saturating_add(1);
    }
    if series.is_some() && count == bound.len() {
        return Err(format!("{trimmed:?} has more than four parts"));
    }
    if count == 0 && !trimmed.starts_with(['*', 'x', 'X']) {
        return Err(format!("{trimmed:?} is not a release version"));
    }
    Ok(Partial {
        bound,
        branch: series.is_some(),
        count,
    })
}

#[inline]
#[must_use]
pub fn parse_version(text: &str) -> Option<Version> {
    Version::parse(text)
        .ok()
        .filter(|version| !version.is_prerelease())
}

fn platform_requirements(document: &Value, key: &str) -> Value {
    let required: Map<String, Value> = read_requires(document, key)
        .into_iter()
        .filter(|pair| is_platform(&pair.0))
        .map(|(name, constraint)| (name, Value::String(constraint)))
        .collect();
    if required.is_empty() {
        json!([])
    } else {
        Value::Object(required)
    }
}

fn only_branches(requirement: &str) -> bool {
    Constraint::stable(requirement).is_ok_and(|constraint| constraint.0.is_empty())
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

fn read_requires(json: &Value, key: &str) -> BTreeMap<String, String> {
    json.get(key)
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

fn required(from: &str, name: &str, requirement: &str) -> Result<Constraint, Error> {
    let parsed = if from == ROOT {
        Constraint::parse(requirement).and_then(|constraint| {
            if ["@dev", ".x-dev"]
                .iter()
                .any(|dev| requirement.contains(dev))
            {
                Err(format!(
                    "{requirement:?} asks for dev versions, and only stable releases lock"
                ))
            } else {
                Ok(constraint)
            }
        })
    } else {
        Constraint::stable(requirement)
    };
    parsed.map_err(|error| Error::new(format!("{from} requires {name}: {error}")))
}

fn requirements<'set>(
    roots: &'set Roots,
    chosen: &'set Chosen,
) -> impl Iterator<Item = (String, String, String)> + 'set {
    let root = roots
        .iter()
        .map(|(name, requirement)| (ROOT.to_owned(), name.clone(), requirement.clone()));
    root.chain(chosen.iter().flat_map(|(from, package)| {
        links(&package.entry, "require")
            .into_iter()
            .map(move |(name, requirement)| (from.clone(), name, requirement))
    }))
    .filter(|link| !is_platform(&link.1))
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let (paths, rest) = match dx_lock::tool_paths(args, &["--php-version"]) {
        Ok(split) => split,
        Err(error) => {
            drop(writeln!(io::stderr(), "php_lock: {error}"));
            return 2i32;
        }
    };
    let Some(php_version) = paths.into_iter().next() else {
        return 2i32;
    };
    let Some(hub) = dx_families::hub("composer") else {
        return dx_lock::missing_hub("composer");
    };
    let spec = Spec::from(hub);
    dx_lock::run_process(
        &spec,
        &Php::new(&spec, php_version, &HttpFetch::new()),
        &rest,
    )
}

fn runs_on(php: &Version, entry: &Map<String, Value>) -> bool {
    links(entry, "require")
        .iter()
        .filter(|link| is_php(link.0))
        .all(|link| Constraint::stable(link.1).map_or(true, |constraint| constraint.allows(php)))
}

fn same(left: &Chosen, right: &Chosen) -> bool {
    left.len() == right.len()
        && left.iter().all(|(name, package)| {
            right
                .get(name)
                .is_some_and(|other| other.version == package.version)
        })
}

fn satisfies(version: &Version, comparator: &Comparator) -> bool {
    match comparator.0 {
        Op::Ge => version >= &comparator.1,
        Op::Gt => version > &comparator.1,
        Op::Le => version <= &comparator.1,
        Op::Lt => version < &comparator.1,
        Op::Eq => version == &comparator.1,
        Op::Ne => version != &comparator.1,
    }
}

fn state_entry(entry: &Map<String, Value>) -> Value {
    let mut out = entry.clone();
    drop(out.remove("uid"));
    drop(out.remove("version_normalized"));
    Value::Object(out)
}

fn to_php_json(value: &Value) -> String {
    let pretty = serde_json::to_string_pretty(value).unwrap_or_default();
    let mut text = pretty
        .lines()
        .map(|line| {
            let indent = line.len().saturating_sub(line.trim_start().len());
            format!(
                "{}{}",
                " ".repeat(indent.saturating_mul(2)),
                line.trim_start()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace('/', "\\/");
    text.push('\n');
    text
}

fn unchanged<'lock>(
    old: Option<&'lock Lock>,
    name: &str,
    version: &str,
    url: &str,
) -> Option<&'lock Package> {
    old?.packages.iter().find(|package| {
        package.name == name
            && package.version == version
            && matches!(package.archives.as_slice(), [archive] if archive.urls == [url])
            && package.extra.contains_key("composer_manifest")
    })
}

fn unread_requirements(
    name: &str,
    entry: &Map<String, Value>,
) -> impl Iterator<Item = (String, String, Error)> {
    links(entry, "require")
        .into_iter()
        .filter(|link| is_php(&link.0) || !is_platform(&link.0))
        .filter_map(move |(dep, requirement)| {
            let error = required(name, &dep, &requirement).err()?;
            Some((dep, requirement, error))
        })
}

fn wanted(roots: &Roots, offers: &[Offer], chosen: &Chosen, keep_offering: bool) -> Wanted {
    let mut wanted = Wanted::new();
    let mut queue: Vec<(String, String, String)> = roots
        .iter()
        .map(|(name, requirement)| (ROOT.to_owned(), name.clone(), requirement.clone()))
        .collect();
    let mut visited = BTreeSet::new();
    while let Some((from, name, requirement)) = queue.pop() {
        if is_platform(&name) {
            continue;
        }
        let Ok(constraint) = required(&from, &name, &requirement) else {
            continue;
        };
        let offer = met_by(offers, chosen, &BTreeSet::new(), &name, &constraint)
            .unwrap_or_else(|unread| Some(unread.0));
        let package = if let Some(found) = offer {
            let Some(by) = found.by.clone().filter(|_| keep_offering) else {
                continue;
            };
            let _links = wanted.entry(by.clone()).or_default();
            by
        } else {
            wanted.entry(name.clone()).or_default().push(Link {
                constraint,
                from,
                requirement,
            });
            name
        };
        if visited.insert(package.clone())
            && let Some(found) = chosen.get(&package)
        {
            for (dep, dep_requirement) in links(&found.entry, "require") {
                queue.push((package.clone(), dep, dep_requirement));
            }
        }
    }
    wanted
}
