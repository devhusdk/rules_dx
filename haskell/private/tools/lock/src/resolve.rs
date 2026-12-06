//! Locks the Haskell cabal and stack projects of a set.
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

use alloc::collections::{BTreeMap, BTreeSet};
use std::env::consts::EXE_SUFFIX;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write as _};
use std::path::{Path, PathBuf};

use dx_archive::{Format, Limits};

use dx_lock::{
    Archive, Download as _, Error, HttpFetch, Lock, Package, RESOLVER_TIMEOUT, Resolution,
    Resolver, Scratch, Spec,
};
use serde_json::{Value, json};

/// The Hackage origin that revisions and tarballs come from.
pub const HACKAGE: &str = "https://hackage.haskell.org";

/// The Stack lock file that pins snapshots and extra-deps.
pub const STACK_LOCK: &str = "stack.yaml.lock";

/// Cabal revision numbers keyed by package, version and `.cabal` sha256.
pub type Revisions = BTreeMap<(String, String, String), u64>;

/// Downloaded remote packages keyed by URL.
pub type Fetched = BTreeMap<String, Tarball>;

/// An unpacked remote package.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Tarball {
    /// The directory the tarball unpacked into.
    pub path: PathBuf,
    /// The sha256 of the tarball.
    pub sha256: String,
}

/// An extra-dep the Stack lock pins.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StackPackage {
    /// The sha256 of the `.cabal` file, when pinned.
    pub cabal_sha256: Option<String>,
    /// The package name.
    pub name: String,
    /// The package version.
    pub version: String,
}

/// The parsed Stack lock file.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StackLock {
    /// The extra-deps with their pins.
    pub packages: Vec<StackPackage>,
    /// The snapshot URLs with their sha256 pins.
    pub snapshots: Vec<(String, String)>,
}

#[derive(Default)]
struct Entry {
    cabal: String,
    components: BTreeSet<String>,
    deps: BTreeSet<String>,
    sdist: String,
    source: String,
    tools: BTreeSet<String>,
    url: String,
}

/// The cabal and ghc binaries that resolve a project.
#[derive(Debug)]
#[non_exhaustive]
pub struct Cabal {
    /// The cabal binary.
    pub cabal: PathBuf,
    /// The ghc binary.
    pub ghc: PathBuf,
}

impl StackPackage {
    /// An extra-dep of `name` at `version` with an optional `.cabal` pin.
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
    /// A lock of `snapshots` and `packages`.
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
    /// The cabal binary and ghc at the given paths.
    #[inline]
    #[must_use]
    pub const fn new(cabal: PathBuf, ghc: PathBuf) -> Self {
        Self { cabal, ghc }
    }

    fn run(&self, scratch: &Scratch, args: &[&str]) -> Result<(), Error> {
        let bin = self
            .ghc
            .parent()
            .ok_or_else(|| Error::new("ghc has no directory"))?;
        let pkg = bin.join(format!("ghc-pkg{EXE_SUFFIX}"));
        let mut command = scratch.command(&self.cabal);
        let _configured = command
            .env("PATH", bin)
            .env("CABAL_DIR", cabal_dir(scratch))
            .arg(format!("--with-compiler={}", self.ghc.display()))
            .arg(format!("--with-hc-pkg={}", pkg.display()))
            .args(args);
        Scratch::run(&mut command, RESOLVER_TIMEOUT).map(drop)
    }

    /// The lock spec of the cabal hub.
    #[inline]
    #[must_use]
    pub fn spec(hub: &dx_families::Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }
}

