use core::fmt;
use dx_lock::{
    Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec, Upgrade,
};
use dx_lockfiles::dub::{self, Selection};
use dx_semver::Version;
use serde_json::{Value, json};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, ErrorKind};
use std::path::Path;

mod provides;
mod settings;

use provides::{roots, told_apart};
use settings::{
    Picks, Recipe, configurations, has_configuration, layers, package_path, platforms,
    sub_configurations,
};

pub const BASE: &str = "https://code.dlang.org";

const MEMBER_LIMIT: u64 = 8 << 20;

const ROUNDS: usize = 64;

const LEGACY_MANIFEST: &str = "package.json";

const SUB_PACKAGE: char = '.';

type Key = (String, String, BTreeMap<&'static str, String>);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Bound {
    Any,
    Caret(Version),
    Cmp(&'static str, Version),
    Compatible(Version),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Range {
    bounds: Vec<Bound>,
    text: String,
}

impl Range {
    fn allows(&self, version: &Version) -> bool {
        self.bounds.iter().all(|bound| match bound {
            Bound::Any => true,
            Bound::Caret(wanted) => {
                let zero = Version::parse("0").is_ok_and(|zero| wanted.same_prefix(&zero, 1));
                version >= wanted && version.same_prefix(wanted, if zero { 3 } else { 1 })
            }
            Bound::Cmp(op, wanted) => match *op {
                ">=" => version >= wanted,
                "<=" => version <= wanted,
                ">" => version > wanted,
                "<" => version < wanted,
                _ => version == wanted,
            },
            Bound::Compatible(wanted) => {
                let keep = if wanted.parts() >= 3 { 2 } else { 1 };
                version >= wanted && version.same_prefix(wanted, keep)
            }
        })
    }

    #[inline]
    pub fn parse(input: &str) -> Result<Self, Error> {
        let mut bounds = Vec::new();
        let text = input.trim();
        let bad = || Error::new(format!("{text:?} is not a supported version range"));
        if text == "*" {
            bounds.push(Bound::Any);
        }
        let mut tokens = text.split_whitespace();
        while let Some(token) = tokens.next() {
            if token == "*" {
                continue;
            }
            let (op, rest) = ["~>", "^", ">=", "<=", "==", ">", "<"]
                .iter()
                .find_map(|op| token.strip_prefix(op).map(|rest| (*op, rest)))
                .unwrap_or(("==", token));
            let version_text = if rest.is_empty() {
                tokens.next().ok_or_else(bad)?
            } else {
                rest
            };
            let version = Version::parse(version_text).ok().ok_or_else(bad)?;
            bounds.push(match op {
                "~>" => Bound::Compatible(version),
                "^" => Bound::Caret(version),
                ">=" => Bound::Cmp(">=", version),
                "<=" => Bound::Cmp("<=", version),
                ">" => Bound::Cmp(">", version),
                "<" => Bound::Cmp("<", version),
                _ => Bound::Cmp("==", version),
            });
        }
        if bounds.is_empty() {
            return Err(bad());
        }
        Ok(Self {
            text: text.to_owned(),
            bounds,
        })
    }
}

pub struct Dub<'input> {
    download: &'input dyn Download,
    manifest: String,
    state: String,
}

impl fmt::Debug for Dub<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dub")
            .field("manifest", &self.manifest)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

struct Release {
    recipe: Value,
    text: String,
    version: Version,
}

#[derive(Default)]
struct Fetched {
    archives: BTreeMap<String, Vec<u8>>,
    releases: BTreeMap<String, Vec<Release>>,
}

#[derive(Clone)]
struct Described {
    kept: bool,
    missing: Option<String>,
    modules: BTreeSet<String>,
    needs: Needs,
    package: Package,
}

#[derive(Clone, Default)]
struct Needs {
    picks: Picks,
    ranges: BTreeMap<String, Vec<Range>>,
}

impl Needs {
    fn add(
        &mut self,
        ranges: BTreeMap<String, Vec<Range>>,
        picks: BTreeMap<String, String>,
        owner: &str,
        platform: &'static str,
    ) {
        for (name, more) in ranges {
            add_ranges(self.ranges.entry(name).or_default(), &more);
        }
        for (key, configuration) in picks {
            let _pick = self
                .picks
                .entry(package_name(&key, owner))
                .or_default()
                .entry(platform)
                .or_insert(configuration);
        }
    }
}

impl<'input> Dub<'input> {
    fn describe(
        &self,
        name: &str,
        version: &str,
        picked: &BTreeMap<&'static str, String>,
        selected: &BTreeMap<String, String>,
        fetched: &mut Fetched,
    ) -> Result<Described, Error> {
        let (base, sub) = split_name(name);
        let failed = |message: String| Error::new(format!("package {name} {version}: {message}"));
        let url = archive_url(base, version);
        let bytes = match fetched.archives.entry(url.clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(slot) => slot.insert(
                self.download
                    .bytes(&url)
                    .map_err(|error| failed(format!("{url}: {error}")))?,
            ),
        };
        let sha256 = dx_digest::sha256_hex(bytes);
        let members = read_members(bytes, &self.manifest)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let strip_prefix = dx_archive::top_dir(&members.names)
            .unwrap_or_default()
            .to_owned();
        let member_path = |file: &str| {
            if strip_prefix.is_empty() {
                file.to_owned()
            } else {
                format!("{strip_prefix}/{file}")
            }
        };
        let relative: Vec<String> = members
            .names
            .iter()
            .filter_map(|member| {
                if strip_prefix.is_empty() {
                    Some(member.clone())
                } else {
                    member
                        .strip_prefix(&format!("{strip_prefix}/"))
                        .map(str::to_owned)
                }
            })
            .collect();
        let manifest: Value = if let Some(sub_name) = sub {
            self.recipe(base, version, fetched)?
                .and_then(|recipe| sub_package(recipe, sub_name))
                .cloned()
                .ok_or_else(|| {
                    failed(format!(
                        "the registry lists no sub-package {sub_name} of {base}"
                    ))
                })?
        } else if let Some(manifest_bytes) = members.files.get(&member_path(&self.manifest)) {
            parse_manifest(&self.manifest, manifest_bytes).map_err(failed)?
        } else if relative.iter().any(|member| member == "dub.sdl") {
            self.recipe(base, version, fetched)?
                .cloned()
                .ok_or_else(|| failed("the registry has no recipe for its dub.sdl".to_owned()))?
        } else if let Some(manifest_bytes) = members.files.get(&member_path(LEGACY_MANIFEST)) {
            parse_manifest(LEGACY_MANIFEST, manifest_bytes).map_err(failed)?
        } else {
            return Err(failed(format!("has no {}", self.manifest)));
        };
        let root = match manifest.get("path").and_then(Value::as_str) {
            Some(path) if sub.is_some() => package_path(".", path).map_err(failed)?,
            _ => ".".to_owned(),
        };
        let mut needs = Needs::default();
        let mut deps: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
        for &platform in platforms() {
            let used = layers(&manifest, platform, picked.get(platform), false);
            let ranges = layer_dependencies(&used, base, selected, |_, _| true)
                .map_err(|error| failed(error.to_string()))?;
            let _deps = deps.insert(platform, ranges.keys().cloned().collect());
            needs.add(ranges, sub_configurations(&used), base, platform);
        }
        let layout = Recipe {
            files: &relative,
            manifest: &manifest,
            name,
            picked,
            root,
        }
        .layout(&deps)
        .map_err(failed)?;
        let missing = picked
            .values()
            .find(|configuration| !has_configuration(&manifest, configuration))
            .cloned();
        Ok(Described {
            kept: false,
            missing,
            modules: layout.modules,
            package: Package {
                name: name.to_owned(),
                version: version.to_owned(),
                archives: vec![Archive {
                    urls: vec![url],
                    sha256,
                    sha512: String::new(),
                    strip_prefix,
                    platform: String::new(),
                    kind: String::new(),
                }],
                deps: needs.ranges.keys().cloned().collect(),
                provides: Vec::new(),
                dev: false,
                extra: layout.extra,
            },
            needs,
        })
    }

    #[must_use]
    #[inline]
    pub fn new(spec: &Spec, download: &'input dyn Download) -> Self {
        Self {
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            state: spec.state.first().cloned().unwrap_or_default(),
            download,
        }
    }

    fn pick(
        &self,
        name: &str,
        ranges: &[Range],
        selected: Option<&str>,
        fetched: &mut Fetched,
    ) -> Result<String, Error> {
        let allowed = |version: &Version| ranges.iter().all(|range| range.allows(version));
        if let Some(text) = selected
            && Version::parse(text).is_ok_and(|version| allowed(&version))
        {
            return Ok(text.to_owned());
        }
        self.releases(name, fetched)?
            .iter()
            .filter(|release| allowed(&release.version))
            .max_by_key(|release| (!release.version.is_prerelease(), &release.version))
            .map(|release| release.text.clone())
            .ok_or_else(|| {
                let wanted: Vec<&str> = ranges.iter().map(|range| range.text.as_str()).collect();
                Error::new(format!(
                    "no version of {name} satisfies {}",
                    wanted.join(" and ")
                ))
            })
    }

    fn previous(&self, scratch: &Scratch) -> Result<BTreeMap<String, String>, Error> {
        selections(&scratch.set().join(&self.state))
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }

    fn recipe<'fetched>(
        &self,
        name: &str,
        version: &str,
        fetched: &'fetched mut Fetched,
    ) -> Result<Option<&'fetched Value>, Error> {
        Ok(self
            .releases(name, fetched)?
            .iter()
            .find(|release| release.text == version)
            .map(|release| &release.recipe))
    }

    fn releases<'fetched>(
        &self,
        name: &str,
        fetched: &'fetched mut Fetched,
    ) -> Result<&'fetched [Release], Error> {
        let slot = match fetched.releases.entry(name.to_owned()) {
            Entry::Occupied(known) => return Ok(known.into_mut()),
            Entry::Vacant(slot) => slot,
        };
        let url = info_url(name);
        let failed = |message: String| Error::new(format!("{url}: {message}"));
        let body = self
            .download
            .bytes(&url)
            .map_err(|error| failed(error.to_string()))?;
        let mut info: Value =
            serde_json::from_slice(&body).map_err(|error| failed(error.to_string()))?;
        let Some(Value::Array(recipes)) = info.get_mut("versions").map(Value::take) else {
            return Err(failed("it lists no versions".to_owned()));
        };
        let releases = recipes
            .into_iter()
            .filter_map(|recipe| {
                let text = recipe.get("version")?.as_str()?.to_owned();
                Some(Release {
                    version: Version::parse(&text).ok()?,
                    recipe,
                    text,
                })
            })
            .collect();
        Ok(slot.insert(releases))
    }

    fn write_state(
        &self,
        scratch: &Scratch,
        versions: &BTreeMap<String, String>,
    ) -> Result<(), Error> {
        let text = selections_text(versions);
        dx_atomic_fs::write_scratch(&scratch.set().join(&self.state), text.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }
}

