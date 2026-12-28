extern crate alloc;

mod rockspec;
mod solver;

use alloc::collections::BTreeMap;
use core::cell::RefCell;
use core::cmp::Ordering;
use core::fmt;
use std::fs;
use std::path::Path;

use dx_lock::{Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use dx_manifest::{DEV, Format as _, NORMAL};
use dx_rockspec::Rockspec;
use rockspec::{Table, Value};
use serde_json::{Value as Json, json};
use solver::Solver;

pub const BASE: &str = "https://luarocks.org";

pub const MANIFEST: &str = "manifest-5.5.json";

const WIDTH: usize = 16;

const DEPS: &str = "lua_deps";

const PLATFORM_DEPS: &str = "lua_platform_deps";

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
    requirement: String,
}

impl Need {
    fn allows(&self, candidate: &Version) -> bool {
        self.bounds.iter().all(|bound| bound.allows(candidate))
    }
}

impl fmt::Display for Need {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(format!("{} {}", self.name, self.requirement).trim_end())
    }
}

struct Described {
    deps: Vec<Need>,
    modules: BTreeMap<String, String>,
    native: BTreeMap<String, Json>,
    platform_deps: BTreeMap<String, Vec<String>>,
    strip_prefix: String,
    urls: Vec<String>,
}

pub struct Lua<'a> {
    base: String,
    download: &'a dyn Download,
    manifest: String,
    skipped: RefCell<Vec<Skipped>>,
}

struct Skipped {
    by: String,
    need: String,
    platform: String,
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
            skipped: RefCell::default(),
        }
    }

    fn releases(index: &Json, rock: &str) -> Result<Vec<String>, String> {
        let versions = index
            .get("repository")
            .and_then(|repository| repository.get(rock))
            .and_then(Json::as_object)
            .ok_or_else(|| format!("{rock} is not in {MANIFEST}"))?;
        let mut releases: Vec<(Version, &String)> = versions
            .keys()
            .map(|text| (Version::parse(text), text))
            .filter(|(version, _)| version.release())
            .collect();
        releases.sort_by(|left, right| left.0.full_cmp(&right.0));
        Ok(releases.into_iter().map(|(_, text)| text.clone()).collect())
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
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let (roots, skipped) = queued(scratch, &self.manifest)?;
        let _earlier = self.skipped.replace(skipped);
        Ok(Resolution {
            packages: Solver::new(self, old, roots).solve()?,
        })
    }

    #[inline]
    fn warnings(&self, lock: &Lock) -> Vec<String> {
        let own = self.skipped.borrow();
        let own = own
            .iter()
            .map(|skip| (skip.by.clone(), skip.platform.as_str(), skip.need.as_str()));
        let rocks = lock.packages.iter().flat_map(|package| {
            platform_deps(package).map(move |(platform, need)| {
                (
                    format!("{} {}", package.name, package.version),
                    platform,
                    need,
                )
            })
        });
        own.chain(rocks)
            .filter(|&(_, _, need)| !is_met(lock, need))
            .map(|(by, platform, need)| {
                format!(
                    "{by} needs {need} on {platform}, but dx does not lock dependencies of one platform. If you need the rock, add {need:?} to `dependencies` in your rockspec, outside `platforms`"
                )
            })
            .collect()
    }
}

fn platform_deps(package: &Package) -> impl Iterator<Item = (&str, &str)> {
    package
        .extra
        .get(PLATFORM_DEPS)
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .flat_map(|(platform, needs)| {
            needs
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
                .map(|need| (platform.as_str(), need))
        })
}

fn is_met(lock: &Lock, need: &str) -> bool {
    parse_need(need).is_ok_and(|need| {
        lock.packages.iter().any(|package| {
            package.name == need.name && need.allows(&Version::parse(&package.version))
        })
    })
}

fn locked_needs(package: &Package) -> Result<Vec<Need>, Error> {
    package
        .extra
        .get(DEPS)
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .map(|(name, requirement)| {
            let requirement = requirement
                .as_str()
                .ok_or_else(|| format!("{DEPS} of {name} is not a string"))?;
            parse_need(&format!("{name} {requirement}"))
        })
        .collect::<Result<_, String>>()
        .map_err(|error| Error::new(format!("{} {}: {error}", package.name, package.version)))
}

