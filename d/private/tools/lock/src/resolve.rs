#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::cmp::Ordering;
use core::fmt;
use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use serde_json::{Value, json};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;

pub const BASE: &str = "https://code.dlang.org";

const MEMBER_LIMIT: u64 = 8 << 20;

const ROUNDS: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Version {
    numbers: [u64; 3],
    pre: Option<String>,
}

impl Version {
    fn parse(input: &str) -> Option<Self> {
        let text = input.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre.to_owned())),
            None => (text, None),
        };
        let mut numbers = [0; 3];
        let mut parts = core.split('.');
        for slot in &mut numbers {
            match parts.next() {
                Some(part) => *slot = part.parse().ok()?,
                None => break,
            }
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Self { numbers, pre })
    }
}

impl Ord for Version {
    fn clamp(self, min: Self, max: Self) -> Self
    where
        Self: Sized,
    {
        assert!(min <= max);
        if self < min {
            min
        } else if self > max {
            max
        } else {
            self
        }
    }

    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.pre.as_ref(), other.pre.as_ref()) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left_value), Some(second)) => left_value.cmp(second),
            }
        })
    }

    fn max(self, other: Self) -> Self
    where
        Self: Sized,
    {
        if self > other { self } else { other }
    }

    fn min(self, other: Self) -> Self
    where
        Self: Sized,
    {
        if self <= other { self } else { other }
    }
}

impl PartialOrd for Version {
    fn ge(&self, other: &Self) -> bool {
        matches!(
            self.partial_cmp(other),
            Some(Ordering::Greater | Ordering::Equal)
        )
    }

    fn gt(&self, other: &Self) -> bool {
        matches!(self.partial_cmp(other), Some(Ordering::Greater))
    }

    fn le(&self, other: &Self) -> bool {
        matches!(
            self.partial_cmp(other),
            Some(Ordering::Less | Ordering::Equal)
        )
    }

