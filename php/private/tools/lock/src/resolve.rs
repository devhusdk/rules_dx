//! Resolves a Composer manifest into the dx lock for the PHP rules.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::fmt::{self, Write as _};
use dx_families::Hub;
use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use dx_semver::Version;
use md5::{Digest as _, Md5};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Cursor;

/// Base URL of the Packagist metadata API.
pub const METADATA: &str = "https://repo.packagist.org/p2";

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

/// A Composer version constraint: alternatives of comparator conjunctions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Constraint(Vec<Vec<Comparator>>);

/// The PHP lock resolver.
pub struct Php<'download> {
    download: &'download dyn Download,
    manifest: String,
    state: String,
}

impl Constraint {
    /// Whether `version` satisfies the constraint.
    #[inline]
    #[must_use]
    pub fn allows(&self, version: &Version) -> bool {
        self.0.iter().any(|all| {
            all.iter().all(|pair| match pair.0 {
                Op::Ge => version >= &pair.1,
                Op::Gt => version > &pair.1,
                Op::Le => version <= &pair.1,
                Op::Lt => version < &pair.1,
                Op::Eq => version == &pair.1,
                Op::Ne => version != &pair.1,
            })
        })
    }

    /// Parses Composer constraint text.
    ///
    /// # Errors
    /// Fails on branch constraints and on text that is not a version.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, String> {
        let alternatives = text
            .split("||")
            .flat_map(|part| part.split(" | "))
            .map(|part| conjunction(part.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self(alternatives))
    }
}

impl fmt::Debug for Php<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Php")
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
            .find_map(|member| dx_archive::member_name_error(member.trim_end_matches('/')))
        {
            return Err(Error::new(format!("{name}: {url}: {reason}")));
        }
        let tops: BTreeSet<&str> = names
            .iter()
            .filter_map(|member| member.split_once('/').map(|(top, _)| top))
            .collect();
        let strip_prefix = match tops.first() {
            Some(top) if tops.len() == 1 && names.iter().all(|member| member.contains('/')) => {
                (*top).to_owned()
            }
            _ => String::new(),
        };
        Ok(Archive {
            urls: vec![url.to_owned()],
            sha256: dx_digest::sha256_hex(&bytes),
            strip_prefix,
            platform: String::new(),
            kind: "zip".to_owned(),
        })
    }

    /// Builds a resolver from the hub's manifest and state file names.
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            state: spec.state.first().cloned().unwrap_or_default(),
        }
    }

    fn select(
        &self,
        roots: &BTreeMap<String, String>,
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
        let mut cache = BTreeMap::new();
        let mut chosen: BTreeMap<String, Chosen> = BTreeMap::new();
        for _ in 0_i32..64_i32 {
            let mut wanted: BTreeMap<String, Vec<(String, Constraint)>> = BTreeMap::new();
            let mut queue: Vec<(String, String, String)> = roots
                .iter()
                .map(|(name, constraint)| ("the root".to_owned(), name.clone(), constraint.clone()))
                .collect();
            let mut visited = BTreeSet::new();
            while let Some((from, name, requirement)) = queue.pop() {
                if is_platform(&name) {
                    continue;
                }
                let constraint = Constraint::parse(&requirement)
                    .map_err(|error| Error::new(format!("{from} requires {name}: {error}")))?;
                wanted
                    .entry(name.clone())
                    .or_default()
                    .push((from, constraint));
                if visited.insert(name.clone())
                    && let Some(package) = chosen.get(&name)
                {
                    for (dep, dep_requirement) in string_map(&package.entry, "require") {
                        queue.push((name.clone(), dep, dep_requirement));
                    }
                }
            }
            let mut next: BTreeMap<String, Chosen> = BTreeMap::new();
            for (name, constraints) in &wanted {
                self.versions(name, &mut cache)?;
                let allowed =
                    |version: &Version| constraints.iter().all(|pair| pair.1.allows(version));
                let releases = cache
                    .get(name)
                    .ok_or_else(|| Error::new(format!("{name}: has no fetched releases")))?;
                let release = releases
                    .iter()
                    .find(|release| {
                        kept.get(name.as_str()) == Some(&release.0) && allowed(&release.0)
                    })
                    .or_else(|| releases.iter().find(|release| allowed(&release.0)))
                    .ok_or_else(|| {
                        Error::new(format!(
                            "{name}: no stable release satisfies {}",
                            constraints
                                .iter()
                                .map(|pair| pair.0.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))
                    })?;
                drop(next.insert(
                    name.clone(),
                    Chosen {
                        entry: release.1.clone(),
                        version: release.0.clone(),
                    },
                ));
            }
            let settled = next.len() == chosen.len()
                && next.iter().all(|(name, package)| {
                    chosen
                        .get(name)
                        .is_some_and(|previous| previous.version == package.version)
                });
            chosen = next;
            if settled {
                return Ok(chosen);
            }
        }
        Err(Error::new(
            "the requirements do not settle on one version each",
        ))
    }

    /// Builds the lock spec for a hub.
    #[inline]
    #[must_use]
    pub fn spec(hub: &Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }

    fn versions(
        &self,
        name: &str,
        cache: &mut BTreeMap<String, Vec<Release>>,
    ) -> Result<(), Error> {
        if cache.contains_key(name) {
            return Ok(());
        }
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
        drop(cache.insert(name.to_owned(), found));
        Ok(())
    }
}