fn package_of(name: &str, version: &str, described: Described) -> Package {
    let provides = provided(&described);
    let mut requirements: BTreeMap<String, String> = BTreeMap::new();
    for need in described.deps {
        let all = requirements.entry(need.name).or_default();
        if !all.is_empty() && !need.requirement.is_empty() {
            all.push_str(", ");
        }
        all.push_str(&need.requirement);
    }
    let deps = requirements.keys().cloned().collect();
    let mut extra = BTreeMap::from([("lua_modules".to_owned(), json!(described.modules))]);
    if !described.native.is_empty() {
        let _unused13 = extra.insert("c_modules".to_owned(), json!(described.native));
    }
    if !requirements.is_empty() {
        let _new = extra.insert(DEPS.to_owned(), json!(requirements));
    }
    if !described.platform_deps.is_empty() {
        let _new = extra.insert(PLATFORM_DEPS.to_owned(), json!(described.platform_deps));
    }
    Package {
        archives: vec![Archive {
            kind: String::new(),
            platform: String::new(),
            sha256: String::new(),
            sha512: String::new(),
            strip_prefix: described.strip_prefix,
            urls: described.urls,
        }],
        deps,
        dev: false,
        extra,
        name: name.to_owned(),
        provides,
        version: version.to_owned(),
    }
}

fn provided(described: &Described) -> Vec<String> {
    let mut names: Vec<String> = described
        .modules
        .iter()
        .map(|(module, path)| {
            let short = path
                .strip_suffix("init.lua")
                .filter(|head| head.ends_with('/'))
                .and_then(|_| module.strip_suffix(".init"));
            short.unwrap_or(module).to_owned()
        })
        .chain(described.native.keys().cloned())
        .collect();
    names.sort();
    names.dedup();
    names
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
        requirement: rest.trim().to_owned(),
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

fn platform_needs(table: Option<&Value>) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut all = BTreeMap::new();
    let platforms = entries(table.and_then(Value::table), "platforms");
    for (platform, listed) in platforms.into_iter().flat_map(|found| &found.map) {
        let needs: Vec<String> = needs_of(Some(listed))?
            .iter()
            .map(Need::to_string)
            .collect();
        if !needs.is_empty() {
            let _new = all.insert(platform.clone(), needs);
        }
    }
    Ok(all)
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

fn source_of(
    rock: &str,
    version: &str,
    source: Option<&Value>,
) -> Result<(Vec<String>, String), String> {
    let table = source.and_then(Value::table);
    let field = |name: &str| {
        table
            .and_then(|table| table.map.get(name))
            .and_then(Value::text)
    };
    let url = field("url").ok_or_else(|| format!("{rock}: source.url is missing"))?;
    if let Some((owner, repo)) = github_repo(url) {
        let release = version
            .rsplit_once('-')
            .map_or(version, |(release, _)| release);
        let release_branch =
            field("branch").filter(|branch| branch.strip_prefix('v').unwrap_or(branch) == release);
        let tag = field("tag").or(release_branch).ok_or_else(|| {
            format!("{rock}: source {url} has no tag; only GitHub tags are supported")
        })?;
        let dir = field("dir").unwrap_or_default().to_owned();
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
    let (urls, strip_prefix) = source_of(rock, version, globals.get("source"))?;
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
    let (modules, native) = modules_of(rock, build)?;
    if modules.is_empty() && native.is_empty() {
        return Err(format!("{rock}: build.modules is empty"));
    }
    Ok(Described {
        deps: needs_of(globals.get("dependencies"))?,
        modules,
        native,
        platform_deps: platform_needs(globals.get("dependencies"))?,
        strip_prefix,
        urls,
    })
}

const SYSTEMS: [(&str, &[&str]); 3] = [
    ("linux", &["unix", "linux"]),
    ("macos", &["unix", "macosx"]),
    ("windows", &["win32", "windows"]),
];

type Modules = (BTreeMap<String, String>, BTreeMap<String, Json>);

fn entries<'a>(table: Option<&'a Table>, key: &str) -> Option<&'a Table> {
    table
        .and_then(|table| table.map.get(key))
        .and_then(Value::table)
}

fn source_path(rock: &str, module: &str, path: &str) -> Result<String, String> {
    if path.starts_with('/')
        || path.contains('\\')
        || has_drive(path)
        || path.split('/').any(|part| part == "..")
    {
        return Err(format!(
            "{rock}: module {module} has the path {path:?}; it must be a relative path inside the source"
        ));
    }
    Ok(path.to_owned())
}

