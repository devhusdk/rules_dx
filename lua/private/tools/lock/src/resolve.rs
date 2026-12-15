#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod rockspec;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::fmt;
use std::fs;
use std::path::Path;

use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use rockspec::Value;
use serde_json::{Value as Json, json};

pub const BASE: &str = "https://luarocks.org";

pub const MANIFEST: &str = "manifest-5.5.json";

const WIDTH: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Version {
    count: usize,
    parts: Vec<(i64, u64)>,
    revision: Option<u64>,
}

impl Version {
    fn against(&self, wanted: &Self) -> Ordering {
        match wanted.revision {
            Some(_) => self.full_cmp(wanted),
            None => self.core_cmp(wanted),
        }
    }

    fn core_cmp(&self, other: &Self) -> Ordering {
        let width = self.parts.len().max(other.parts.len());
        for at in 0..width {
            let left = self.parts.get(at).copied().unwrap_or((0, 0));
            let right = other.parts.get(at).copied().unwrap_or((0, 0));
            match left.cmp(&right) {
                Ordering::Equal => {}
                unequal @ (Ordering::Less | Ordering::Greater) => return unequal,
            }
        }
        Ordering::Equal
    }

    fn full_cmp(&self, other: &Self) -> Ordering {
        self.core_cmp(other)
            .then(self.revision.unwrap_or(0).cmp(&other.revision.unwrap_or(0)))
    }

    fn parse(text: &str) -> Self {
        let (core, revision) = match text.rsplit_once('-') {
            Some((head, tail))
                if !head.is_empty()
                    && tail.bytes().all(|item| item.is_ascii_digit())
                    && !tail.is_empty() =>
            {
                (head, tail.parse().ok())
            }
            _ => (text, None),
        };
        let mut parts = Vec::new();
        let mut token = String::new();
        let flush = |word: &mut String, list: &mut Vec<(i64, u64)>| {
            if word.is_empty() {
                return;
            }
            if let Ok(number) = word.parse::<u64>() {
                list.push((0, number));
            } else {
                let rank = match word.to_ascii_lowercase().as_str() {
                    "alpha" => -1_000_000,
                    "beta" => -100_000,
                    "pre" => -10_000,
                    "rc" => -1_000,
                    "dev" | "scm" | "cvs" | "git" | "svn" => -100,
                    _ => -50,
                };
                list.push((rank, 0));
            }
            word.clear();
        };
        let mut digits = None;
        for ch in core.chars() {
            if !ch.is_ascii_alphanumeric() {
                flush(&mut token, &mut parts);
                digits = None;
                continue;
            }
            if digits.is_some_and(|was| was != ch.is_ascii_digit()) {
                flush(&mut token, &mut parts);
            }
            digits = Some(ch.is_ascii_digit());
            token.push(ch);
        }
        flush(&mut token, &mut parts);
        let count = parts.len();
        parts.resize(WIDTH.max(count), (0, 0));
        Self {
            count,
            parts,
            revision,
        }
    }

