#![cfg_attr(
    not(test),
    deny(
        clippy::expect_used,
        clippy::unwrap_used,
        clippy::unreachable,
        clippy::todo
    )
)]

extern crate alloc;

mod freeze;
mod ghc;
mod index;
mod members;

use alloc::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write as _};
use std::path::{Path, PathBuf};

use dx_archive::{Format, Limits};

use dx_lock::{
    Archive, Download as _, Error, HttpFetch, Lock, Package, RESOLVER_TIMEOUT, Resolution,
    Resolver, Scratch, Spec, Upgrade,
};
use dx_lockfiles::cabal::{exposed_modules, flag_defaults, project_packages};
use dx_path::host::host_filename;
pub use freeze::Freeze;
pub use ghc::{
    BootPackage, Ghc, GhcTree, Platform, boot_versions, locked_ghc, package_confs, target_settings,
};
pub use index::shared_index;
use serde_json::{Value, json};

pub const HACKAGE: &str = "https://hackage.haskell.org";

const BUILT: &str = "dist-newstyle";

const NO_PLAN: &str = "[Cabal-7107]";

const ZLIB: &str = "zlib";

const BUNDLED_ZLIB: &str = "bundled-c-zlib";

pub type Revisions = BTreeMap<(String, String, String), Revision>;

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Revision {
    pub cabal: String,
    pub number: u64,
}

pub type Fetched = BTreeMap<String, Tarball>;

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Tarball {
    pub flags: BTreeMap<String, bool>,
    pub modules: BTreeSet<String>,
    pub path: PathBuf,
    pub sha256: String,
}

type ByCell = BTreeMap<String, BTreeSet<String>>;

#[derive(Default)]
struct Entry {
    cabal: String,
    cells: BTreeSet<String>,
    components: BTreeSet<String>,
    deps: ByCell,
    flags: BTreeMap<(String, bool), BTreeSet<String>>,
    locked_deps: BTreeSet<String>,
    sdist: String,
    setup_deps: ByCell,
    source: String,
    tools: ByCell,
    url: String,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct Cabal {
    pub cabal: PathBuf,
    pub ghc: PathBuf,
    pub ghc_version: PathBuf,
    pub index: Option<PathBuf>,
    pub sources: Vec<String>,
}

impl Cabal {
    #[inline]
    #[must_use]
    pub const fn new(
        cabal: PathBuf,
        ghc: PathBuf,
        ghc_version: PathBuf,
        sources: Vec<String>,
    ) -> Self {
        Self {
            cabal,
            ghc,
            ghc_version,
            index: None,
            sources,
        }
    }

    #[inline]
    #[must_use]
    pub fn with_index(self, index: Option<PathBuf>) -> Self {
        Self { index, ..self }
    }

    fn bindist(&self) -> Result<&Path, Error> {
        self.ghc
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| Error::new("ghc is not in a bindist"))
    }

    fn plan(
        &self,
        scratch: &Scratch,
        tree: &GhcTree,
        freeze: &Path,
    ) -> Result<(Value, Freeze), Error> {
        let built = scratch.set().join(BUILT);
        remove_dir(&built)?;
        self.run(scratch, tree, &["freeze"])?;
        self.run(scratch, tree, &["build", "--dry-run", "all"])?;
        let plan: Value = serde_json::from_slice(&read(&built.join("cache/plan.json"))?)
            .map_err(|error| Error::new(format!("plan.json: {error}")))?;
        let frozen = read(freeze)?;
        Ok((plan, Freeze::parse(&String::from_utf8_lossy(&frozen))?))
    }

    fn run(&self, scratch: &Scratch, tree: &GhcTree, args: &[&str]) -> Result<(), Error> {
        let bin = tree.bin();
        let tool = |name: &str| bin.join(host_filename(name));
        let mut command = scratch.command(&self.cabal);
        let _configured = command
            .env("PATH", &bin)
            .env("CABAL_DIR", cabal_dir(scratch))
            .arg(format!("--with-compiler={}", tool("ghc").display()))
            .arg(format!("--with-hc-pkg={}", tool("ghc-pkg").display()))
            .args(args);
        Scratch::run(&mut command, RESOLVER_TIMEOUT).map(drop)
    }
}