struct Members {
    files: BTreeMap<String, Vec<u8>>,
    names: BTreeSet<String>,
}

impl Resolver for Dub<'_> {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let read = |name: &str| {
            fs::read_to_string(scratch.set().join(name))
                .map_err(|error| Error::new(format!("{name}: {error}")))
        };
        let manifest = parse_manifest(&self.manifest, read(&self.manifest)?.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let previous = self.previous(scratch)?;
        let root = root_needs(&manifest, &previous)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let any = Range::parse("*")?;
        let default = BTreeMap::new();
        let mut fetched = Fetched::default();
        let mut described: BTreeMap<Key, Described> = BTreeMap::new();
        let mut chosen: BTreeMap<String, String> = BTreeMap::new();
        let mut packages: BTreeSet<Key> = BTreeSet::new();
        let mut picks: Picks = root.picks.clone();
        let mut settled = false;
        for _ in 0..ROUNDS {
            let mut wanted = root.ranges.clone();
            let mut next_picks = root.picks.clone();
            let mut queue: Vec<String> = wanted.keys().cloned().collect();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            while let Some(name) = queue.pop() {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let Some(version) = chosen.get(split_name(&name).0) else {
                    continue;
                };
                let Some(found) = described.get(&key(&name, version, &picks)) else {
                    continue;
                };
                for (dep, ranges) in &found.needs.ranges {
                    add_ranges(wanted.entry(dep.clone()).or_default(), ranges);
                    queue.push(dep.clone());
                }
                for (dep, configurations) in &found.needs.picks {
                    let known = next_picks.entry(dep.clone()).or_default();
                    for (platform, configuration) in configurations {
                        let _pick = known
                            .entry(*platform)
                            .or_insert_with(|| configuration.clone());
                    }
                }
            }
            let mut limits: BTreeMap<String, Vec<Range>> = BTreeMap::new();
            for (name, ranges) in &wanted {
                add_ranges(
                    limits.entry(split_name(name).0.to_owned()).or_default(),
                    ranges,
                );
            }
            let mut next: BTreeMap<String, String> = BTreeMap::new();
            for (base, ranges) in &limits {
                let selected = chosen
                    .get(base)
                    .or_else(|| previous.get(base))
                    .map(String::as_str);
                let version = self.pick(base, ranges, selected, &mut fetched)?;
                let _unused12 = next.insert(base.clone(), version);
            }
            let mut names: BTreeSet<Key> = BTreeSet::new();
            for name in wanted.keys() {
                let Some(version) = next.get(split_name(name).0) else {
                    continue;
                };
                if let Entry::Vacant(slot) = described.entry(key(name, version, &next_picks)) {
                    let entry = if let Some(package) =
                        old.and_then(|lock| unchanged(lock, name, version))
                    {
                        Described {
                            kept: true,
                            missing: None,
                            modules: BTreeSet::new(),
                            needs: Needs {
                                picks: Picks::new(),
                                ranges: package
                                    .deps
                                    .iter()
                                    .map(|dep| (dep.clone(), vec![any.clone()]))
                                    .collect(),
                            },
                            package: package.clone(),
                        }
                    } else {
                        let picked = next_picks.get(name).unwrap_or(&default);
                        self.describe(name, version, picked, &previous, &mut fetched)?
                    };
                    let _unused11 = slot.insert(entry);
                }
                let _name = names.insert(key(name, version, &next_picks));
            }
            if next == chosen && names == packages {
                settled = true;
                for (id, entry) in &mut described {
                    if entry.kept
                        && names.contains(id)
                        && old.is_some_and(|lock| dependency_moved(lock, &entry.package, &next))
                    {
                        entry.needs = self
                            .describe(&id.0, &id.1, &id.2, &previous, &mut fetched)?
                            .needs;
                        entry.kept = false;
                        settled = false;
                    }
                }
                if settled {
                    break;
                }
            }
            chosen = next;
            packages = names;
            picks = next_picks;
        }
        if !settled {
            return Err(Error::new(
                "the requirements do not settle on one version each",
            ));
        }
        self.write_state(scratch, &chosen)?;
        let mut settled_packages = Vec::new();
        for id in packages {
            let found = described
                .remove(&id)
                .ok_or_else(|| Error::new(format!("{} was chosen but not described", id.0)))?;
            if let Some(configuration) = found.missing {
                return Err(Error::new(format!(
                    "package {} {}: has no configuration {configuration}, which subConfigurations names",
                    id.0, id.1
                )));
            }
            settled_packages.push((id, found));
        }
        while let Some(index) = stale_provides(&settled_packages, old) {
            if let Some((id, found)) = settled_packages.get_mut(index) {
                found.modules = self
                    .describe(&id.0, &id.1, &id.2, &previous, &mut fetched)?
                    .modules;
                found.kept = false;
            }
        }
        let modules: Vec<&BTreeSet<String>> = settled_packages
            .iter()
            .map(|(_, found)| &found.modules)
            .collect();
        let provides = told_apart(&modules);
        Ok(Resolution {
            packages: settled_packages
                .into_iter()
                .zip(provides)
                .map(|((_, found), names)| Package {
                    provides: if found.kept {
                        found.package.provides
                    } else {
                        names.into_iter().collect()
                    },
                    ..found.package
                })
                .collect(),
        })
    }

    #[inline]
    fn upgrade(&self, scratch: &Scratch, upgrade: &Upgrade<'_>) -> Result<(), Error> {
        let mut kept = self.previous(scratch)?;
        match *upgrade {
            Upgrade::All => kept.clear(),
            Upgrade::Packages(names) => {
                kept.retain(|base, _| names.iter().all(|name| split_name(name).0 != base));
            }
        }
        self.write_state(scratch, &kept)
    }
}

