#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::fmt::{self, Write as _};
use core::slice;
use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use dx_semver::Version;
use md5::{Digest as _, Md5};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Cursor;

pub const METADATA: &str = "https://repo.packagist.org/p2";

const ROOT: &str = "the root";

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
type Comparator = (Op, Version);
type Release = (Version, Map<String, Value>);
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

struct Chosen {
    entry: Map<String, Value>,
    version: Version,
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Constraint(Vec<Vec<Comparator>>);

pub struct Php<'download> {
    download: &'download dyn Download,
    manifest: String,
    state: String,
}

#[derive(Default)]
struct Search {
    refused: BTreeMap<String, Vec<(Version, String)>>,
    releases: BTreeMap<String, Result<Vec<Release>, Error>>,
}

struct Settled {
    chosen: BTreeMap<String, Chosen>,
    failure: Option<Error>,
    offers: Vec<Offer>,
    wanted: Wanted,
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
        let alternatives = text
            .replace("||", "|")
            .split('|')
            .map(|part| conjunction(part.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self(alternatives))
    }
}

impl fmt::Debug for Php<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Php")
            .field("manifest", &self.manifest)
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
    pub fn new(spec: &Spec, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            state: spec.state.first().cloned().unwrap_or_default(),
        }
    }

    fn releases(&self, name: &str) -> Result<Vec<Release>, Error> {
        let bytes = self
            .download
            .bytes(&format!("{METADATA}/{name}.json"))
            .map_err(|error| Error::new(format!("{name}: {error}")))?;
        let mut found: Vec<Release> = expand(name, &bytes)?
            .into_iter()
            .filter_map(|entry| {
                let version = parse_version(entry.get("version")?.as_str()?)?;
                Some((version, entry))
            })
            .collect();
        found.sort_by(|left, right| right.0.cmp(&left.0));
        Ok(found)
    }

    fn select(
        &self,
        roots: &BTreeMap<String, String>,
        root_offers: &[Offer],
        old: Option<&Lock>,
    ) -> Result<BTreeMap<String, Chosen>, Error> {
        let kept: BTreeMap<&str, Version> = old
            .map(|lock| {
                lock.packages
                    .iter()
                    .filter_map(|package| {
                        Some((package.name.as_str(), parse_version(&package.version)?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut search = Search::default();
        let mut start = BTreeMap::new();
        loop {
            let settled = self.settle(roots, root_offers, &kept, &mut search, start)?;
            let conflicts = search.conflicts(&settled);
            if conflicts.is_empty() {
                if let Some(error) = settled.failure {
                    return Err(error);
                }
                refuse_replaced(&settled.offers)?;
                return Ok(settled.chosen);
            }
            for (name, reason) in conflicts {
                let Some(package) = settled.chosen.get(&name) else {
                    return Err(Error::new(reason));
                };
                search
                    .refused
                    .entry(name)
                    .or_default()
                    .push((package.version.clone(), reason));
            }
            start = settled.chosen;
        }
    }

    fn settle(
        &self,
        roots: &BTreeMap<String, String>,
        root_offers: &[Offer],
        kept: &BTreeMap<&str, Version>,
        search: &mut Search,
        start: BTreeMap<String, Chosen>,
    ) -> Result<Settled, Error> {
        let mut chosen = start;
        for _ in 0i32..64i32 {
            let offers = all_offers(root_offers, &chosen);
            let wanted = wanted(roots, &offers, &chosen)?;
            let mut next: BTreeMap<String, Chosen> = BTreeMap::new();
            let mut failure = None;
            for (name, links) in &wanted {
                if !search.releases.contains_key(name) {
                    drop(search.releases.insert(name.clone(), self.releases(name)));
                }
                match search.pick(name, links, kept.get(name.as_str())) {
                    Ok(package) => drop(next.insert(name.clone(), package)),
                    Err(error) => {
                        let _first = failure.get_or_insert(error);
                    }
                }
            }
            let settled = next.len() == chosen.len()
                && next.iter().all(|(name, package)| {
                    chosen
                        .get(name)
                        .is_some_and(|previous| previous.version == package.version)
                });
            chosen = next;
            if settled {
                return Ok(Settled {
                    chosen,
                    failure,
                    offers,
                    wanted,
                });
            }
        }
        Err(Error::new(
            "the requirements do not settle on one version each",
        ))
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
        let mut roots = production.clone();
        for (name, constraint) in links(&root, "require-dev") {
            let _slot = roots.entry(name).or_insert(constraint);
        }
        let root_offers = offers(None, &root);
        let chosen = self.select(&roots, &root_offers, old)?;
        for (name, package) in &chosen {
            if package.entry.get("type").and_then(Value::as_str) == Some("composer-plugin") {
                return Err(Error::new(format!("{name} is a composer-plugin package")));
            }
        }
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
}

impl Search {
    fn conflicts(&self, settled: &Settled) -> Vec<(String, String)> {
        let replacer = |name: &str| {
            settled
                .offers
                .iter()
                .find(|offer| offer.replaces && offer.name == name)
        };
        let label = |name: &str| {
            settled.chosen.get(name).map_or_else(
                || name.to_owned(),
                |package| {
                    let version = package.entry.get("version").and_then(Value::as_str);
                    format!("{name} {}", version.unwrap_or_default())
                },
            )
        };
        let mut out: BTreeMap<String, String> = BTreeMap::new();
        for (name, links) in &settled.wanted {
            for link in links {
                if replacer(&link.from).is_some() {
                    continue;
                }
                let (loser, reason) = if let Some(offer) = replacer(name) {
                    let by = offer.by.as_deref().unwrap_or(ROOT);
                    let reason = format!(
                        "{} replaces {name} {}, but {} requires {name} {}",
                        label(by),
                        offer.constraint,
                        label(&link.from),
                        link.requirement
                    );
                    let other = settled.wanted.get(by).is_some_and(|by_links| {
                        self.usable(by, by_links)
                            .any(|release| replaces(by, release, name, &link.constraint))
                    });
                    (if other { by } else { link.from.as_str() }, reason)
                } else if self.usable(name, slice::from_ref(link)).next().is_none()
                    && let Some(reason) = self.refusal(name, slice::from_ref(link))
                {
                    (link.from.as_str(), reason.to_owned())
                } else {
                    continue;
                };
                let _first = out.entry(loser.to_owned()).or_insert(reason);
            }
        }
        out.into_iter().collect()
    }

    fn pick(&self, name: &str, links: &[Link], kept: Option<&Version>) -> Result<Chosen, Error> {
        if let Some(Err(error)) = self.releases.get(name) {
            return Err(error.clone());
        }
        self.usable(name, links)
            .find(|release| kept == Some(&release.0))
            .or_else(|| self.usable(name, links).next())
            .map(|release| Chosen {
                entry: release.1.clone(),
                version: release.0.clone(),
            })
            .ok_or_else(|| {
                Error::new(self.refusal(name, links).map_or_else(
                    || {
                        let from: Vec<&str> = links.iter().map(|link| link.from.as_str()).collect();
                        format!("{name}: no stable release satisfies {}", from.join(", "))
                    },
                    str::to_owned,
                ))
            })
    }

    fn refusal(&self, name: &str, links: &[Link]) -> Option<&str> {
        self.refused
            .get(name)?
            .iter()
            .find(|entry| allowed(links, &entry.0))
            .map(|entry| entry.1.as_str())
    }

    fn usable<'search>(
        &'search self,
        name: &str,
        links: &'search [Link],
    ) -> impl Iterator<Item = &'search Release> {
        let refused = self.refused.get(name).map_or(&[][..], Vec::as_slice);
        self.releases
            .get(name)
            .and_then(|found| found.as_ref().ok())
            .into_iter()
            .flatten()
            .filter(move |release| {
                allowed(links, &release.0) && refused.iter().all(|entry| entry.0 != release.0)
            })
    }
}

fn all_offers(root: &[Offer], chosen: &BTreeMap<String, Chosen>) -> Vec<Offer> {
    root.iter()
        .cloned()
        .chain(
            chosen
                .iter()
                .flat_map(|(name, package)| offers(Some(name), &package.entry)),
        )
        .collect()
}

fn allowed(links: &[Link], version: &Version) -> bool {
    links.iter().all(|link| link.constraint.allows(version))
}

fn atom(text: &str) -> Result<Vec<Comparator>, String> {
    if matches!(text, "*" | "") {
        return Ok(Vec::new());
    }
    if text.starts_with("dev-") || text.contains("@dev") || text.contains(" as ") {
        return Err(format!("{text:?} is a branch constraint"));
    }
    let head = text.split('@').next().unwrap_or(text);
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
            return Ok(vec![comparator(op, partial(rest.trim())?.0)?]);
        }
    }
    if let Some(rest) = head.strip_prefix('^') {
        let (low, count) = partial(rest)?;
        let at = (0..count)
            .find(|&at| low.get(at).is_some_and(|&part| part != 0))
            .unwrap_or_else(|| count.saturating_sub(1));
        return Ok(vec![
            comparator(Op::Ge, low)?,
            comparator(Op::Lt, bump(low, at)?)?,
        ]);
    }
    if let Some(rest) = head.strip_prefix('~') {
        let (low, count) = partial(rest)?;
        return Ok(vec![
            comparator(Op::Ge, low)?,
            comparator(Op::Lt, bump(low, count.saturating_sub(2))?)?,
        ]);
    }
    let (low, count) = partial(head)?;
    if head.contains(['*', 'x', 'X']) {
        return Ok(vec![
            comparator(Op::Ge, low)?,
            comparator(Op::Lt, bump(low, last_part(count)?)?)?,
        ]);
    }
    Ok(vec![comparator(Op::Eq, low)?])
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

fn conjunction(text: &str) -> Result<Vec<Comparator>, String> {
    let mut words: Vec<String> = Vec::new();
    let mut pending = String::new();
    for word in text.split([' ', ',']).filter(|word| !word.is_empty()) {
        pending.push_str(word);
        if !word.chars().all(|ch| matches!(ch, '<' | '>' | '=' | '!')) {
            words.push(core::mem::take(&mut pending));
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
            let (high, count) = partial(last)?;
            out.push(comparator(Op::Ge, partial(first)?.0)?);
            out.push(if count < 3 {
                comparator(Op::Lt, bump(high, last_part(count)?)?)?
            } else {
                comparator(Op::Le, high)?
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

fn edges(
    chosen: &BTreeMap<String, Chosen>,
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
        let package = match met_by(offers, chosen, production, &dep, &constraint)? {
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

fn last_part(count: usize) -> Result<usize, String> {
    count
        .checked_sub(1)
        .ok_or_else(|| "a wildcard version needs a leading part".to_owned())
}

fn links(entry: &Map<String, Value>, key: &str) -> BTreeMap<String, String> {
    let version = entry
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("1.0.0");
    entry
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let constraint = value.as_str()?;
            let own = constraint == "self.version";
            Some((
                name.clone(),
                if own { version } else { constraint }.to_owned(),
            ))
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
    chosen: &BTreeMap<String, Chosen>,
    preferred: &BTreeSet<String>,
    name: &str,
    constraint: &Constraint,
) -> Result<Option<&'offers Offer>, Error> {
    let find = |replaces: bool| -> Result<Option<&'offers Offer>, Error> {
        let mut found = None;
        for offer in offers {
            if offer.name != name || offer.replaces != replaces {
                continue;
            }
            let offered = Constraint::parse(&offer.constraint).map_err(|error| {
                let by = offer.by.as_deref().unwrap_or(ROOT);
                let verb = if replaces { "replaces" } else { "provides" };
                Error::new(format!("{by} {verb} {name}: {error}"))
            })?;
            if !constraint.overlaps(&offered) {
                continue;
            }
            if offer.by.as_ref().is_none_or(|by| preferred.contains(by)) {
                return Ok(Some(offer));
            }
            found = found.or(Some(offer));
        }
        Ok(found)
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

fn partial(text: &str) -> Result<(Bound, usize), String> {
    let trimmed = text.strip_prefix('v').unwrap_or(text);
    let mut out = [0u64; 4];
    let mut count = 0usize;
    for part in trimmed.split('.') {
        let Some(slot) = out.get_mut(count) else {
            return Err(format!("{trimmed:?} has more than four parts"));
        };
        if matches!(part, "*" | "x" | "X") {
            break;
        }
        *slot = part
            .parse()
            .map_err(|error| format!("{trimmed:?} is not a release version: {error}"))?;
        count = count.saturating_add(1);
    }
    if count == 0 && !trimmed.starts_with(['*', 'x', 'X']) {
        return Err(format!("{trimmed:?} is not a release version"));
    }
    Ok((out, count))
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

fn production_closure(
    production: &BTreeMap<String, String>,
    chosen: &BTreeMap<String, Chosen>,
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
        let offer = met_by(offers, chosen, &reached, &link.1, &constraint)?;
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

fn refuse_replaced(offers: &[Offer]) -> Result<(), Error> {
    let mut replaced: BTreeMap<&str, &str> = BTreeMap::new();
    for offer in offers.iter().filter(|offer| offer.replaces) {
        let name = offer.name.as_str();
        let by = offer.by.as_deref().unwrap_or(ROOT);
        if let Some(first) = replaced.insert(name, by) {
            return Err(Error::new(format!(
                "{first} and {by} both replace {name}, so both cannot be locked"
            )));
        }
    }
    Ok(())
}

fn replaces(by: &str, release: &Release, name: &str, constraint: &Constraint) -> bool {
    offers(Some(by), &release.1).iter().any(|offer| {
        offer.replaces
            && offer.name == name
            && Constraint::parse(&offer.constraint).is_ok_and(|found| constraint.overlaps(&found))
    })
}

fn required(from: &str, name: &str, requirement: &str) -> Result<Constraint, Error> {
    Constraint::parse(requirement)
        .map_err(|error| Error::new(format!("{from} requires {name}: {error}")))
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("composer") else {
        return dx_lock::missing_hub("composer");
    };
    let spec = Spec::from(hub);
    dx_lock::run_process(&spec, &Php::new(&spec, &HttpFetch::new()), args)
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

fn wanted(
    roots: &BTreeMap<String, String>,
    offers: &[Offer],
    chosen: &BTreeMap<String, Chosen>,
) -> Result<Wanted, Error> {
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
        let constraint = required(&from, &name, &requirement)?;
        if met_by(offers, chosen, &BTreeSet::new(), &name, &constraint)?.is_some() {
            continue;
        }
        wanted.entry(name.clone()).or_default().push(Link {
            constraint,
            from,
            requirement,
        });
        if visited.insert(name.clone())
            && let Some(package) = chosen.get(&name)
        {
            for (dep, dep_requirement) in links(&package.entry, "require") {
                queue.push((name.clone(), dep, dep_requirement));
            }
        }
    }
    Ok(wanted)
}