impl Resolver for Cabal {
    #[inline]
    fn members(&self, dir: &Path) -> Result<Vec<String>, Error> {
        members::cabal_files(dir)
    }

    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let set = scratch.set();
        let hub =
            dx_families::hub("cabal").ok_or_else(|| Error::new("cabal has no registry entry"))?;
        let project = String::from_utf8_lossy(&read(&set.join(&hub.manifest))?).into_owned();
        let http = HttpFetch::new();
        let (localized, fetched) = fetch_packages(
            &project,
            &scratch.tmp().with_file_name("packages"),
            old,
            &|url| http.bytes(url),
        )?;
        let bundled = bundles_zlib(&project);
        let solved = if bundled {
            format!("{localized}\npackage {ZLIB}\n  flags: +{BUNDLED_ZLIB}\n")
        } else {
            localized
        };
        dx_atomic_fs::write_scratch(&set.join(&hub.manifest), solved.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", hub.manifest)))?;
        let state_file = state_file()?;
        let freeze = set.join(state_file);
        let write = |contents: String| {
            dx_atomic_fs::write_scratch(&freeze, contents.as_bytes())
                .map_err(|error| Error::new(format!("{}: {error}", freeze.display())))
        };
        let Ghc { platforms, version } =
            locked_ghc(&String::from_utf8_lossy(&read(&self.ghc_version)?))
                .ok_or_else(|| Error::new("the file of --ghc-version is malformed"))?;
        let tree = GhcTree::new(
            self.bindist()?.to_path_buf(),
            &version,
            scratch.tmp().with_file_name("ghc"),
        )?;
        let mut state = index_state(&project);
        let base = match fs::read_to_string(&freeze) {
            Ok(frozen) => {
                state = state.or_else(|| index_state(&frozen));
                let locked: BTreeSet<&str> = old
                    .into_iter()
                    .flat_map(|lock| &lock.packages)
                    .map(|package| package.name.as_str())
                    .collect();
                pins_follow_ghc(&frozen, &boot_versions(&platforms), &locked, bundled)?
            }
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::new(format!("{state_file}: {error}"))),
        };
        if let Some(platform) = platforms.values().next() {
            tree.target(platform)?;
        }
        let at = state.map(|time| format!("--index-state={time}"));
        let mut update = vec!["update"];
        update.extend(at.as_deref());
        if let Some(shared) = &self.index {
            index::reuse(shared, &cabal_dir(scratch));
        }
        self.run(scratch, &tree, &update)?;
        if let Some(shared) = &self.index {
            index::keep(shared, &cabal_dir(scratch));
        }
        let mut plans = BTreeMap::new();
        let mut merged = Freeze::default();
        let mut unsolved = Vec::new();
        for (cell, platform) in &platforms {
            tree.target(platform)?;
            let start = format!("{base}\n{}", merged.pins());
            if !start.trim().is_empty() {
                write(start)?;
            }
            match self.plan(scratch, &tree, &freeze) {
                Ok((mut plan, frozen)) => {
                    remote_tarballs(&mut plan, &fetched);
                    drop(plans.insert(cell.clone(), plan));
                    merged.merge(frozen);
                }
                Err(error) if error.to_string().contains(NO_PLAN) => unsolved.push((cell, error)),
                Err(error) => return Err(error),
            }
        }
        if plans.is_empty()
            && let Some((_, error)) = unsolved.pop()
        {
            return Err(error);
        }
        for (cell, error) in unsolved {
            drop(writeln!(
                io::stderr(),
                "haskell_lock: the lock leaves {cell} out, which has no plan with the versions of the other platforms: {error}"
            ));
        }
        remove_dir(&set.join(BUILT))?;
        write(merged.text())?;
        let index = index::tar(&cabal_dir(scratch));
        let file = File::open(&index)
            .map_err(|error| Error::new(format!("{}: {error}", index.display())))?;
        let found = revisions(file, &plans.values().flat_map(hackage_pairs).collect())?;
        Ok(Resolution {
            packages: packages(
                &plans,
                &platforms.keys().map(String::as_str).collect(),
                &found,
                &fetched,
            )?,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        self.sources.clone()
    }

    #[inline]
    fn toolchain_inputs(&self) -> Vec<PathBuf> {
        vec![self.ghc_version.clone()]
    }

    #[inline]
    fn upgrade(&self, scratch: &Scratch, upgrade: &Upgrade<'_>) -> Result<(), Error> {
        let name = state_file()?;
        let path = scratch.set().join(name);
        let failed = |error: io::Error| Error::new(format!("{name}: {error}"));
        let frozen = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(failed(error)),
        };
        let kept = freeze::without(&frozen, upgrade)?;
        dx_atomic_fs::write_scratch(&path, kept.as_bytes()).map_err(failed)
    }
}