fn stale_provides(packages: &[(Key, Described)], old: Option<&Lock>) -> Option<usize> {
    let known = |found: &Described| -> BTreeSet<String> {
        let names: BTreeSet<&str> = if found.kept {
            roots(&found.package.provides)
        } else {
            roots(&found.modules)
        };
        names.into_iter().map(str::to_owned).collect()
    };
    let mut now: BTreeMap<String, BTreeSet<(&str, bool)>> = BTreeMap::new();
    for (id, found) in packages {
        for root in known(found) {
            let _new = now
                .entry(root)
                .or_default()
                .insert((id.0.as_str(), found.kept));
        }
    }
    let mut before: BTreeMap<&str, BTreeSet<(&str, bool)>> = BTreeMap::new();
    for package in old.iter().flat_map(|lock| &lock.packages) {
        for root in roots(&package.provides) {
            let _new = before
                .entry(root)
                .or_default()
                .insert((package.name.as_str(), true));
        }
    }
    packages.iter().position(|(_, found)| {
        found.kept
            && known(found)
                .iter()
                .any(|root| now.get(root) != before.get(root.as_str()))
    })
}

#[must_use]
#[inline]
pub fn info_url(name: &str) -> String {
    format!("{BASE}/api/packages/{name}/info")
}

#[must_use]
#[inline]
pub fn archive_url(name: &str, version: &str) -> String {
    format!("{BASE}/packages/{name}/{version}.zip")
}