impl Resolver for Cabal {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let set = scratch.set();
        let read = |path: PathBuf| {
            fs::read(&path).map_err(|error| Error::new(format!("{}: {error}", path.display())))
        };
        let hub =
            dx_families::hub("cabal").ok_or_else(|| Error::new("cabal has no registry entry"))?;
        let project = String::from_utf8_lossy(&read(set.join(&hub.manifest))?).into_owned();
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
        self.run(scratch, &["update", &format!("--index-state={state}")])?;
        if let Some(locked) = stack.as_ref() {
            write(freeze_text(
                &stack_pins(locked, &|url| http.bytes(url))?,
                None,
            ))?;
        } else {
            self.run(scratch, &["freeze"])?;
        }
        self.run(scratch, &["build", "--dry-run", "all"])?;
        let mut plan: Value =
            serde_json::from_slice(&read(set.join("dist-newstyle/cache/plan.json"))?)
                .map_err(|error| Error::new(format!("plan.json: {error}")))?;
        if let Some(locked) = stack.as_ref() {
            check_stack_pins(&plan, locked)?;
            write(freeze_text(&plan_pins(&plan), Some(&state)))?;
        }
        remote_tarballs(&mut plan, &fetched);
        let index = cabal_dir(scratch).join("packages/hackage.haskell.org/01-index.tar");
        let file = File::open(&index)
            .map_err(|error| Error::new(format!("{}: {error}", index.display())))?;
        let found = revisions(file, &hackage_pairs(&plan))?;
        fs::remove_dir_all(set.join("dist-newstyle"))
            .map_err(|error| Error::new(format!("dist-newstyle: {error}")))?;
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: packages(&plan, &found)?,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        vec!["*.cabal".to_owned(), STACK_LOCK.to_owned()]
    }
}

/// The `index-state` the project pins.
///
/// # Errors
/// Fails when the project pins none.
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

/// The revision number of every wanted `.cabal` file in the Hackage index.
///
/// # Errors
/// Fails when the archive cannot be read.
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
        body.read_to_end(&mut bytes)?;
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

/// The `https://` URLs the `packages:` field names, once each.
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

/// Downloads the remote packages and rewrites the project to the local copies.
///
/// # Errors
/// Fails when the `packages:` field names an `http://` URL, a download fails, a tarball does not match the sha256 that `old` locks for its URL, or a file cannot be written.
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

/// Rewrites local plan entries that came from a downloaded tarball back to its URL.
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

/// Parses the Stack lock file `text`.
///
/// # Errors
/// Fails when a snapshot entry has no https URL, a pin is not a sha256, or the file names no snapshot.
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
        if !dx_lock::is_sha256(pin) {
            return Err(Error::new(format!(
                "{STACK_LOCK}: {snapshot} has the pin {pin:?}, not a sha256"
            )));
        }
    }
    for package in &lock.packages {
        if let Some(pin) = package
            .cabal_sha256
            .as_ref()
            .filter(|pin| !dx_lock::is_sha256(pin))
        {
            return Err(Error::new(format!(
                "{STACK_LOCK}: {}-{} has the pin {pin:?}, not a sha256",
                package.name, package.version
            )));
        }
    }
    Ok(lock)
}

/// The package versions the snapshots and extra-deps pin.
///
/// # Errors
/// Fails when a download fails or a snapshot does not match its sha256.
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

/// The cabal freeze file that pins `pins` and the index state.
#[inline]
#[must_use]
pub fn freeze_text(pins: &BTreeMap<String, String>, state: Option<&str>) -> String {
    let body = pins
        .iter()
        .map(|(name, version)| format!("any.{name} =={version}"))
        .collect::<Vec<_>>()
        .join(",\n             ");
    let mut out = format!("constraints: {body}\n");
    if let Some(index) = state {
        out.push_str("index-state: hackage.haskell.org ");
        out.push_str(index);
        out.push('\n');
    }
    out
}

/// The package versions a cabal plan resolves to, without local packages.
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

/// Checks the plan against the extra-dep pins of the Stack lock.
///
/// # Errors
/// Fails when the plan resolves an extra-dep to a `.cabal` file of another sha256.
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

/// Merges the plan entries of each package into one [`Entry`].
fn merge_entries(
    entries: &[Value],
    names: &BTreeMap<&str, (&str, &str)>,
) -> BTreeMap<(String, String), Entry> {
    let mut merged: BTreeMap<(String, String), Entry> = BTreeMap::new();
    for entry in entries {
        let name = text(entry, "pkg-name");
        let package_key = (name.to_owned(), text(entry, "pkg-version").to_owned());
        let package = merged.entry(package_key).or_default();
        source(entry).clone_into(&mut package.source);
        match package.source.as_str() {
            "url" => {
                text(entry, "pkg-src-sha256").clone_into(&mut package.sdist);
                entry
                    .pointer("/pkg-src/uri")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .clone_into(&mut package.url);
            }
            "hackage" => {
                text(entry, "pkg-src-sha256").clone_into(&mut package.sdist);
                text(entry, "pkg-cabal-sha256").clone_into(&mut package.cabal);
            }
            _ => {}
        }
        let own = component(entry);
        if !(own == "lib" || own.starts_with("lib:") || own.starts_with("exe:")) {
            continue;
        }
        package.components.insert(own.to_owned());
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
            package.deps.insert(dependency(other, part));
        }
        for (other, part) in ids("exe-depends") {
            if let Some(exe) = part.strip_prefix("exe:") {
                package.tools.insert(format!("{other}:{exe}"));
            }
        }
    }
    merged
}