fn state_file() -> Result<&'static str, Error> {
    dx_families::hub("cabal")
        .and_then(|hub| hub.state.as_deref())
        .ok_or_else(|| Error::new("the cabal hub names no state file"))
}

fn remove_dir(path: &Path) -> Result<(), Error> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::new(format!("{}: {error}", path.display())))
        }
        _ => Ok(()),
    }
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

#[inline]
#[must_use]
pub fn bundles_zlib(project: &str) -> bool {
    !project.lines().any(|line| {
        line.split("--")
            .next()
            .is_some_and(|code| code.contains(BUNDLED_ZLIB))
    })
}

#[inline]
#[must_use]
pub fn index_state(text: &str) -> Option<String> {
    let mut open = false;
    text.lines()
        .filter(|line| !line.trim_start().starts_with("--"))
        .filter_map(|line| {
            let named = line
                .strip_prefix("index-state")
                .and_then(|rest| rest.trim_start().strip_prefix(':'));
            open = named.is_some() || (open && line.starts_with(char::is_whitespace));
            open.then(|| named.unwrap_or(line))
        })
        .flat_map(|value| value.split(|ch: char| ch.is_whitespace() || ch == ','))
        .find(|word| word.starts_with(|ch: char| ch.is_ascii_digit() || ch == '@'))
        .map(str::to_owned)
}

#[inline]
pub fn revisions<R>(index: R, wanted: &BTreeSet<(String, String)>) -> Result<Revisions, Error>
where
    R: Read,
{
    let fail = |error: io::Error| Error::new(format!("01-index.tar: {error}"));
    let paths: BTreeMap<String, &(String, String)> = wanted
        .iter()
        .map(|pair| (format!("{0}/{1}/{0}.cabal", pair.0, pair.1), pair))
        .collect();
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    let mut found = Revisions::new();
    let limits = Limits {
        max_entries: 1 << 24i32,
        max_entry_bytes: 8 << 20i32,
        max_total_bytes: 1 << 30i32,
    };
    dx_archive::visit_tar(index, limits, |path, _, body| {
        let Some(pair) = paths.get(path) else {
            return Ok(());
        };
        let mut bytes = Vec::new();
        let _read = body.read_to_end(&mut bytes)?;
        let ordinal = seen.entry(path.to_owned()).or_insert(0);
        let _first = found
            .entry((
                pair.0.clone(),
                pair.1.clone(),
                dx_digest::sha256_hex(&bytes),
            ))
            .or_insert_with(|| Revision {
                cabal: String::from_utf8_lossy(&bytes).into_owned(),
                number: *ordinal,
            });
        *ordinal = ordinal.saturating_add(1);
        Ok(())
    })
    .map_err(fail)?;
    Ok(found)
}

fn is_url(token: &str) -> bool {
    token.starts_with("https://")
}

const fn is_separator(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | ',' | '\r' | '\n')
}

fn map_packages<F>(project: &str, mut each: F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::with_capacity(project.len());
    let mut field = false;
    for line in project.split_inclusive('\n') {
        if line.trim_start().starts_with("--") {
            out.push_str(line);
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            field = line.starts_with("packages:");
        }
        if !field {
            out.push_str(line);
            continue;
        }
        let values = line.strip_prefix("packages:").map_or(line, |rest| {
            out.push_str("packages:");
            rest
        });
        let mut rest = values;
        while !rest.is_empty() {
            let end = rest.find(is_separator).unwrap_or(rest.len());
            let (token, tail) = rest.split_at(if end == 0 { 1 } else { end });
            if end == 0 {
                out.push_str(token);
            } else {
                out.push_str(&each(token).unwrap_or_else(|| token.to_owned()));
            }
            rest = tail;
        }
    }
    out
}

#[inline]
#[must_use]
pub fn remote_packages(project: &str) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for package in project_packages(project) {
        if is_url(package) && !urls.iter().any(|url| url == package) {
            urls.push(package.to_owned());
        }
    }
    urls
}