fn root_needs(manifest: &Value, selected: &BTreeMap<String, String>) -> Result<Needs, Error> {
    let own = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let is_remote = |key: &str, value: &Value| {
        let base = key.split(':').next().unwrap_or(key);
        !(base.is_empty() || base == own || value.get("path").is_some())
    };
    let every: Vec<&Value> = core::iter::once(manifest)
        .chain(configurations(manifest))
        .collect();
    let ranges = layer_dependencies(&every, own, selected, is_remote)?;
    let mut needs = Needs {
        picks: Picks::new(),
        ranges,
    };
    for &platform in platforms() {
        let picks = sub_configurations(&layers(manifest, platform, None, true));
        needs.add(BTreeMap::new(), picks, own, platform);
    }
    Ok(needs)
}

fn layer_dependencies<F>(
    layers: &[&Value],
    owner: &str,
    selected: &BTreeMap<String, String>,
    is_wanted: F,
) -> Result<BTreeMap<String, Vec<Range>>, Error>
where
    F: Fn(&str, &Value) -> bool,
{
    let mut deps: BTreeMap<String, Vec<Range>> = BTreeMap::new();
    for (key, value) in layers
        .iter()
        .filter_map(|layer| layer.get("dependencies")?.as_object())
        .flatten()
        .filter(|(key, value)| is_wanted(key, value))
    {
        let name = package_name(key, owner);
        let base = split_name(&name).0;
        let text = match value {
            Value::String(text) => text.as_str(),
            Value::Object(_) if base == owner => "*",
            Value::Object(fields) => {
                if fields.contains_key("path") || fields.contains_key("repository") {
                    return Err(Error::new(format!(
                        "dependency {key} is selected by path or repository; only registry versions are supported"
                    )));
                }
                let flag = |field: &str| fields.get(field).and_then(Value::as_bool) == Some(true);
                if flag("optional") && !flag("default") && !selected.contains_key(base) {
                    continue;
                }
                fields.get("version").and_then(Value::as_str).unwrap_or("*")
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) => {
                return Err(Error::new(format!("dependency {key} has no version")));
            }
        };
        let range =
            Range::parse(text).map_err(|error| Error::new(format!("dependency {key}: {error}")))?;
        add_ranges(deps.entry(name.clone()).or_default(), &[range]);
    }
    Ok(deps)
}

