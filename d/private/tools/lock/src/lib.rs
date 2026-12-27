use core::fmt;
use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_lockfiles::dub::{self, Selection};
use dx_semver::Version;
use serde_json::{Value, json};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, ErrorKind};
use std::path::Path;

pub const BASE: &str = "https://code.dlang.org";

const MEMBER_LIMIT: u64 = 8 << 20;

const ROUNDS: usize = 64;

const SUB_PACKAGE: char = '.';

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
                version >= wanted && version.same_prefix(wanted, if zero { 2 } else { 1 })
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

struct Layout {
    extra: BTreeMap<String, Value>,
    provides: BTreeSet<String>,
}

#[derive(Clone)]
struct Described {
    kept: bool,
    nested: BTreeMap<String, Vec<Range>>,
    package: Package,
}

impl<'input> Dub<'input> {
    fn describe(
        &self,
        name: &str,
        version: &str,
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
        let manifest: Value = if let Some(sub_name) = sub {
            self.recipe(base, version, fetched)?
                .and_then(|recipe| sub_package(recipe, sub_name))
                .cloned()
                .ok_or_else(|| {
                    failed(format!(
                        "the registry lists no sub-package {sub_name} of {base}"
                    ))
                })?
        } else if let Some(manifest_bytes) = members.files.get(&path(&self.manifest)) {
            parse_manifest(&self.manifest, manifest_bytes).map_err(failed)?
        } else if relative.iter().any(|member| member == "dub.sdl") {
            self.recipe(base, version, fetched)?
                .cloned()
                .ok_or_else(|| failed("the registry has no recipe for its dub.sdl".to_owned()))?
        } else {
            return Err(failed(format!("has no {}", self.manifest)));
        };
        let layout = self
            .layout(name, &manifest, sub.is_some(), &relative)
            .map_err(failed)?;
        let nested =
            package_dependencies(&manifest, base).map_err(|error| failed(error.to_string()))?;
        Ok(Described {
            kept: false,
            nested: nested.clone(),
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
                deps: nested.into_keys().collect(),
                provides: layout.provides.into_iter().collect(),
                dev: false,
                extra: layout.extra,
            },
        })
    }

    fn layout(
        &self,
        name: &str,
        manifest: &Value,
        is_sub: bool,
        relative: &[String],
    ) -> Result<Layout, String> {
        if manifest.get("targetType").and_then(Value::as_str) == Some("none") {
            return Ok(Layout {
                extra: library_extra(&[], &[], &[]),
                provides: BTreeSet::new(),
            });
        }
        let root = match manifest.get("path").and_then(Value::as_str) {
            Some(path) if is_sub => package_path(".", path)?,
            _ => ".".to_owned(),
        };
        let paths = |key: &str| -> Result<Vec<String>, String> {
            manifest_strings(manifest, key)
                .iter()
                .map(|path| package_path(&root, path))
                .collect()
        };
        let default = |dirs: &[&str]| -> Vec<String> {
            dirs.iter()
                .filter_map(|dir| package_path(&root, dir).ok())
                .find(|dir| {
                    relative
                        .iter()
                        .any(|member| member.starts_with(&dir_prefix(dir)))
                })
                .into_iter()
                .collect()
        };
        let mut source_paths = paths("sourcePaths")?;
        if source_paths.is_empty() {
            source_paths = default(&["source", "src"]);
        }
        let source_files = paths("sourceFiles")?;
        if source_paths.is_empty() && source_files.is_empty() {
            return Err(format!(
                "has no sourcePaths or sourceFiles in {} and no source or src directory",
                self.manifest
            ));
        }
        let mut imports = paths("importPaths")?;
        if imports.is_empty() {
            imports.clone_from(&source_paths);
        }
        let mut string_imports = paths("stringImportPaths")?;
        if string_imports.is_empty() {
            string_imports = default(&["views"]);
        }
        let srcs = source_globs(&source_paths, &source_files);
        Ok(Layout {
            provides: provided_modules(name, &imports, &source_paths, &source_files, relative),
            extra: library_extra(&imports, &srcs, &string_imports),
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
        let previous = selections(&scratch.set().join(&self.state))
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        let any = Range::parse("*")?;
        let mut fetched = Fetched::default();
        let mut described: BTreeMap<(String, String), Described> = BTreeMap::new();
        let mut chosen: BTreeMap<String, String> = BTreeMap::new();
        let mut packages: BTreeSet<String> = BTreeSet::new();
        let mut settled = false;
        for _ in 0..ROUNDS {
            let mut wanted: BTreeMap<String, Vec<Range>> = root.clone();
            let mut queue: Vec<String> = root.keys().cloned().collect();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            while let Some(name) = queue.pop() {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let Some(version) = chosen.get(split_name(&name).0) else {
                    continue;
                };
                let Some(found) = described.get(&(name, version.clone())) else {
                    continue;
                };
                for (dep, ranges) in &found.nested {
                    add_ranges(wanted.entry(dep.clone()).or_default(), ranges);
                    queue.push(dep.clone());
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
            for name in wanted.keys() {
                let Some(version) = next.get(split_name(name).0) else {
                    continue;
                };
                if let Entry::Vacant(slot) = described.entry((name.clone(), version.clone())) {
                    let entry = match old.and_then(|lock| unchanged(lock, name, version)) {
                        Some(package) => Described {
                            kept: true,
                            nested: package
                                .deps
                                .iter()
                                .map(|dep| (dep.clone(), vec![any.clone()]))
                                .collect(),
                            package: package.clone(),
                        },
                        None => self.describe(name, version, &mut fetched)?,
                    };
                    let _unused11 = slot.insert(entry);
                }
            }
            let names: BTreeSet<String> = wanted.into_keys().collect();
            if next == chosen && names == packages {
                settled = true;
                for (key, entry) in &mut described {
                    if entry.kept
                        && names.contains(&key.0)
                        && next.get(split_name(&key.0).0) == Some(&key.1)
                        && old.is_some_and(|lock| dependency_moved(lock, &entry.package, &next))
                    {
                        entry.nested = self.describe(&key.0, &key.1, &mut fetched)?.nested;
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
        }
        if !settled {
            return Err(Error::new(
                "the requirements do not settle on one version each",
            ));
        }
        let state = selections_text(&chosen);
        dx_atomic_fs::write_scratch(&scratch.set().join(&self.state), state.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        Ok(Resolution {
            packages: packages
                .into_iter()
                .map(|name| {
                    let version = chosen.get(split_name(&name).0).cloned().unwrap_or_default();
                    described
                        .remove(&(name.clone(), version))
                        .map(|found| found.package)
                        .ok_or_else(|| Error::new(format!("{name} was chosen but not described")))
                })
                .collect::<Result<_, _>>()?,
        })
    }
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

#[inline]
pub fn parse_dependencies(manifest: &Value) -> Result<BTreeMap<String, Vec<Range>>, Error> {
    let own = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let is_local = |key: &str, value: &Value| {
        let base = key.split(':').next().unwrap_or(key);
        base.is_empty() || base == own || value.get("path").is_some()
    };
    let mut remote = manifest.clone();
    if let Some(entries) = remote
        .get_mut("dependencies")
        .and_then(Value::as_object_mut)
    {
        entries.retain(|key, value| !is_local(key, value));
    }
    package_dependencies(&remote, own)
}

fn package_dependencies(
    manifest: &Value,
    owner: &str,
) -> Result<BTreeMap<String, Vec<Range>>, Error> {
    let mut deps: BTreeMap<String, Vec<Range>> = BTreeMap::new();
    let Some(entries) = manifest.get("dependencies").and_then(Value::as_object) else {
        return Ok(deps);
    };
    for (key, value) in entries {
        let (named, sub) = key.split_once(':').unwrap_or((key, ""));
        let base = if named.is_empty() { owner } else { named };
        let name = if sub.is_empty() {
            base.to_owned()
        } else {
            format!("{base}{SUB_PACKAGE}{sub}")
        };
        let text = match value {
            Value::String(text) => text.as_str(),
            Value::Object(_) if base == owner => "*",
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
        add_ranges(deps.entry(name).or_default(), &[range]);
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

fn package_path(root: &str, path: &str) -> Result<String, String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in root.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(format!("{path} is outside the package"));
                }
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Ok(".".to_owned());
    }
    Ok(parts.join("/"))
}

fn dir_prefix(dir: &str) -> String {
    if dir == "." {
        String::new()
    } else {
        format!("{dir}/")
    }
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

fn source_globs(source_paths: &[String], source_files: &[String]) -> Vec<String> {
    let mut srcs = Vec::new();
    for dir in source_paths {
        let prefix = dir_prefix(dir);
        srcs.push(format!("{prefix}**/*.d"));
        srcs.push(format!("{prefix}**/*.di"));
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
        let prefix = dir_prefix(dir);
        for member in relative {
            let Some(rest) = member.strip_prefix(&prefix) else {
                continue;
            };
            let compiled = source_paths
                .iter()
                .any(|source| member.starts_with(&dir_prefix(source)))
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
        locked.map(|found| &found.version) != chosen.get(split_name(dep).0)
    })
}

fn unchanged<'life_l>(old: &'life_l Lock, name: &str, version: &str) -> Option<&'life_l Package> {
    old.locked(name, version, &archive_url(split_name(name).0, version))
        .filter(|package| package.extra.contains_key("d_library"))
}

fn selections(path: &Path) -> Result<BTreeMap<String, String>, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(Error::new(error.to_string())),
    };
    let found = dub::selections(&text).map_err(|error| Error::new(error.to_string()))?;
    Ok(found
        .into_iter()
        .filter_map(|(name, selection)| match selection {
            Selection::Version(version) => Some((name, version)),
            Selection::Path(_) | Selection::Repository { .. } => None,
        })
        .collect())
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