    fn lt(&self, other: &Self) -> bool {
        matches!(self.partial_cmp(other), Some(Ordering::Less))
    }

    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Bound {
    Any,
    Cmp(&'static str, Version),
    Compatible(Version, usize),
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
            Bound::Cmp(op, wanted) => match *op {
                ">=" => version >= wanted,
                "<=" => version <= wanted,
                ">" => version > wanted,
                "<" => version < wanted,
                _ => version == wanted,
            },
            Bound::Compatible(wanted, parts) => {
                let keep = if *parts >= 3 { 2 } else { 1 };
                version >= wanted && version.numbers.get(..keep) == wanted.numbers.get(..keep)
            }
        })
    }

    fn names_prerelease(&self) -> bool {
        self.bounds.iter().any(|bound| match bound {
            Bound::Any => false,
            Bound::Cmp(_, version) | Bound::Compatible(version, _) => version.pre.is_some(),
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
            let (op, rest) = ["~>", ">=", "<=", "==", ">", "<"]
                .iter()
                .find_map(|op| token.strip_prefix(op).map(|rest| (*op, rest)))
                .unwrap_or(("==", token));
            let version_text = if rest.is_empty() {
                tokens.next().ok_or_else(bad)?
            } else {
                rest
            };
            let version = Version::parse(version_text).ok_or_else(bad)?;
            bounds.push(match op {
                "~>" => Bound::Compatible(version, version_text.split('.').count()),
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

#[derive(Clone)]
struct Described {
    kept: bool,
    nested: BTreeMap<String, Vec<Range>>,
    package: Package,
}

impl<'input> Dub<'input> {
    fn describe(&self, name: &str, version: &str) -> Result<Described, Error> {
        let failed = |message: String| Error::new(format!("package {name} {version}: {message}"));
        let url = archive_url(name, version);
        let bytes = self
            .download
            .bytes(&url)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let members = read_members(&bytes, &self.manifest)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let strip_prefix = dx_archive::top_dir(&members.names)
            .unwrap_or_default()
            .to_owned();
        let path = |file: &str| {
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
        let manifest: Value = if let Some(manifest_bytes) = members.files.get(&path(&self.manifest))
        {
            parse_manifest(&self.manifest, manifest_bytes).map_err(failed)?
        } else if relative.iter().any(|member| member == "dub.sdl") {
            return Err(failed(format!(
                "uses dub.sdl, which is not supported yet; only {} packages can be locked",
                self.manifest
            )));
        } else {
            return Err(failed(format!("has no {}", self.manifest)));
        };
        let dirs: BTreeSet<&str> = relative
            .iter()
            .filter_map(|member| member.split_once('/').map(|(top, _)| top))
            .collect();
        let mut source_paths = manifest_strings(&manifest, "sourcePaths");
        if source_paths.is_empty() {
            source_paths = default_source_paths(&dirs);
        }
        let source_files: Vec<String> = manifest_strings(&manifest, "sourceFiles")
            .into_iter()
            .map(|file| file.trim_start_matches("./").to_owned())
            .collect();
        if source_paths.is_empty() && source_files.is_empty() {
            return Err(failed(format!(
                "has no sourcePaths or sourceFiles in {} and no source or src directory",
                self.manifest
            )));
        }
        let mut imports = manifest_strings(&manifest, "importPaths");
        if imports.is_empty() {
            imports.clone_from(&source_paths);
        }
        let mut string_imports = manifest_strings(&manifest, "stringImportPaths");
        if string_imports.is_empty() && dirs.contains("views") {
            string_imports.push("views".to_owned());
        }
        let srcs = source_globs(&source_paths, &source_files);
        let provides = provided_modules(name, &imports, &source_paths, &source_files, &relative);
        let extra = library_extra(&imports, &srcs, &string_imports);
        let nested = parse_dependencies(&manifest).map_err(|error| failed(error.to_string()))?;
        Ok(Described {
            kept: false,
            nested: nested.clone(),
            package: Package {
                name: name.to_owned(),
                version: version.to_owned(),
                archives: vec![Archive {
                    urls: vec![url],
                    sha256: dx_digest::sha256_hex(&bytes),
                    strip_prefix,
                    platform: String::new(),
                    kind: String::new(),
                }],
                deps: nested.into_keys().collect(),
                provides: provides.into_iter().collect(),
                dev: false,
                extra,
            },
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
        listed: &mut BTreeMap<String, Vec<(Version, String)>>,
    ) -> Result<String, Error> {
        let prerelease = ranges.iter().any(Range::names_prerelease);
        let allowed = |version: &Version| {
            (prerelease || version.pre.is_none())
                && ranges.iter().all(|range| range.allows(version))
        };
        if let Some(text) = selected
            && Version::parse(text).is_some_and(|version| allowed(&version))
        {
            return Ok(text.to_owned());
        }
        let candidates = match listed.entry(name.to_owned()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(slot) => slot.insert(self.versions(name)?),
        };
        candidates
            .iter()
            .filter(|entry| allowed(&entry.0))
            .max_by(|left_value, second| left_value.0.cmp(&second.0))
            .map(|entry| entry.1.clone())
            .ok_or_else(|| {
                let wanted: Vec<&str> = ranges.iter().map(|range| range.text.as_str()).collect();
                Error::new(format!(
                    "no version of {name} satisfies {}",
                    wanted.join(" and ")
                ))
            })
    }

    fn versions(&self, name: &str) -> Result<Vec<(Version, String)>, Error> {
        let url = versions_url(name);
        let body = self
            .download
            .bytes(&url)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        let list: Vec<String> =
            serde_json::from_slice(&body).map_err(|error| Error::new(format!("{url}: {error}")))?;
        Ok(list
            .into_iter()
            .filter_map(|text| Some((Version::parse(&text)?, text)))
            .collect())
    }
}

struct Members {
    files: BTreeMap<String, Vec<u8>>,
    names: BTreeSet<String>,
}

impl Resolver for Dub<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let read = |name: &str| {
            fs::read_to_string(scratch.set().join(name))
                .map_err(|error| Error::new(format!("{name}: {error}")))
        };
        let manifest = parse_manifest(&self.manifest, read(&self.manifest)?.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = parse_dependencies(&manifest)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let previous = fs::read_to_string(scratch.set().join(&self.state))
            .map(|text| selections(&text))
            .unwrap_or_default();
        let any = Range::parse("*")?;
        let mut listed = BTreeMap::new();
        let mut described: BTreeMap<(String, String), Described> = BTreeMap::new();
        let mut chosen: BTreeMap<String, String> = BTreeMap::new();
        let mut settled = false;
        for _ in 0..ROUNDS {
            let mut wanted: BTreeMap<String, Vec<Range>> = root.clone();
            let mut queue: Vec<String> = root.keys().cloned().collect();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            while let Some(name) = queue.pop() {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let Some(version) = chosen.get(&name) else {
                    continue;
                };
                let Some(found) = described.get(&(name.clone(), version.clone())) else {
                    return Err(Error::new(format!(
                        "{name} {version} was chosen but not described"
                    )));
                };
                for (dep, ranges) in &found.nested {
                    let entry = wanted.entry(dep.clone()).or_default();
                    for range in ranges {
                        if !entry.contains(range) {
                            entry.push(range.clone());
                        }
                    }
                    queue.push(dep.clone());
                }
            }
            let mut next: BTreeMap<String, String> = BTreeMap::new();
            for (name, ranges) in &wanted {
                let selected = chosen
                    .get(name)
                    .or_else(|| previous.get(name))
                    .map(String::as_str);
                let version = self.pick(name, ranges, selected, &mut listed)?;
                let key = (name.clone(), version.clone());
                if let Entry::Vacant(err) = described.entry(key) {
                    let entry = match old.and_then(|lock| unchanged(lock, name, &version)) {
                        Some(package) => Described {
                            kept: true,
                            nested: package
                                .deps
                                .iter()
                                .map(|dep| (dep.clone(), vec![any.clone()]))
                                .collect(),
                            package: package.clone(),
                        },
                        None => self.describe(name, &version)?,
                    };
                    let _unused11 = err.insert(entry);
                }
                let _unused12 = next.insert(name.clone(), version);
            }
            if next == chosen {
                settled = true;
                for (key, entry) in &mut described {
                    if entry.kept
                        && next.get(&key.0) == Some(&key.1)
                        && old.is_some_and(|lock| dependency_moved(lock, &entry.package, &next))
                    {
                        entry.nested = self.describe(&key.0, &key.1)?.nested;
                        entry.kept = false;
                        settled = false;
                    }
                }
                if settled {
                    break;
                }
            }
            chosen = next;
        }
        if !settled {
            return Err(Error::new(
                "the requirements do not settle on one version each",
            ));
        }
        let state = selections_text(&chosen);
        fs::write(scratch.set().join(&self.state), state)
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: chosen
                .iter()
                .map(|(name, version)| {
                    described
                        .get(&(name.clone(), version.clone()))
                        .map(|found| found.package.clone())
                        .ok_or_else(|| {
                            Error::new(format!("{name} {version} was chosen but not described"))
                        })
                })
                .collect::<Result<_, _>>()?,
        })
    }
}

#[must_use]
#[inline]
pub fn versions_url(name: &str) -> String {
    format!("{BASE}/api/packages/{name}/versions")
}

#[must_use]
#[inline]
pub fn archive_url(name: &str, version: &str) -> String {
    format!("{BASE}/packages/{name}/{version}.zip")
}

#[inline]
pub fn parse_dependencies(manifest: &Value) -> Result<BTreeMap<String, Vec<Range>>, Error> {
    let mut deps: BTreeMap<String, Vec<Range>> = BTreeMap::new();
    let Some(entries) = manifest.get("dependencies").and_then(Value::as_object) else {
        return Ok(deps);
    };
    for (key, value) in entries {
        let name = key.split(':').next().unwrap_or(key);
        let text = match value {
            Value::String(text) => text.as_str(),
            Value::Object(fields) => {
                if fields.contains_key("path") || fields.contains_key("repository") {
                    return Err(Error::new(format!(
                        "dependency {key} is selected by path or repository; only registry versions are supported"
                    )));
                }
                if fields.get("optional").and_then(Value::as_bool) == Some(true) {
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
        let ranges = deps.entry(name.to_owned()).or_default();
        if !ranges.contains(&range) {
            ranges.push(range);
        }
    }
    Ok(deps)
}

fn manifest_strings(manifest: &Value, key: &str) -> Vec<String> {
    manifest
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|item| item.trim_end_matches('/').to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn default_source_paths(dirs: &BTreeSet<&str>) -> Vec<String> {
    ["source", "src"]
        .into_iter()
        .filter(|dir| dirs.contains(dir))
        .take(1)
        .map(str::to_owned)
        .collect()
}

fn source_globs(source_paths: &[String], source_files: &[String]) -> Vec<String> {
    let mut srcs = Vec::new();
    for dir in source_paths {
        srcs.push(format!("{dir}/**/*.d"));
        srcs.push(format!("{dir}/**/*.di"));
    }
    srcs.extend(source_files.iter().cloned());
    srcs
}

fn provided_modules(
    name: &str,
    imports: &[String],
    source_paths: &[String],
    source_files: &[String],
    relative: &[String],
) -> BTreeSet<String> {
    let mut provides = BTreeSet::new();
    for dir in imports {
        let prefix = if dir == "." {
            String::new()
        } else {
            format!("{dir}/")
        };
        for member in relative {
            let Some(rest) = member.strip_prefix(&prefix) else {
                continue;
            };
            let compiled = source_paths
                .iter()
                .any(|source| member.starts_with(&format!("{source}/")))
                || source_files.contains(member);
            if !compiled {
                continue;
            }
            let root = match rest.split_once('/') {
                Some((root, _)) => root,
                None => match rest.strip_suffix(".d").or_else(|| rest.strip_suffix(".di")) {
                    Some(root) => root,
                    None => continue,
                },
            };
            let _unused2 = provides.insert(root.to_owned());
        }
    }
    if provides.is_empty() {
        let _unused3 = provides.insert(name.to_owned());
    }
    provides
}

fn library_extra(
    imports: &[String],
    srcs: &[String],
    string_imports: &[String],
) -> BTreeMap<String, Value> {
    let mut layout = serde_json::Map::new();
    let _unused4 = layout.insert("imports".to_owned(), json!(imports));
    let _unused5 = layout.insert("srcs".to_owned(), json!(srcs));
    if !string_imports.is_empty() {
        let _unused6 = layout.insert("string_imports".to_owned(), json!(string_imports));
    }
    let mut extra = BTreeMap::new();
    let _unused7 = extra.insert("d_library".to_owned(), Value::Object(layout));
    extra
}

fn parse_manifest(name: &str, bytes: &[u8]) -> Result<Value, String> {
    let text = String::from_utf8_lossy(bytes);
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("{name}: {error}"))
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
            if name.matches('/').count() <= 1 && base == manifest {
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
        locked.map(|found| &found.version) != chosen.get(dep)
    })
}

fn unchanged<'life_l>(old: &'life_l Lock, name: &str, version: &str) -> Option<&'life_l Package> {
    old.packages.iter().find(|package| {
        package.name == name
            && package.version == version
            && matches!(package.archives.as_slice(), [archive] if archive.urls == [archive_url(name, version)])
            && package.extra.contains_key("d_library")
    })
}

fn selections(text: &str) -> BTreeMap<String, String> {
    let Ok(Value::Object(data)) = serde_json::from_str::<Value>(text) else {
        return BTreeMap::new();
    };
    data.get("versions")
        .and_then(Value::as_object)
        .map(|versions| {
            versions
                .iter()
                .filter_map(|(name, version)| Some((name.clone(), version.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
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
    let Some(hub) = dx_families::hub("dub") else {
        return dx_lock::missing_hub("dub");
    };
    let spec = Spec::from(hub);
    dx_lock::run_process(&spec, &Dub::new(&spec, &HttpFetch::new()), args)
}