fn strings(rock: &str, module: &str, value: Option<&Value>) -> Result<Vec<String>, String> {
    let wrong = || format!("{rock}: module {module} has a field that is not a list of strings");
    match value {
        None | Some(Value::Nil) => Ok(Vec::new()),
        Some(Value::Text(text)) => Ok(vec![text.clone()]),
        Some(Value::Table(table)) => table
            .list
            .iter()
            .map(|item| item.text().map(str::to_owned).ok_or_else(wrong))
            .collect(),
        Some(Value::Flag(_)) => Err(wrong()),
    }
}

fn native_module(rock: &str, module: &str, raw: &Value) -> Result<Option<Json>, String> {
    let table = raw.table();
    let sources = match table {
        None => {
            let path = raw
                .text()
                .ok_or_else(|| format!("{rock}: module {module} is not a path or a table"))?;
            if Path::new(path).extension().is_none_or(|ext| ext != "c") {
                return Ok(None);
            }
            vec![path.to_owned()]
        }
        Some(table) if table.map.contains_key("sources") => {
            strings(rock, module, table.map.get("sources"))?
        }
        Some(table) => table
            .list
            .iter()
            .map(|item| {
                item.text().map(str::to_owned).ok_or_else(|| {
                    format!("{rock}: module {module} has a source that is not a string")
                })
            })
            .collect::<Result<_, _>>()?,
    };
    if sources.is_empty() {
        return Err(format!("{rock}: module {module} has no sources"));
    }
    let field = |name: &str| strings(rock, module, table.and_then(|table| table.map.get(name)));
    let inside = |paths: Vec<String>| {
        paths
            .iter()
            .map(|path| source_path(rock, module, path))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(Some(json!({
        "defines": field("defines")?,
        "incdirs": inside(field("incdirs")?.into_iter().filter(|dir| !dir.starts_with("$(")).collect())?,
        "libraries": field("libraries")?,
        "sources": inside(sources)?,
    })))
}

fn modules_of(rock: &str, build: Option<&Table>) -> Result<Modules, String> {
    let platforms = entries(build, "platforms");
    let mut modules = BTreeMap::new();
    let mut native: BTreeMap<String, serde_json::Map<String, Json>> = BTreeMap::new();
    for (system, names) in SYSTEMS {
        let mut listed = entries(build, "modules")
            .map(|table| table.map.clone())
            .unwrap_or_default();
        for name in names {
            if let Some(found) = entries(entries(platforms, name), "modules") {
                listed.extend(found.map.clone());
            }
        }
        for (module, raw) in listed {
            if let Some(found) = native_module(rock, &module, &raw)? {
                let _unused12 = native
                    .entry(module)
                    .or_default()
                    .insert(system.to_owned(), found);
                continue;
            }
            let path = raw
                .text()
                .ok_or_else(|| format!("{rock}: module {module} is not a path"))?;
            let path = source_path(rock, &module, path)?;
            if modules
                .insert(module.clone(), path.clone())
                .is_some_and(|known| known != path)
            {
                return Err(format!(
                    "{rock}: module {module} has a different Lua file on each platform"
                ));
            }
        }
    }
    let native = native
        .into_iter()
        .map(|(module, systems)| (module, Json::Object(systems)))
        .collect();
    Ok((modules, native))
}

type Queued = (Vec<(String, Need)>, Vec<Skipped>);

fn queued(scratch: &Scratch, manifest: &str) -> Result<Queued, Error> {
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
    let mut queue = Vec::new();
    let mut skipped = Vec::new();
    for name in &names {
        let text = fs::read_to_string(scratch.set().join(name))
            .map_err(|error| Error::new(format!("{name}: {error}")))?;
        let failed = |error: &dyn fmt::Display| Error::new(format!("{name}: {error}"));
        let listed = Rockspec.read(&text).map_err(|error| failed(&error))?;
        for rock in listed.dependencies {
            if ![NORMAL, DEV].contains(&rock.group.as_str()) {
                continue;
            }
            let need = parse_need(&format!("{} {}", rock.name, rock.requirement))
                .map_err(|error| failed(&error))?;
            if rock.options.is_empty() {
                queue.push((name.clone(), need));
                continue;
            }
            for option in rock.options {
                skipped.push(Skipped {
                    by: name.clone(),
                    need: need.to_string(),
                    platform: option.trim_start_matches("platforms = ").to_owned(),
                });
            }
        }
    }
    Ok((queue, skipped))
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("luarocks", Spec::from, args, |_, spec, http| {
        Box::new(Lua::new(spec, BASE, http))
    })
}