fn add_ranges(ranges: &mut Vec<Range>, more: &[Range]) {
    for range in more {
        if !ranges.contains(range) {
            ranges.push(range.clone());
        }
    }
}

fn key(name: &str, version: &str, picks: &Picks) -> Key {
    let picked = picks.get(name).cloned().unwrap_or_default();
    (name.to_owned(), version.to_owned(), picked)
}

fn package_name(key: &str, owner: &str) -> String {
    let (named, sub) = key.split_once(':').unwrap_or((key, ""));
    let base = if named.is_empty() { owner } else { named };
    if sub.is_empty() {
        base.to_owned()
    } else {
        format!("{base}{SUB_PACKAGE}{sub}")
    }
}

fn split_name(name: &str) -> (&str, Option<&str>) {
    name.split_once(SUB_PACKAGE)
        .map_or((name, None), |(base, sub)| (base, Some(sub)))
}

fn sub_package<'recipe>(recipe: &'recipe Value, name: &str) -> Option<&'recipe Value> {
    recipe
        .get("subPackages")?
        .as_array()?
        .iter()
        .find(|package| package.get("name").and_then(Value::as_str) == Some(name))
}

fn parse_manifest(name: &str, bytes: &[u8]) -> Result<Value, String> {
    let text = String::from_utf8_lossy(bytes);
    serde_json::from_str(&without_trailing_commas(
        text.trim_start_matches('\u{feff}'),
    ))
    .map_err(|error| format!("{name}: {error}"))
}