fn unpack(bytes: &[u8], dir: &Path) -> Result<PathBuf, Error> {
    let fail = |error: io::Error| Error::new(format!("{}: {error}", dir.display()));
    drop(dx_archive::extract_bytes(bytes, Format::TarGz, dir, Limits::default()).map_err(fail)?);
    let mut tops = Vec::new();
    for entry in fs::read_dir(dir).map_err(fail)? {
        tops.push(entry.map_err(fail)?.path());
    }
    match tops.as_slice() {
        [top] if top.is_dir() => Ok(top.clone()),
        _ => Err(Error::new(format!(
            "{}: the tarball does not hold one top directory",
            dir.display()
        ))),
    }
}

type Described = (BTreeSet<String>, BTreeMap<String, bool>);

fn described(name: &str, cabal: &str) -> Result<Described, Error> {
    let fail = |error| Error::new(format!("{name}: {error}"));
    Ok((
        exposed_modules(cabal).map_err(fail)?,
        flag_defaults(cabal).map_err(fail)?,
    ))
}

fn describe_tarball(dir: &Path) -> Result<Described, Error> {
    let fail = |error: io::Error| Error::new(format!("{}: {error}", dir.display()));
    let mut found = Described::default();
    for entry in fs::read_dir(dir).map_err(fail)? {
        let path = entry.map_err(fail)?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "cabal")
        {
            let text = read(&path)?;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let (mut modules, mut flags) = described(&name, &String::from_utf8_lossy(&text))?;
            found.0.append(&mut modules);
            found.1.append(&mut flags);
        }
    }
    Ok(found)
}

#[inline]
pub fn fetch_packages(
    project: &str,
    dir: &Path,
    old: Option<&Lock>,
    download: &dyn Fn(&str) -> Result<Vec<u8>, Error>,
) -> Result<(String, Fetched), Error> {
    if let Some(url) = project_packages(project)
        .into_iter()
        .find(|package| package.starts_with("http://"))
    {
        return Err(Error::new(format!("{url}: packages must be https URLs")));
    }
    let mut fetched = Fetched::new();
    for (index, url) in remote_packages(project).into_iter().enumerate() {
        let bytes = download(&url).map_err(|error| Error::new(format!("{url}: {error}")))?;
        let sha256 = dx_digest::sha256_hex(&bytes);
        let locked = old
            .into_iter()
            .flat_map(|lock| &lock.packages)
            .flat_map(|package| &package.archives)
            .find(|archive| archive.urls.contains(&url));
        if let Some(archive) = locked.filter(|archive| archive.sha256 != sha256) {
            return Err(Error::new(format!(
                "{url} has the sha256 {sha256}, the lock has {}",
                archive.sha256
            )));
        }
        let path = unpack(&bytes, &dir.join(index.to_string()))
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        let (modules, flags) =
            describe_tarball(&path).map_err(|error| Error::new(format!("{url}: {error}")))?;
        drop(fetched.insert(
            url,
            Tarball {
                flags,
                modules,
                path,
                sha256,
            },
        ));
    }
    let localized = map_packages(project, |token| {
        fetched
            .get(token)
            .map(|tarball| tarball.path.to_string_lossy().into_owned())
    });
    Ok((localized, fetched))
}

fn same_directory(plan: &str, fetched: &Path) -> bool {
    let tail: PathBuf = fetched
        .components()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Path::new(plan.trim_end_matches(['/', '\\'])).ends_with(tail)
}

#[inline]
pub fn remote_tarballs(plan: &mut Value, fetched: &Fetched) {
    let Some(entries) = plan.get_mut("install-plan").and_then(Value::as_array_mut) else {
        return;
    };
    for entry in entries {
        if entry.pointer("/pkg-src/type").and_then(Value::as_str) != Some("local") {
            continue;
        }
        let path = entry
            .pointer("/pkg-src/path")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some((url, tarball)) = fetched
            .iter()
            .find(|&(_, tarball)| same_directory(path, &tarball.path))
        else {
            continue;
        };
        if let Some(object) = entry.as_object_mut() {
            drop(object.insert(
                "pkg-src".to_owned(),
                json!({"type": "remote-tar", "uri": url}),
            ));
            drop(object.insert("pkg-src-sha256".to_owned(), json!(tarball.sha256)));
        }
    }
}