/// Builds the lock package of a merged entry, or `None` for packages that are not locked.
fn lock_package(
    (name, version): (String, String),
    entry: Entry,
    revisions: &Revisions,
    locked: &BTreeSet<&str>,
) -> Result<Option<Package>, Error> {
    let id = format!("{name}-{version}");
    let (url, extra_revision) = match entry.source.as_str() {
        "hackage" => {
            let revision = revisions
                .get(&(name.clone(), version.clone(), entry.cabal.clone()))
                .ok_or_else(|| Error::new(format!("no index entry matches the .cabal of {id}")))?;
            (
                format!("{HACKAGE}/package/{id}/{id}.tar.gz"),
                Some(json!({"number": revision, "sha256": entry.cabal})),
            )
        }
        "url" => (entry.url.clone(), None),
        _ => return Ok(None),
    };
    let mut extra = BTreeMap::new();
    let deps: BTreeSet<String> = entry
        .deps
        .iter()
        .map(|dep| {
            dep.split_once(':')
                .map_or(dep.as_str(), |(package, _)| package)
        })
        .filter(|package| locked.contains(package))
        .map(str::to_owned)
        .collect();
    if !entry.deps.is_empty() {
        drop(extra.insert(
            "cabal_deps".to_owned(),
            json!(entry.deps.iter().collect::<Vec<_>>()),
        ));
    }
    drop(extra.insert(
        "cabal_components".to_owned(),
        json!(entry.components.iter().collect::<Vec<_>>()),
    ));
    if !entry.tools.is_empty() {
        drop(extra.insert(
            "cabal_tools".to_owned(),
            json!(entry.tools.iter().collect::<Vec<_>>()),
        ));
    }
    if let Some(revision) = extra_revision {
        drop(extra.insert("cabal_revision".to_owned(), revision));
    }
    Ok(Some(Package {
        archives: vec![Archive {
            sha256: entry.sdist,
            strip_prefix: id,
            urls: vec![url],
            ..Archive::default()
        }],
        deps: deps.into_iter().collect(),
        extra,
        name,
        version,
        ..Package::default()
    }))
}

/// The lock packages of a cabal plan.
///
/// # Errors
/// Fails when the plan is malformed or a Hackage package has no revision in `revisions`.
#[inline]
pub fn packages(plan: &Value, revisions: &Revisions) -> Result<Vec<Package>, Error> {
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
    let locked: BTreeSet<&str> = entries
        .iter()
        .filter(|entry| matches!(source(entry), "hackage" | "url"))
        .map(|entry| text(entry, "pkg-name"))
        .collect();
    let mut out = Vec::new();
    for (key, entry) in merge_entries(entries, &names) {
        out.extend(lock_package(key, entry, revisions, &locked)?);
    }
    Ok(out)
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

/// Runs the `haskell_lock` subcommand with `args` and returns its exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let (paths, rest) = match dx_lock::tool_paths(args, &["--cabal", "--ghc"]) {
        Ok(split) => split,
        Err(error) => {
            drop(writeln!(io::stderr(), "haskell_lock: {error}"));
            return 2i32;
        }
    };
    let mut found = paths.into_iter();
    let (Some(cabal), Some(ghc)) = (found.next(), found.next()) else {
        return 2i32;
    };
    let Some(hub) = dx_families::hub("cabal") else {
        return dx_lock::missing_hub("cabal");
    };
    dx_lock::run_process(&Cabal::spec(hub), &Cabal::new(cabal, ghc), &rest)
}