fn without_trailing_commas(text: &str) -> String {
    let mut kept = text.to_owned();
    let mut in_string = false;
    let mut is_escaped = false;
    let mut follows_value = false;
    let mut comma = None;
    for (at, byte) in text.bytes().enumerate() {
        if in_string {
            in_string = is_escaped || byte != b'"';
            is_escaped = !is_escaped && byte == b'\\';
            continue;
        }
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => {}
            b',' => {
                comma = follows_value.then_some(at);
                follows_value = false;
            }
            b'}' | b']' => {
                if let Some(trailing) = comma.take() {
                    kept.replace_range(trailing..=trailing, " ");
                }
                follows_value = true;
            }
            _ => {
                in_string = byte == b'"';
                comma = None;
                follows_value = !matches!(byte, b'{' | b'[' | b':');
            }
        }
    }
    kept
}

fn read_members(bytes: &[u8], manifest: &str) -> Result<Members, String> {
    let mut members = Members {
        names: BTreeSet::new(),
        files: BTreeMap::new(),
    };
    let limits = dx_archive::Limits {
        max_entries: 1 << 16,
        max_entry_bytes: MEMBER_LIMIT,
        max_total_bytes: 64 << 20,
    };
    dx_archive::visit(
        Cursor::new(bytes),
        dx_archive::Format::Zip,
        limits,
        |name, kind, body| {
            if kind != dx_archive::EntryKind::File {
                return Ok(());
            }
            let base = name.rsplit('/').next().unwrap_or(name);
            if name.matches('/').count() <= 1 && (base == manifest || base == LEGACY_MANIFEST) {
                let mut contents = Vec::new();
                let _unused8 = body.read_to_end(&mut contents)?;
                let _unused9 = members.files.insert(name.to_owned(), contents);
            }
            let _unused10 = members.names.insert(name.to_owned());
            Ok(())
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(members)
}

fn dependency_moved(old: &Lock, package: &Package, chosen: &BTreeMap<String, String>) -> bool {
    package.deps.iter().any(|dep| {
        let locked = old.packages.iter().find(|locked| locked.name == *dep);
        locked.map(|found| &found.version) != chosen.get(split_name(dep).0)
    })
}

fn unchanged<'life_l>(old: &'life_l Lock, name: &str, version: &str) -> Option<&'life_l Package> {
    old.locked(name, version, &archive_url(split_name(name).0, version))
        .filter(|package| {
            package
                .extra
                .get("d_library")
                .is_some_and(|library| library.get("configurable").is_none())
        })
}

fn selections(path: &Path) -> Result<BTreeMap<String, String>, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(Error::new(error.to_string())),
    };
    let found = dub::selections(&text).map_err(|error| Error::new(error.to_string()))?;
    found
        .into_iter()
        .map(|(name, selection)| match selection {
            Selection::Version(version) => Ok((name, version)),
            Selection::Path(_) | Selection::Repository { .. } => Err(Error::new(format!(
                "dub.selections.json: {name} is selected by path or repository; only registry versions are supported"
            ))),
        })
        .collect()
}

fn selections_text(versions: &BTreeMap<String, String>) -> String {
    let mut text = String::from("{\n\t\"fileVersion\": 1,\n\t\"versions\": {");
    let lines: Vec<String> = versions
        .iter()
        .map(|(name, version)| format!("\n\t\t{}: {}", json!(name), json!(version)))
        .collect();
    text.push_str(&lines.join(","));
    if !lines.is_empty() {
        text.push_str("\n\t");
    }
    text.push_str("}\n}\n");
    text
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("dub", Spec::from, args, |_, spec, http| {
        Box::new(Dub::new(spec, http))
    })
}