#[inline]
pub fn pins_follow_ghc(
    text: &str,
    installed: &BTreeMap<String, String>,
    locked: &BTreeSet<&str>,
    bundled: bool,
) -> Result<String, Error> {
    let mut found = freeze::read(text)?;
    if bundled {
        found
            .constraints
            .retain(|constraint| constraint.scope == freeze::ANY || constraint.name != ZLIB);
    }
    for constraint in &mut found.constraints {
        if constraint.scope == freeze::ANY
            && !constraint.versions().is_empty()
            && !locked.contains(constraint.name.as_str())
            && let Some(version) = installed.get(&constraint.name)
        {
            constraint.value = format!("=={version}");
        }
    }
    let items = found
        .constraints
        .iter()
        .map(|item| format!("{}{} {}", item.scope, item.name, item.value));
    Ok(format!(
        "{}{}{}",
        found.before,
        freeze::constraints(items),
        found.after
    ))
}

fn text<'entry>(entry: &'entry Value, key: &str) -> &'entry str {
    entry.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn component(entry: &Value) -> &str {
    entry
        .get("component-name")
        .and_then(Value::as_str)
        .unwrap_or("lib")
}

fn parts(entry: &Value) -> Vec<(&str, &Value)> {
    entry
        .get("components")
        .and_then(Value::as_object)
        .map_or_else(
            || vec![(component(entry), entry)],
            |parts| {
                parts
                    .iter()
                    .map(|(part, needs)| (part.as_str(), needs))
                    .collect()
            },
        )
}

fn source(entry: &Value) -> &str {
    match entry.pointer("/pkg-src/type").and_then(Value::as_str) {
        Some("repo-tar") => "hackage",
        Some("remote-tar") => "url",
        _ if text(entry, "type") == "configured" => "local",
        _ => "ghc",
    }
}

fn dependency(package: &str, component: &str) -> String {
    component.strip_prefix("lib:").map_or_else(
        || package.to_owned(),
        |library| format!("{package}:{library}"),
    )
}

fn merge_plan(
    merged: &mut BTreeMap<(String, String), Entry>,
    cell: &str,
    plan: &Value,
) -> Result<(), Error> {
    let entries = plan
        .get("install-plan")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new("plan.json has no install-plan"))?;
    let names: BTreeMap<&str, (&str, &str)> = entries
        .iter()
        .map(|entry| {
            (
                text(entry, "id"),
                (text(entry, "pkg-name"), component(entry)),
            )
        })
        .collect();
    let fetched = || {
        entries
            .iter()
            .filter(|entry| matches!(source(entry), "hackage" | "url"))
    };
    let locked: BTreeSet<&str> = fetched().map(|entry| text(entry, "pkg-name")).collect();
    for entry in fetched() {
        let name = text(entry, "pkg-name");
        let package_key = (name.to_owned(), text(entry, "pkg-version").to_owned());
        let package = merged.entry(package_key).or_default();
        let _planned = package.cells.insert(cell.to_owned());
        source(entry).clone_into(&mut package.source);
        text(entry, "pkg-src-sha256").clone_into(&mut package.sdist);
        text(entry, "pkg-cabal-sha256").clone_into(&mut package.cabal);
        entry
            .pointer("/pkg-src/uri")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .clone_into(&mut package.url);
        for (flag, value) in entry
            .get("flags")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let _cell = package
                .flags
                .entry((flag.to_lowercase(), value.as_bool() == Some(true)))
                .or_default()
                .insert(cell.to_owned());
        }
        for (own, needs) in parts(entry) {
            let setup = own == "setup";
            if !(setup || own == "lib" || own.starts_with("lib:") || own.starts_with("exe:")) {
                continue;
            }
            if !setup {
                let _component = package.components.insert(own.to_owned());
            }
            let ids = |field: &str| {
                needs
                    .get(field)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter_map(|id| names.get(id).copied())
                    .filter(|&(other, _)| other != name)
                    .collect::<Vec<_>>()
            };
            for (other, part) in ids("depends") {
                if locked.contains(other) {
                    let _dep = package.locked_deps.insert(other.to_owned());
                }
                let deps = if setup {
                    &mut package.setup_deps
                } else {
                    &mut package.deps
                };
                let _cell = deps
                    .entry(dependency(other, part))
                    .or_default()
                    .insert(cell.to_owned());
            }
            for (other, part) in ids("exe-depends") {
                if let Some(exe) = part.strip_prefix("exe:") {
                    let _cell = package
                        .tools
                        .entry(format!("{other}:{exe}"))
                        .or_default()
                        .insert(cell.to_owned());
                }
            }
        }
    }
    Ok(())
}