    fn release(&self) -> bool {
        self.parts.iter().all(|&(rank, _)| rank >= 0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Op {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    Ne,
    Pessimistic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Bound {
    op: Op,
    version: Version,
}

impl Bound {
    fn allows(&self, candidate: &Version) -> bool {
        let order = candidate.against(&self.version);
        match self.op {
            Op::Eq => order == Ordering::Equal,
            Op::Ne => order != Ordering::Equal,
            Op::Ge => order != Ordering::Less,
            Op::Gt => order == Ordering::Greater,
            Op::Le => order != Ordering::Greater,
            Op::Lt => order == Ordering::Less,
            Op::Pessimistic => {
                let keep = self.version.count;
                candidate.parts.get(..keep) == self.version.parts.get(..keep)
                    && self
                        .version
                        .revision
                        .is_none_or(|revision| candidate.revision == Some(revision))
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Need {
    bounds: Vec<Bound>,
    name: String,
}

struct Described {
    deps: Vec<Need>,
    modules: BTreeMap<String, String>,
    strip_prefix: String,
    urls: Vec<String>,
}

pub struct Lua<'a> {
    base: String,
    download: &'a dyn Download,
    manifest: String,
}

impl fmt::Debug for Lua<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lua")
            .field("base", &self.base)
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

impl<'a> Lua<'a> {
    #[must_use]
    #[inline]
    pub fn new(spec: &Spec, base: &str, download: &'a dyn Download) -> Self {
        Self {
            base: base.to_owned(),
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
        }
    }

    fn releases(index: &Json, rock: &str) -> Result<Vec<(Version, String)>, Error> {
        let versions = index
            .get("repository")
            .and_then(|repository| repository.get(rock))
            .and_then(Json::as_object)
            .ok_or_else(|| Error::new(format!("{rock} is not in {MANIFEST}")))?;
        Ok(versions
            .keys()
            .map(|text| (Version::parse(text), text.clone()))
            .filter(|(version, _)| version.release())
            .collect())
    }

    #[must_use]
    #[inline]
    pub fn spec(hub: &dx_families::Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }

    fn text(&self, name: &str) -> Result<String, Error> {
        let url = format!("{}/{name}", self.base);
        let bytes = self
            .download
            .bytes(&url)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        String::from_utf8(bytes).map_err(|error| Error::new(format!("{url} is not UTF-8: {error}")))
    }
}

impl Resolver for Lua<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let mut queue = queued(scratch, &self.manifest)?;
        let mut wanted: BTreeMap<String, Vec<Bound>> = BTreeMap::new();
        let mut chosen: BTreeMap<String, Package> = BTreeMap::new();
        let mut index: Option<Json> = None;
        while let Some(mut need) = queue.pop() {
            let bounds = wanted.entry(need.name.clone()).or_default();
            bounds.extend(need.bounds.iter().cloned());
            need.bounds = bounds.clone();
            if let Some(package) = chosen.get(&need.name) {
                let version = Version::parse(&package.version);
                if need.bounds.iter().all(|bound| bound.allows(&version)) {
                    continue;
                }
                return Err(Error::new(format!(
                    "{} {} does not satisfy every dependency on {}",
                    need.name, package.version, need.name
                )));
            }
            if let Some(package) = locked(old, &need) {
                queue.extend(package.deps.iter().map(|name| Need {
                    name: name.clone(),
                    bounds: Vec::new(),
                }));
                let _unused3 = chosen.insert(need.name, package);
                continue;
            }
            if index.is_none() {
                index = Some(
                    serde_json::from_str(&self.text(MANIFEST)?)
                        .map_err(|error| Error::new(format!("{MANIFEST}: {error}")))?,
                );
            }
            let mut releases = Self::releases(index.as_ref().unwrap_or(&Json::Null), &need.name)?;
            releases.retain(|(version, _)| need.bounds.iter().all(|bound| bound.allows(version)));
            releases.sort_by(|left, right| left.0.full_cmp(&right.0));
            let (_, version) = releases.pop().ok_or_else(|| {
                Error::new(format!(
                    "{} has no release that satisfies its dependencies",
                    need.name
                ))
            })?;
            let spec = self.text(&format!("{}-{version}.rockspec", need.name))?;
            let described = describe(&need.name, &version, &spec).map_err(Error::new)?;
            let mut deps: Vec<String> = described.deps.iter().map(|dep| dep.name.clone()).collect();
            deps.sort();
            deps.dedup();
            queue.extend(described.deps);
            let provides: Vec<String> = described.modules.keys().cloned().collect();
            let mut extra = BTreeMap::new();
            let _unused4 = extra.insert("lua_modules".to_owned(), json!(described.modules));
            let _unused5 = chosen.insert(
                need.name.clone(),
                Package {
                    archives: vec![Archive {
                        kind: String::new(),
                        platform: String::new(),
                        sha256: String::new(),
                        strip_prefix: described.strip_prefix,
                        urls: described.urls,
                    }],
                    deps,
                    dev: false,
                    extra,
                    name: need.name,
                    provides,
                    version,
                },
            );
        }
        let known: BTreeSet<&String> = chosen.keys().collect();
        for package in chosen.values() {
            if let Some(missing) = package.deps.iter().find(|dep| !known.contains(dep)) {
                return Err(Error::new(format!(
                    "{} depends on {missing}, which is not locked",
                    package.name
                )));
            }
        }
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: chosen.into_values().collect(),
        })
    }

    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

fn parse_need(raw: &str) -> Result<Need, String> {
    let entry = raw.trim();
    let end = entry
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')))
        .unwrap_or(entry.len());
    let (name, rest) = entry.split_at(end);
    if name.is_empty() {
        return Err(format!("{entry:?} names no rock"));
    }
    let mut bounds = Vec::new();
    for piece in rest
        .split(',')
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
    {
        let (op, version) = [
            ("~>", Op::Pessimistic),
            ("==", Op::Eq),
            ("~=", Op::Ne),
            (">=", Op::Ge),
            ("<=", Op::Le),
            (">", Op::Gt),
            ("<", Op::Lt),
            ("=", Op::Eq),
        ]
        .iter()
        .find_map(|&(text, op)| piece.strip_prefix(text).map(|version| (op, version.trim())))
        .unwrap_or((Op::Eq, piece));
        if version.is_empty() {
            return Err(format!("{entry:?} has a bound without a version"));
        }
        bounds.push(Bound {
            op,
            version: Version::parse(version),
        });
    }
    Ok(Need {
        bounds,
        name: name.to_owned(),
    })
}

fn needs_of(table: Option<&Value>) -> Result<Vec<Need>, String> {
    let mut needs = Vec::new();
    for entry in table
        .and_then(Value::table)
        .map_or(&[][..], |table| &*table.list)
    {
        let text = entry.text().ok_or("a dependency is not a string")?;
        let need = parse_need(text)?;
        if need.name != "lua" {
            needs.push(need);
        }
    }
    Ok(needs)
}

fn archive_dir(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or(path);
    for suffix in [".tar.gz", ".tar.bz2", ".tar.xz", ".tgz", ".zip"] {
        if let Some(stem) = name.strip_suffix(suffix) {
            return stem.to_owned();
        }
    }
    name.to_owned()
}

fn github_repo(url: &str) -> Option<(String, String)> {
    let rest = [
        "git+https://github.com/",
        "git://github.com/",
        "git+ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    let (owner, repo) = rest.split_once('/')?;
    if repo.contains('/') {
        return None;
    }
    Some((
        owner.to_owned(),
        repo.strip_suffix(".git").unwrap_or(repo).to_owned(),
    ))
}

fn source_of(rock: &str, source: Option<&Value>) -> Result<(Vec<String>, String), String> {
    let table = source.and_then(Value::table);
    let field = |name: &str| {
        table
            .and_then(|table| table.map.get(name))
            .and_then(Value::text)
    };
    let url = field("url").ok_or_else(|| format!("{rock}: source.url is missing"))?;
    if let Some((owner, repo)) = github_repo(url) {
        let tag = field("tag").ok_or_else(|| {
            format!("{rock}: source {url} has no tag; only GitHub tags are supported")
        })?;
        let dir = field("dir").map_or_else(
            || format!("{repo}-{}", tag.strip_prefix('v').unwrap_or(tag)),
            str::to_owned,
        );
        return Ok((
            vec![format!(
                "https://github.com/{owner}/{repo}/archive/refs/tags/{tag}.tar.gz"
            )],
            dir,
        ));
    }
    if !url.starts_with("https://") || Path::new(url).extension().is_some_and(|ext| ext == "git") {
        return Err(format!(
            "{rock}: source {url} is not an https archive URL or a GitHub tag"
        ));
    }
    Ok((
        vec![url.to_owned()],
        field("dir").map_or_else(|| archive_dir(url), str::to_owned),
    ))
}

fn module_path(module: &str) -> String {
    format!("{}.lua", module.replace('.', "/"))
}

fn has_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
}

fn describe(rock: &str, version: &str, text: &str) -> Result<Described, String> {
    let globals = rockspec::parse(text)?;
    let package = globals.get("package").and_then(Value::text);
    let found = globals.get("version").and_then(Value::text);
    if package != Some(rock) || found != Some(version) {
        return Err(format!(
            "{rock} {version}: the rockspec describes {} {}",
            package.unwrap_or("?"),
            found.unwrap_or("?")
        ));
    }
    let (urls, strip_prefix) = source_of(rock, globals.get("source"))?;
    let build = globals.get("build").and_then(Value::table);
    let kind = build
        .and_then(|build| build.map.get("type"))
        .and_then(Value::text)
        .unwrap_or("builtin");
    if kind != "builtin" {
        return Err(format!(
            "{rock}: build.type {kind} is not supported; only builtin"
        ));
    }
    let mut modules = BTreeMap::new();
    let listed = build
        .and_then(|build| build.map.get("modules"))
        .and_then(Value::table);
    for (module, raw) in listed.map_or_else(BTreeMap::new, |table| table.map.clone()) {
        let path = raw.text().ok_or_else(|| {
            format!("{rock}: module {module} is a C module; only Lua sources are supported")
        })?;
        if path.starts_with('/')
            || path.contains('\\')
            || has_drive(path)
            || path.split('/').any(|part| part == "..")
        {
            return Err(format!(
                "{rock}: module {module} has the path {path:?}; it must be a relative path inside the source"
            ));
        }
        let _unused1 = modules.insert(module, path.to_owned());
    }
    if modules.is_empty() {
        return Err(format!("{rock}: build.modules is empty"));
    }
    let _unused2 = root_of(rock, &modules)?;
    Ok(Described {
        deps: needs_of(globals.get("dependencies"))?,
        modules,
        strip_prefix,
        urls,
    })
}

fn root_of(rock: &str, modules: &BTreeMap<String, String>) -> Result<String, String> {
    let mut root: Option<String> = None;
    for (module, path) in modules {
        let canonical = module_path(module);
        let prefix = path
            .strip_suffix(&canonical)
            .filter(|prefix| prefix.is_empty() || prefix.ends_with('/'))
            .map(|prefix| prefix.trim_end_matches('/').to_owned())
            .ok_or_else(|| {
                format!("{rock}: module {module} is {path}; it must end in {canonical}")
            })?;
        if root.as_ref().is_some_and(|known| *known != prefix) {
            return Err(format!("{rock}: modules do not share one source directory"));
        }
        root = Some(prefix);
    }
    Ok(root.unwrap_or_default())
}

fn locked(old: Option<&Lock>, need: &Need) -> Option<Package> {
    let package = old?
        .packages
        .iter()
        .find(|package| package.name == need.name)?;
    let version = Version::parse(&package.version);
    (package.extra.contains_key("lua_modules")
        && need.bounds.iter().all(|bound| bound.allows(&version)))
    .then(|| package.clone())
}

fn queued(scratch: &Scratch, manifest: &str) -> Result<Vec<Need>, Error> {
    let (head, tail) = manifest.split_once('*').unwrap_or((manifest, ""));
    let mut names: Vec<String> = fs::read_dir(scratch.set())
        .map_err(|error| Error::new(format!("{manifest}: {error}")))?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| {
            name.len() >= head.len() + tail.len() && name.starts_with(head) && name.ends_with(tail)
        })
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(Error::new(format!("no {manifest} in the set")));
    }
    let mut queue: Vec<Need> = Vec::new();
    for name in &names {
        let text = fs::read_to_string(scratch.set().join(name))
            .map_err(|error| Error::new(format!("{name}: {error}")))?;
        let globals =
            rockspec::parse(&text).map_err(|error| Error::new(format!("{name}: {error}")))?;
        queue.extend(
            needs_of(globals.get("dependencies"))
                .map_err(|error| Error::new(format!("{name}: {error}")))?,
        );
    }
    Ok(queue)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("luarocks") else {
        eprintln!("luarocks has no registry entry");
        return 2;
    };
    let spec = Lua::spec(hub);
    dx_lock::run_process(&spec, &Lua::new(&spec, BASE, &HttpFetch::new()), args)
}