impl Resolver for Php<'_> {
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let text = fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let document: Value = serde_json::from_str(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let production = read_requires(&document, "require");
        let mut roots = production.clone();
        for (name, constraint) in read_requires(&document, "require-dev") {
            if !roots.contains_key(&name) {
                drop(roots.insert(name, constraint));
            }
        }
        let chosen = self.select(&roots, old)?;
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
        let provided = provided_names(&chosen);
        let production_set = production_closure(&production, &chosen, &provided);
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
                name: name.clone(),
                version,
                archives: vec![archive],
                deps: edges(&chosen, &provided, name),
                provides: namespaces(&package.entry),
                dev,
                extra,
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

    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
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
    let mut out = [0_u64; 4];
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

fn conjunction(text: &str) -> Result<Vec<Comparator>, String> {
    let words: Vec<&str> = text
        .split([' ', ','])
        .filter(|word| !word.is_empty())
        .collect();
    let mut out = Vec::new();
    let mut rest = words.as_slice();
    while let Some((first, tail)) = rest.split_first() {
        if let Some((dash, after)) = tail.split_first()
            && *dash == "-"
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

/// Content hash Composer stores in `composer.lock`.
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
    provided: &BTreeMap<String, String>,
    name: &str,
) -> Vec<String> {
    chosen
        .get(name)
        .map_or_else(BTreeMap::new, |package| {
            string_map(&package.entry, "require")
        })
        .into_keys()
        .filter(|dep| !is_platform(dep))
        .filter_map(|dep| {
            chosen
                .contains_key(&dep)
                .then_some(dep.clone())
                .or_else(|| provided.get(&dep).cloned())
        })
        .filter(|dep| dep != name)
        .collect()
}

/// Expands a Packagist `p2` document into one full entry per version.
///
/// # Errors
/// Fails when the document is not a Packagist `p2` document for `name`.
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

/// Whether `name` is a Composer platform requirement rather than a package.
#[inline]
#[must_use]
pub fn is_platform(name: &str) -> bool {
    matches!(
        name,
        "php" | "php-64bit" | "php-ipv6" | "php-zts" | "php-debug" | "hhvm"
    ) || ["ext-", "lib-", "composer-"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

fn last_part(count: usize) -> Result<usize, String> {
    count
        .checked_sub(1)
        .ok_or_else(|| "a wildcard version needs a leading part".to_owned())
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

/// The Composer manifest fields a lock records for a package entry.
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

/// The PSR-4 namespaces a package entry provides, sorted and deduplicated.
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

fn partial(text: &str) -> Result<(Bound, usize), String> {
    let trimmed = text.strip_prefix('v').unwrap_or(text);
    let mut out = [0_u64; 4];
    let mut count = 0_usize;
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

/// Parses a stable release version, or `None` for pre-releases and bad text.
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
    provided: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    let mut production_set = BTreeSet::new();
    let mut queue: Vec<String> = production
        .keys()
        .filter(|name| chosen.contains_key(*name))
        .cloned()
        .collect();
    while let Some(name) = queue.pop() {
        if production_set.insert(name.clone()) {
            queue.extend(edges(chosen, provided, &name));
        }
    }
    production_set
}

fn provided_names(chosen: &BTreeMap<String, Chosen>) -> BTreeMap<String, String> {
    let mut provided: BTreeMap<String, String> = BTreeMap::new();
    for (name, package) in chosen {
        for key in ["replace", "provide"] {
            for virtual_name in string_map(&package.entry, key).into_keys() {
                if !provided.contains_key(&virtual_name) {
                    drop(provided.insert(virtual_name, name.clone()));
                }
            }
        }
    }
    provided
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

/// Runs the `php_lock` subcommand and returns its exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("composer") else {
        return dx_lock::missing_hub("composer");
    };
    let spec = Php::spec(hub);
    dx_lock::run_process(&spec, &Php::new(&spec, &HttpFetch::new()), args)
}

fn state_entry(entry: &Map<String, Value>) -> Value {
    let mut out = entry.clone();
    drop(out.remove("uid"));
    drop(out.remove("version_normalized"));
    Value::Object(out)
}

fn string_map(entry: &Map<String, Value>, key: &str) -> BTreeMap<String, String> {
    entry
        .get(key)
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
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