fn split_cells(found: &ByCell, planned: &BTreeSet<String>) -> (Vec<String>, ByCell) {
    let mut shared = Vec::new();
    let mut rest = ByCell::new();
    for (name, cells) in found {
        if cells == planned {
            shared.push(name.clone());
            continue;
        }
        for cell in cells {
            let _name = rest.entry(cell.clone()).or_default().insert(name.clone());
        }
    }
    (shared, rest)
}

fn lock_package(
    (name, version): (String, String),
    entry: Entry,
    cells: &BTreeSet<&str>,
    revisions: &Revisions,
    fetched: &Fetched,
) -> Result<Package, Error> {
    let id = format!("{name}-{version}");
    let mut extra = BTreeMap::new();
    let (url, (provided, defaults)) = if entry.source == "hackage" {
        let revision = revisions
            .get(&(name.clone(), version.clone(), entry.cabal.clone()))
            .ok_or_else(|| Error::new(format!("no index entry matches the .cabal of {id}")))?;
        drop(extra.insert(
            "cabal_revision".to_owned(),
            json!({"number": revision.number, "sha256": entry.cabal}),
        ));
        (
            format!("{HACKAGE}/package/{id}/{id}.tar.gz"),
            described(&format!("{id}.cabal"), &revision.cabal)?,
        )
    } else {
        let found = fetched
            .get(&entry.url)
            .map(|tarball| (tarball.modules.clone(), tarball.flags.clone()))
            .unwrap_or_default();
        (entry.url, found)
    };
    let flags: ByCell = entry
        .flags
        .into_iter()
        .filter(|((flag, value), _)| defaults.get(flag) != Some(value))
        .map(|((flag, value), planned)| (if value { flag } else { format!("-{flag}") }, planned))
        .collect();
    let has_library = entry.components.contains("lib");
    drop(extra.insert("cabal_components".to_owned(), json!(entry.components)));
    if entry.cells.len() < cells.len() {
        drop(extra.insert("cabal_platforms".to_owned(), json!(entry.cells)));
    }
    for (found, all, some) in [
        (&entry.deps, "cabal_deps", "cabal_platform_deps"),
        (
            &entry.setup_deps,
            "cabal_setup_deps",
            "cabal_platform_setup_deps",
        ),
        (&entry.tools, "cabal_tools", "cabal_platform_tools"),
        (&flags, "cabal_flags", "cabal_platform_flags"),
    ] {
        let (shared, rest) = split_cells(found, &entry.cells);
        if !shared.is_empty() {
            drop(extra.insert(all.to_owned(), json!(shared)));
        }
        if !rest.is_empty() {
            drop(extra.insert(some.to_owned(), json!(rest)));
        }
    }
    Ok(Package {
        archives: vec![Archive {
            sha256: entry.sdist,
            strip_prefix: id,
            urls: vec![url],
            ..Archive::default()
        }],
        deps: entry.locked_deps.into_iter().collect(),
        extra,
        name,
        provides: if has_library {
            provided.into_iter().collect()
        } else {
            Vec::new()
        },
        version,
        ..Package::default()
    })
}

#[inline]
pub fn packages(
    plans: &BTreeMap<String, Value>,
    cells: &BTreeSet<&str>,
    revisions: &Revisions,
    fetched: &Fetched,
) -> Result<Vec<Package>, Error> {
    let mut merged = BTreeMap::new();
    for (cell, plan) in plans {
        merge_plan(&mut merged, cell, plan)?;
    }
    merged
        .into_iter()
        .map(|(key, entry)| lock_package(key, entry, cells, revisions, fetched))
        .collect()
}

fn cabal_dir(scratch: &Scratch) -> PathBuf {
    scratch.tmp().with_file_name("cabal")
}

fn hackage_pairs(plan: &Value) -> BTreeSet<(String, String)> {
    plan.get("install-plan")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|entry| source(entry) == "hackage")
        .map(|entry| {
            (
                text(entry, "pkg-name").to_owned(),
                text(entry, "pkg-version").to_owned(),
            )
        })
        .collect()
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools(
        "haskell_lock",
        ["--cabal", "--ghc", "--ghc-version"],
        args,
        |[cabal, ghc, ghc_version], rest| {
            dx_lock::run_hub("cabal", Spec::from, rest, |hub, _, _| {
                Box::new(
                    Cabal::new(cabal, ghc, ghc_version, hub.sources.clone())
                        .with_index(shared_index(&|name| env::var_os(name))),
                )
            })
        },
    )
}
