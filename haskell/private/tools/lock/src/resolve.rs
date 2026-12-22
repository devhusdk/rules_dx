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

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write as _};
use std::path::{Path, PathBuf};

use dx_archive::{Format, Limits};

use dx_lock::{
    Archive, Download as _, Error, HttpFetch, Lock, Package, RESOLVER_TIMEOUT, Resolution,
    Resolver, Scratch, Spec,
};
use dx_path::host::host_filename;
pub use freeze::Freeze;
pub use ghc::{
    BootPackage, Ghc, GhcTree, Platform, boot_versions, locked_ghc, package_confs, target_settings,
};
use serde_json::{Value, json};

pub const HACKAGE: &str = "https://hackage.haskell.org";

pub const STACK_LOCK: &str = "stack.yaml.lock";

const BUILT: &str = "dist-newstyle";

const NO_PLAN: &str = "[Cabal-7107]";

pub type Revisions = BTreeMap<(String, String, String), u64>;

pub type Fetched = BTreeMap<String, Tarball>;

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Tarball {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StackPackage {
    pub cabal_sha256: Option<String>,
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StackLock {
    pub packages: Vec<StackPackage>,
    pub snapshots: Vec<(String, String)>,
}

type ByCell = BTreeMap<String, BTreeSet<String>>;

#[derive(Default)]
struct Entry {
    cabal: String,
    cells: BTreeSet<String>,
    components: BTreeSet<String>,
    deps: ByCell,
    locked_deps: BTreeSet<String>,
    sdist: String,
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
    pub sources: Vec<String>,
}

impl StackPackage {
    #[inline]
    #[must_use]
    pub const fn new(name: String, version: String, cabal_sha256: Option<String>) -> Self {
        Self {
            cabal_sha256,
            name,
            version,
        }
    }
}

impl StackLock {
    #[inline]
    #[must_use]
    pub const fn new(snapshots: Vec<(String, String)>, packages: Vec<StackPackage>) -> Self {
        Self {
            packages,
            snapshots,
        }
    }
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
            sources,
        }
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
        stack: Option<(&StackLock, &str)>,
    ) -> Result<(Value, Freeze), Error> {
        let built = scratch.set().join(BUILT);
        remove_dir(&built)?;
        if stack.is_none() {
            self.run(scratch, tree, &["freeze"])?;
        }
        self.run(scratch, tree, &["build", "--dry-run", "all"])?;
        let plan: Value = serde_json::from_slice(&read(&built.join("cache/plan.json"))?)
            .map_err(|error| Error::new(format!("plan.json: {error}")))?;
        let frozen = if let Some((locked, state)) = stack {
            check_stack_pins(&plan, locked)?;
            freeze_text(&plan_pins(&plan), Some(state))
        } else {
            String::from_utf8_lossy(&read(freeze)?).into_owned()
        };
        Ok((plan, Freeze::parse(&frozen)))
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
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let set = scratch.set();
        let hub =
            dx_families::hub("cabal").ok_or_else(|| Error::new("cabal has no registry entry"))?;
        let project = String::from_utf8_lossy(&read(&set.join(&hub.manifest))?).into_owned();
        let state = index_state(&project)?;
        let http = HttpFetch::new();
        let (localized, fetched) = fetch_packages(
            &project,
            &scratch.tmp().with_file_name("packages"),
            old,
            &|url| http.bytes(url),
        )?;
        fs::write(set.join(&hub.manifest), localized)
            .map_err(|error| Error::new(format!("{}: {error}", hub.manifest)))?;
        let stack = match fs::read(set.join(STACK_LOCK)) {
            Ok(bytes) => Some(stack_lock(&String::from_utf8_lossy(&bytes))?),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(Error::new(format!("{STACK_LOCK}: {error}"))),
        };
        let state_file = hub
            .state
            .as_deref()
            .ok_or_else(|| Error::new("the hub names no state file"))?;
        let freeze = set.join(state_file);
        let write = |contents: String| {
            fs::write(&freeze, contents)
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
        let base = if let Some(locked) = stack.as_ref() {
            freeze_text(&stack_pins(locked, &|url| http.bytes(url))?, None)
        } else {
            match fs::read_to_string(&freeze) {
                Ok(frozen) => {
                    let locked: BTreeSet<&str> = old
                        .into_iter()
                        .flat_map(|lock| &lock.packages)
                        .map(|package| package.name.as_str())
                        .collect();
                    pins_follow_ghc(&frozen, &boot_versions(&platforms), &locked)
                }
                Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
                Err(error) => return Err(Error::new(format!("{state_file}: {error}"))),
            }
        };
        if let Some(platform) = platforms.values().next() {
            tree.target(platform)?;
        }
        self.run(
            scratch,
            &tree,
            &["update", &format!("--index-state={state}")],
        )?;
        let mut plans = BTreeMap::new();
        let mut merged = Freeze::default();
        let mut unsolved = Vec::new();
        for (cell, platform) in &platforms {
            tree.target(platform)?;
            let start = format!("{base}\n{}", merged.pins());
            if !start.trim().is_empty() {
                write(start)?;
            }
            match self.plan(
                scratch,
                &tree,
                &freeze,
                stack.as_ref().map(|locked| (locked, state.as_str())),
            ) {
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
        let index = cabal_dir(scratch).join("packages/hackage.haskell.org/01-index.tar");
        let file = File::open(&index)
            .map_err(|error| Error::new(format!("{}: {error}", index.display())))?;
        let found = revisions(file, &plans.values().flat_map(hackage_pairs).collect())?;
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: packages(
                &plans,
                &platforms.keys().map(String::as_str).collect(),
                &found,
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
pub fn index_state(project: &str) -> Result<String, Error> {
    project
        .lines()
        .filter_map(|line| line.trim().strip_prefix("index-state"))
        .filter_map(|rest| rest.trim_start().strip_prefix(':'))
        .find_map(|value| value.split_whitespace().next())
        .map(str::to_owned)
        .ok_or_else(|| Error::new("the project pins no index-state"))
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
            .or_insert(*ordinal);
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
    drop(map_packages(project, |token| {
        if is_url(token) && !urls.iter().any(|url| url == token) {
            urls.push(token.to_owned());
        }
        None
    }));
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

#[inline]
pub fn fetch_packages(
    project: &str,
    dir: &Path,
    old: Option<&Lock>,
    download: &dyn Fn(&str) -> Result<Vec<u8>, Error>,
) -> Result<(String, Fetched), Error> {
    let mut plain = None;
    drop(map_packages(project, |token| {
        if plain.is_none() && token.starts_with("http://") {
            plain = Some(token.to_owned());
        }
        None
    }));
    if let Some(url) = plain {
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
        drop(fetched.insert(url, Tarball { path, sha256 }));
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

fn stack_hackage(line: &str) -> Option<StackPackage> {
    let value = line
        .trim_start()
        .trim_start_matches('-')
        .trim_start()
        .strip_prefix("hackage:")?
        .trim();
    let (id, pin) = value.split_once('@').unwrap_or((value, ""));
    let (name, version) = id.rsplit_once('-')?;
    if name.is_empty() || !version.starts_with(|ch: char| ch.is_ascii_digit()) {
        return None;
    }
    let cabal_sha256 = pin
        .strip_prefix("sha256:")
        .map(|rest| rest.split(',').next().unwrap_or_default().to_owned());
    Some(StackPackage::new(
        name.to_owned(),
        version.to_owned(),
        cabal_sha256,
    ))
}

fn flush(url: &mut Option<String>, digest: &mut Option<String>, lock: &mut StackLock) {
    if let (Some(snapshot), Some(pin)) = (url.take(), digest.take()) {
        lock.snapshots.push((snapshot, pin));
    }
}

fn yaml_value<'line>(line: &'line str, key: &str) -> Option<&'line str> {
    line.trim_start()
        .trim_start_matches('-')
        .trim_start()
        .strip_prefix(key)?
        .strip_prefix(':')
        .map(str::trim)
}

#[inline]
pub fn stack_lock(text: &str) -> Result<StackLock, Error> {
    let mut lock = StackLock::default();
    let mut section = "";
    let mut completed = false;
    let mut url: Option<String> = None;
    let mut digest: Option<String> = None;
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with([' ', '\t', '-']) {
            flush(&mut url, &mut digest, &mut lock);
            section = line.split(':').next().unwrap_or_default();
            completed = false;
            continue;
        }
        let item = line.trim_start();
        if item.starts_with('-') && !line.starts_with([' ', '\t']) {
            flush(&mut url, &mut digest, &mut lock);
        }
        let key = item.trim_start_matches('-').trim_start();
        if key.starts_with("completed:") {
            completed = true;
        }
        if key.starts_with("original:") {
            completed = false;
        }
        if !completed {
            continue;
        }
        match section {
            "snapshots" => {
                if let Some(value) = yaml_value(line, "url") {
                    url = Some(value.to_owned());
                }
                if let Some(value) = yaml_value(line, "sha256") {
                    digest = Some(value.to_owned());
                }
            }
            "packages" => lock.packages.extend(stack_hackage(line)),
            _ => {}
        }
    }
    flush(&mut url, &mut digest, &mut lock);
    if lock.snapshots.is_empty() {
        return Err(Error::new(format!(
            "{STACK_LOCK} names no completed snapshot"
        )));
    }
    for entry in &lock.snapshots {
        let (snapshot, pin) = (&entry.0, &entry.1);
        if !is_url(snapshot) {
            return Err(Error::new(format!(
                "{STACK_LOCK}: {snapshot} is not an https URL"
            )));
        }
        if !dx_digest::is_sha256_hex(pin) {
            return Err(Error::new(format!(
                "{STACK_LOCK}: {snapshot} has the pin {pin:?}, not a sha256"
            )));
        }
    }
    for package in &lock.packages {
        if let Some(pin) = package
            .cabal_sha256
            .as_ref()
            .filter(|pin| !dx_digest::is_sha256_hex(pin))
        {
            return Err(Error::new(format!(
                "{STACK_LOCK}: {}-{} has the pin {pin:?}, not a sha256",
                package.name, package.version
            )));
        }
    }
    Ok(lock)
}

#[inline]
pub fn stack_pins(
    lock: &StackLock,
    download: &dyn Fn(&str) -> Result<Vec<u8>, Error>,
) -> Result<BTreeMap<String, String>, Error> {
    let mut pins = BTreeMap::new();
    for entry in &lock.snapshots {
        let (snapshot, pin) = (&entry.0, &entry.1);
        let bytes =
            download(snapshot).map_err(|error| Error::new(format!("{snapshot}: {error}")))?;
        let sha256 = dx_digest::sha256_hex(&bytes);
        if sha256 != *pin {
            return Err(Error::new(format!(
                "{snapshot} has the sha256 {sha256}, {STACK_LOCK} has {pin}"
            )));
        }
        for package in String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(stack_hackage)
        {
            drop(pins.insert(package.name, package.version));
        }
    }
    for package in &lock.packages {
        drop(pins.insert(package.name.clone(), package.version.clone()));
    }
    Ok(pins)
}

#[inline]
#[must_use]
pub fn pins_follow_ghc(
    freeze: &str,
    installed: &BTreeMap<String, String>,
    locked: &BTreeSet<&str>,
) -> String {
    freeze
        .split_inclusive('\n')
        .map(|line| {
            let pinned = line.split_once("any.").and_then(|(head, rest)| {
                let (name, tail) = rest.split_once(" ==")?;
                let version = installed.get(name).filter(|_| !locked.contains(name))?;
                let after = tail
                    .find([',', '\n'])
                    .map_or("", |end| tail.split_at(end).1);
                Some(format!("{head}any.{name} =={version}{after}"))
            });
            pinned.unwrap_or_else(|| line.to_owned())
        })
        .collect()
}

#[inline]
#[must_use]
pub fn freeze_text(pins: &BTreeMap<String, String>, state: Option<&str>) -> String {
    let mut out = freeze::constraints(
        pins.iter()
            .map(|(name, version)| format!("any.{name} =={version}")),
    );
    if let Some(index) = state {
        out.push_str("index-state: hackage.haskell.org ");
        out.push_str(index);
        out.push('\n');
    }
    out
}

#[inline]
#[must_use]
pub fn plan_pins(plan: &Value) -> BTreeMap<String, String> {
    plan.get("install-plan")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|entry| source(entry) != "local")
        .map(|entry| {
            (
                text(entry, "pkg-name").to_owned(),
                text(entry, "pkg-version").to_owned(),
            )
        })
        .collect()
}

#[inline]
pub fn check_stack_pins(plan: &Value, lock: &StackLock) -> Result<(), Error> {
    let entries = plan
        .get("install-plan")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|entry| source(entry) == "hackage");
    for entry in entries {
        let (name, version) = (text(entry, "pkg-name"), text(entry, "pkg-version"));
        let Some(pin) = lock
            .packages
            .iter()
            .filter(|package| package.name == name && package.version == version)
            .find_map(|package| package.cabal_sha256.as_deref())
        else {
            continue;
        };
        let cabal = text(entry, "pkg-cabal-sha256");
        if cabal != pin {
            return Err(Error::new(format!(
                "{name}-{version} has the .cabal sha256 {cabal}, {STACK_LOCK} has {pin}"
            )));
        }
    }
    Ok(())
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
        let own = component(entry);
        if !(own == "lib" || own.starts_with("lib:") || own.starts_with("exe:")) {
            continue;
        }
        let _component = package.components.insert(own.to_owned());
        let ids = |field: &str| {
            entry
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
            let _cell = package
                .deps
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
) -> Result<Package, Error> {
    let id = format!("{name}-{version}");
    let mut extra = BTreeMap::new();
    let url = if entry.source == "hackage" {
        let revision = revisions
            .get(&(name.clone(), version.clone(), entry.cabal.clone()))
            .ok_or_else(|| Error::new(format!("no index entry matches the .cabal of {id}")))?;
        drop(extra.insert(
            "cabal_revision".to_owned(),
            json!({"number": revision, "sha256": entry.cabal}),
        ));
        format!("{HACKAGE}/package/{id}/{id}.tar.gz")
    } else {
        entry.url
    };
    drop(extra.insert("cabal_components".to_owned(), json!(entry.components)));
    if entry.cells.len() < cells.len() {
        drop(extra.insert("cabal_platforms".to_owned(), json!(entry.cells)));
    }
    for (found, all, some) in [
        (&entry.deps, "cabal_deps", "cabal_platform_deps"),
        (&entry.tools, "cabal_tools", "cabal_platform_tools"),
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
        version,
        ..Package::default()
    })
}

#[inline]
pub fn packages(
    plans: &BTreeMap<String, Value>,
    cells: &BTreeSet<&str>,
    revisions: &Revisions,
) -> Result<Vec<Package>, Error> {
    let mut merged = BTreeMap::new();
    for (cell, plan) in plans {
        merge_plan(&mut merged, cell, plan)?;
    }
    merged
        .into_iter()
        .map(|(key, entry)| lock_package(key, entry, cells, revisions))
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
    let (paths, rest) = match dx_lock::tool_paths(args, &["--cabal", "--ghc", "--ghc-version"]) {
        Ok(split) => split,
        Err(error) => {
            drop(writeln!(io::stderr(), "haskell_lock: {error}"));
            return 2i32;
        }
    };
    let mut found = paths.into_iter();
    let (Some(cabal), Some(ghc), Some(ghc_version)) = (found.next(), found.next(), found.next())
    else {
        return 2i32;
    };
    let Some(hub) = dx_families::hub("cabal") else {
        return dx_lock::missing_hub("cabal");
    };
    dx_lock::run_process(
        &Spec::from(hub),
        &Cabal::new(cabal, ghc, ghc_version, hub.sources.clone()),
        &rest,
    )
}
