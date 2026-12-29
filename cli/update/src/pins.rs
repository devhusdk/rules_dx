mod published;
mod tags;
mod tools;
mod ubuntu;

use crate::discover::{Candidate, Fetch, Findings, LookupError, github, pypi, release_cmp, ruby};
use crate::policy;
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use core::cmp::Ordering;
use core::fmt;
use dx_atomic_fs::path_io::if_exists;
use dx_error::{DxError, Location};
use published::Published;
use serde_json::{Map, Value};
use std::fs;
use std::io;
use std::path::Component;
use std::path::Path;
use tags::Tags;

pub const SET: &str = "pins";

pub const GENERATED_BUILD: &str = "core/modules/BUILD.bazel";

pub const GENERATED_TARGET: &str = "//core/modules:update_all";

pub const QUALITY_FILE: &str = "core/quality/artifacts/pins.json";

pub const QUALITY_LOCK: &str = "core/quality/artifacts/tools.lock.json";

pub const QUALITY_LOCK_TARGET: &str = "//core/quality/artifacts:update";

const ARCHIVE_KEYS: [&str; 2] = ["archives", "tools"];

const GITHUB_DIGEST: &str = "GitHub digest";

const OWN_DOWNLOAD: &str = "own download compared with nothing";

const PUBLISHER_CHECKSUM: &str = "publisher checksum";

type Download<'run> = dyn Fn(&Urls<'_>, &str, &Urls<'_>) -> Result<String, DxError> + 'run;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DigestSources(BTreeMap<String, BTreeSet<String>>);

impl DigestSources {
    fn add(&mut self, source: &str, download: &str) {
        let _new = self
            .0
            .entry(source.to_owned())
            .or_default()
            .insert(download.to_owned());
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn note(&self) -> String {
        if self.is_empty() {
            String::new()
        } else {
            format!("; digest sources: {self}")
        }
    }
}

impl fmt::Display for DigestSources {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, (source, downloads)) in self.0.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            let names: Vec<&str> = downloads.iter().map(String::as_str).collect();
            write!(f, "{separator}{source}: {}", names.join(", "))?;
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct Listed {
    pub errors: Vec<DxError>,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rewritten {
    pub sources: DigestSources,
    pub text: String,
}

struct Urls<'pin> {
    all: Vec<&'pin str>,
    first: &'pin str,
}

impl<'pin> Urls<'pin> {
    fn followed_first(urls: Option<&'pin Value>, version: &str) -> Result<Self, DxError> {
        let mut all: Vec<&str> = urls
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        all.sort_by_key(|url| Tags::of_url(url, version).is_none());
        let first = *all
            .first()
            .ok_or_else(|| DxError::failure("an entry lists no url"))?;
        Ok(Self { all, first })
    }

    fn published(
        &self,
        version: &str,
        fetch: &dyn Fetch,
    ) -> Result<Option<(&'pin str, Published)>, DxError> {
        for &url in &self.all {
            if let Some(published) = published::sha256(url, version, fetch)? {
                return Ok(Some((url, published)));
            }
        }
        Ok(None)
    }
}

struct Newest {
    published: Option<String>,
    version: String,
}

#[inline]
pub fn has_file(workspace: &Path, path: &str) -> Result<bool, DxError> {
    let file = workspace.join(path);
    let found = if_exists(fs::symlink_metadata(&file)).and_then(|entry| {
        if entry.is_none() {
            return Ok(false);
        }
        if fs::metadata(&file)?.is_dir() {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        Ok(true)
    });
    found.map_err(|error| unreadable(path, &error))
}

#[inline]
#[must_use]
pub fn listed(workspace: &Path) -> Listed {
    let mut listed = Listed::default();
    match has_file(workspace, QUALITY_FILE) {
        Ok(true) => listed.paths.push(QUALITY_FILE.to_owned()),
        Ok(false) => {}
        Err(error) => listed.errors.push(error),
    }
    let mut dirs = names_in(workspace).unwrap_or_else(|error| {
        listed.errors.push(unreadable(".", &error));
        Vec::new()
    });
    dirs.sort();
    for dir in dirs {
        let file = format!("{dir}/lang.json");
        if fs::symlink_metadata(workspace.join(&file)).is_err() {
            continue;
        }
        let lang = match read(workspace, &file) {
            Ok(lang) => lang,
            Err(error) => {
                listed.errors.push(error);
                continue;
            }
        };
        let Some(pins) = lang.get("pins").and_then(Value::as_array) else {
            continue;
        };
        for pin in pins.iter().filter_map(Value::as_str) {
            let path = Path::new(pin);
            let inside = path
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
            if inside
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                listed.paths.push(format!("{dir}/{pin}"));
            }
        }
    }
    listed.paths.sort();
    listed
}

fn names_in(dir: &Path) -> io::Result<Vec<String>> {
    fs::read_dir(dir)?
        .filter_map(|entry| match entry {
            Ok(found) => found.file_name().into_string().ok().map(Ok),
            Err(error) => Some(Err(error)),
        })
        .collect()
}

#[inline]
pub fn outdated(
    path: &str,
    text: &str,
    github_base: &str,
    rubygems_base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    let pins: Value = match serde_json::from_str(text) {
        Ok(pins) => pins,
        Err(error) => {
            found.errors.push(problem(path, error.to_string()));
            return found;
        }
    };
    let quality = quality_tools(path, &pins);
    let listed_alone = pins.get("archives").is_none() && quality.is_none();
    if follows_version(&pins) || (listed_alone && pins.get("version").is_some()) {
        let newest = version_of(&pins).and_then(|current| {
            newest_version(&pins, github_base, rubygems_base, fetch).map(|newest| (current, newest))
        });
        match newest {
            Ok((current, Ok(newest))) => push_newer(&mut found, path, Ok((current, newest))),
            Ok((_, Err(reason))) => found.unknown.push(problem(path, reason)),
            Err(error) => push_newer(&mut found, path, Err(error)),
        }
    }
    let asked = asked_once(fetch);
    for (name, archive) in archives(path, &pins) {
        let package = format!("{path}#{name}");
        let tags = match archive_tags(archive) {
            Ok(tags) => tags,
            Err(reason) => {
                found.unknown.push(problem(&package, reason));
                continue;
            }
        };
        let newest = tags.newest(github_base, &asked);
        push_newer(
            &mut found,
            &package,
            newest.map(|newest| (tags.version, newest)),
        );
    }
    for (name, tool) in quality.into_iter().flatten() {
        let package = format!("{path}#{name}");
        let Some(release) = tools::release(tool) else {
            let reason = "its release_page is not on GitHub or PyPI".to_owned();
            found.unknown.push(problem(&package, reason));
            continue;
        };
        let newest = version_of(tool).and_then(|current| {
            let newest = match release {
                tools::Release::GitHub { repo, tag_prefix } => Tags {
                    prefix: tag_prefix,
                    repo: repo.to_owned(),
                    version: current,
                    written: current,
                }
                .newest(github_base, &asked)?,
                tools::Release::PyPi { project } => {
                    let body = fetch.get(&format!("{}/{project}/json", pypi::DEFAULT_BASE))?;
                    let (version, published) = pypi::newest(&body, false)?;
                    Newest {
                        published,
                        version: version.to_string(),
                    }
                }
            };
            Ok((current, newest))
        });
        push_newer(&mut found, &package, newest);
    }
    for key in unread(path, &pins) {
        let reason = "dx does not follow this key, change it by hand".to_owned();
        found
            .unknown
            .push(problem(&format!("{path}#{key}"), reason));
    }
    found
}

fn archives<'pins>(
    path: &str,
    pins: &'pins Value,
) -> impl Iterator<Item = (&'pins String, &'pins Value)> + use<'pins> {
    let holders = if path == QUALITY_FILE {
        &ARCHIVE_KEYS[..1]
    } else {
        &ARCHIVE_KEYS[..]
    };
    holders
        .iter()
        .filter_map(|key| pins.get(key)?.as_object())
        .flatten()
}

fn unread<'pins>(path: &str, pins: &'pins Value) -> Vec<&'pins str> {
    let versioned = follows_version(pins);
    let in_archives = |text: &str| archives(path, pins).any(|(_, entry)| entry["version"] == text);
    pins.as_object()
        .into_iter()
        .flatten()
        .filter(|&(key, value)| match key.as_str() {
            "archives" | "cells" | "tools" => false,
            "packages" | "suite" | "version" if versioned => false,
            _ => match *value {
                Value::String(ref text) => {
                    text.starts_with(|first: char| first.is_ascii_digit()) && !in_archives(text)
                }
                _ => holds_digest(value),
            },
        })
        .map(|(key, _)| key.as_str())
        .collect()
}

fn follows_version(pins: &Value) -> bool {
    ubuntu::suite(pins).is_some() || first_cell(pins).is_ok()
}

fn holds_digest(value: &Value) -> bool {
    match *value {
        Value::Object(ref members) => {
            members.contains_key("sha256") || members.values().any(holds_digest)
        }
        Value::String(ref text) => ["sha256-", "sha384-", "sha512-"]
            .iter()
            .any(|algorithm| text.starts_with(algorithm)),
        Value::Array(_) | Value::Bool(_) | Value::Null | Value::Number(_) => false,
    }
}

fn asked_once(fetch: &dyn Fetch) -> impl Fn(&str) -> Result<String, DxError> {
    let answers: RefCell<BTreeMap<String, Result<String, DxError>>> = RefCell::default();
    move |url: &str| {
        answers
            .borrow_mut()
            .entry(url.to_owned())
            .or_insert_with(|| fetch.get(url))
            .clone()
    }
}

fn problem(package: &str, reason: String) -> LookupError {
    LookupError {
        location: None,
        package: package.to_owned(),
        reason,
        set: SET.to_owned(),
    }
}

fn quality_tools<'pins>(path: &str, pins: &'pins Value) -> Option<&'pins Map<String, Value>> {
    if path == QUALITY_FILE {
        tools::entries(pins)
    } else {
        None
    }
}

fn push_newer(found: &mut Findings, package: &str, newest: Result<(&str, Newest), DxError>) {
    let (current, Newest { published, version }) = match newest {
        Ok(newest) => newest,
        Err(error) => {
            found.errors.push(problem(package, error.to_string()));
            return;
        }
    };
    if release_cmp(&version, current) != Ordering::Greater {
        return;
    }
    if published.as_deref().and_then(policy::day).is_none() {
        let reason = format!("{version} has no publish date");
        found.errors.push(problem(package, reason));
        return;
    }
    found.candidates.push(Candidate {
        current: current.to_owned(),
        latest: version,
        package: package.to_owned(),
        prerelease: false,
        published,
        repo: None,
        set: SET.to_owned(),
        tags: None,
    });
}

fn archive_tags(archive: &Value) -> Result<Tags<'_>, String> {
    let version = archive
        .get("version")
        .and_then(Value::as_str)
        .ok_or("it has no version")?;
    if github::is_commit(version) {
        return Err("its version is a commit, not a release".to_owned());
    }
    let urls = Urls::followed_first(archive.get("urls"), version)
        .map_err(|error| error.message().to_owned())?;
    Tags::of_url(urls.first, version).ok_or_else(|| no_release(&urls, version))
}

fn no_release(urls: &Urls<'_>, version: &str) -> String {
    if urls.all.iter().any(|url| url.starts_with(tags::GITHUB)) {
        format!("no GitHub url of it names a release tag with {version}")
    } else {
        "none of its urls is on GitHub".to_owned()
    }
}

#[inline]
#[must_use]
pub fn split(package: &str) -> (&str, Option<&str>) {
    match package.split_once('#') {
        Some((path, archive)) => (path, Some(archive)),
        None => (package, None),
    }
}

#[inline]
pub fn lock_holds(lock: &str, tool: &str, version: &str) -> Result<bool, DxError> {
    let locked = parsed(QUALITY_LOCK, lock)?;
    Ok(locked
        .get(tool)
        .and_then(Value::as_object)
        .is_some_and(|platforms| {
            !platforms.is_empty()
                && platforms
                    .values()
                    .all(|entry| entry["upstream_version"] == version)
        }))
}

#[inline]
pub fn digest_sources(
    workspace: &Path,
    package: &str,
    fetch: &dyn Fetch,
) -> Result<DigestSources, DxError> {
    let (path, name) = split(package);
    if path == QUALITY_FILE {
        return locked_sources(workspace, package);
    }
    sources_of(&read(workspace, path)?, name, &asked_once(fetch))
}

#[inline]
pub fn locked_sources(workspace: &Path, package: &str) -> Result<DigestSources, DxError> {
    let mut found = DigestSources::default();
    let (QUALITY_FILE, Some(tool)) = split(package) else {
        return Ok(found);
    };
    let lock = read(workspace, QUALITY_LOCK)?;
    let platforms = lock.get(tool).and_then(Value::as_object);
    for (platform, entry) in platforms.into_iter().flatten() {
        let source = entry["checksum_source"].as_str().unwrap_or(OWN_DOWNLOAD);
        found.add(source, platform);
    }
    Ok(found)
}

fn sources_of(
    pins: &Value,
    name: Option<&str>,
    fetch: &dyn Fetch,
) -> Result<DigestSources, DxError> {
    let mut found = DigestSources::default();
    let member = |key: &str| pins.get(key).and_then(Value::as_object);
    if ubuntu::suite(pins).is_some() {
        for (platform, _) in member("packages").into_iter().flatten() {
            found.add(PUBLISHER_CHECKSUM, platform);
        }
        return Ok(found);
    }
    let (holder, entries): (&Value, Vec<&Value>) = if let Some(archive) = name {
        let entry = ARCHIVE_KEYS
            .iter()
            .find_map(|key| pins.get(key)?.get(archive))
            .ok_or_else(|| DxError::failure(format!("pins.json has no archive {archive}")))?;
        (entry, vec![entry])
    } else {
        let cells = member("cells").into_iter().flatten();
        (pins, cells.map(|(_, cell)| cell).collect())
    };
    let version = version_of(holder)?;
    for entry in entries {
        if !downloads(entry) {
            continue;
        }
        let urls = Urls::followed_first(entry.get("urls"), version)?;
        match urls.published(version, fetch)? {
            Some((url, published)) => found.add(published.source, url),
            None => found.add(OWN_DOWNLOAD, urls.first),
        }
    }
    Ok(found)
}

fn downloads(entry: &Value) -> bool {
    entry.get("urls").is_some()
}

#[inline]
pub fn changed_sources(
    workspace: &Path,
    package: &str,
    before: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<Vec<String>, DxError> {
    let (QUALITY_FILE, Some(tool)) = split(package) else {
        return Ok(Vec::new());
    };
    let old = parsed(QUALITY_LOCK, &before(QUALITY_LOCK)?)?;
    let new = read(workspace, QUALITY_LOCK)?;
    Ok(new
        .get(tool)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(platform, entry)| {
            let was = old.get(tool)?.get(platform)?["checksum_source"].as_str()?;
            let is = entry["checksum_source"].as_str()?;
            (was != is).then(|| format!("{platform} ({was} -> {is})"))
        })
        .collect())
}

fn read(workspace: &Path, path: &str) -> Result<Value, DxError> {
    let text =
        fs::read_to_string(workspace.join(path)).map_err(|error| unreadable(path, &error))?;
    parsed(path, &text)
}

fn unreadable(path: &str, error: &io::Error) -> DxError {
    DxError::from_io(
        format!("cannot read {path}: {error}; make it readable and run the command again"),
        error,
    )
    .with_location(Some(Location::new(path)))
}

fn parsed(path: &str, text: &str) -> Result<Value, DxError> {
    serde_json::from_str(text).map_err(|error| {
        DxError::failure(format!(
            "cannot parse {path}: {error}; fix its JSON and run the command again"
        ))
        .with_location(Some(Location::new(path).with_line(Some(error.line()))))
    })
}

fn newest_version(
    pins: &Value,
    github_base: &str,
    rubygems_base: &str,
    fetch: &dyn Fetch,
) -> Result<Result<Newest, String>, DxError> {
    if let Some(suite) = ubuntu::suite(pins) {
        return ubuntu::latest(pins, suite, fetch).map(Ok);
    }
    let (_, cell) = first_cell(pins)?;
    let version = version_of(pins)?;
    let urls = Urls::followed_first(cell.get("urls"), version)?;
    if cell["type"] == "gem" {
        let name = gem_name(urls.first, version)?;
        let body = fetch.get(&format!("{rubygems_base}/api/v1/versions/{name}.json"))?;
        return ruby::newest(&body, false).map(|(number, published, _)| {
            Ok(Newest {
                published,
                version: number,
            })
        });
    }
    let Some(tags) = Tags::of_url(urls.first, version) else {
        return Ok(Err(no_release(&urls, version)));
    };
    tags.newest(github_base, fetch).map(Ok)
}

#[inline]
pub fn rewrite(
    path: &str,
    text: &str,
    archive: Option<&str>,
    latest: &str,
    fetch: &dyn Fetch,
) -> Result<Option<Rewritten>, DxError> {
    let pins: Value =
        serde_json::from_str(text).map_err(|error| DxError::failure(error.to_string()))?;
    if let Some(quality) = quality_tools(path, &pins) {
        let moved = tools::rewrite(text, quality, archive, latest, fetch)?;
        return Ok(moved.map(|rewritten| Rewritten {
            sources: DigestSources::default(),
            text: rewritten,
        }));
    }
    let asked = asked_once(fetch);
    let download = |pinned: &Urls<'_>, old: &str, moved: &Urls<'_>| {
        let url = moved.first;
        let digest = fetch.download_sha256(url)?;
        if let Some((_, published)) = moved.published(latest, &asked)? {
            let listed = published.sha256;
            if !listed.eq_ignore_ascii_case(&digest) {
                return Err(DxError::failure(format!(
                    "{url} has sha256 {digest}, but its publisher lists {listed}"
                )));
            }
        } else if let Some((listed, _)) = pinned.published(old, &asked)? {
            return Err(DxError::failure(format!(
                "no checksum is published for {url}, but one is for {listed}"
            )));
        }
        Ok(digest)
    };
    let moved = if let Some(name) = archive {
        rewrite_archive(pins, name, latest, &download)?
    } else if let Some(suite) = ubuntu::suite(&pins) {
        ubuntu::rewrite(&pins, suite, latest, fetch)?
    } else {
        rewrite_cells(pins, latest, &download)?
    };
    let Some(moved) = moved else {
        return Ok(None);
    };
    Ok(Some(Rewritten {
        sources: sources_of(&moved, archive, &asked)?,
        text: render(&moved)?,
    }))
}

fn rewrite_archive(
    mut pins: Value,
    name: &str,
    latest: &str,
    download: &Download<'_>,
) -> Result<Option<Value>, DxError> {
    let entry = ARCHIVE_KEYS
        .iter()
        .find(|key| pins.get(key).is_some_and(|held| held.get(name).is_some()))
        .and_then(|key| pins.get_mut(key)?.get_mut(name)?.as_object_mut())
        .ok_or_else(|| DxError::failure(format!("pins.json has no archive {name}")))?;
    let old = entry
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| DxError::failure(format!("archive {name} has no version")))?
        .to_owned();
    if old == latest {
        return Ok(None);
    }
    move_entry(entry, &old, latest, &mut BTreeMap::new(), download)?;
    let _unused = entry.insert("version".to_owned(), Value::String(latest.to_owned()));
    Ok(Some(pins))
}

fn rewrite_cells(
    mut pins: Value,
    latest: &str,
    download: &Download<'_>,
) -> Result<Option<Value>, DxError> {
    let old = version_of(&pins)?.to_owned();
    if old == latest {
        return Ok(None);
    }
    let mut digests: BTreeMap<String, String> = BTreeMap::new();
    let cells = pins
        .get_mut("cells")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| DxError::failure("pins.json has no cells"))?;
    for cell in cells
        .values_mut()
        .filter(|cell| downloads(cell))
        .filter_map(Value::as_object_mut)
    {
        move_entry(cell, &old, latest, &mut digests, download)?;
    }
    let _unused = pins
        .as_object_mut()
        .ok_or_else(|| DxError::failure("pins.json is not an object"))?
        .insert("version".to_owned(), Value::String(latest.to_owned()));
    Ok(Some(pins))
}

fn move_entry(
    entry: &mut Map<String, Value>,
    old: &str,
    latest: &str,
    digests: &mut BTreeMap<String, String>,
    download: &Download<'_>,
) -> Result<(), DxError> {
    let pinned = Urls::followed_first(entry.get("urls"), old)?;
    let mut spellings = vec![(old.to_owned(), latest.to_owned())];
    if let Some(tags) = Tags::of_url(pinned.first, old)
        && tags.written != old
    {
        spellings.push((tags.written.to_owned(), tags.write(latest)?));
    }
    let moved = |text: &str| {
        spellings.iter().fold(text.to_owned(), |text, spelling| {
            text.replace(&spelling.0, &spelling.1)
        })
    };
    let urls: Vec<Value> = entry
        .get("urls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|url| Value::String(moved(url)))
        .collect();
    let first = moved(pinned.first);
    let digest = if let Some(digest) = digests.get(&first) {
        digest.clone()
    } else {
        let all: Vec<String> = pinned.all.iter().map(|url| moved(url)).collect();
        let next = Urls {
            all: all.iter().map(String::as_str).collect(),
            first: &first,
        };
        let digest = download(&pinned, old, &next)?;
        drop(digests.insert(first, digest.clone()));
        digest
    };
    drop(entry.insert("sha256".to_owned(), Value::String(digest)));
    drop(entry.insert("urls".to_owned(), Value::Array(urls)));
    if let Some(prefix) = entry.get("strip_prefix").and_then(Value::as_str) {
        let prefix = moved(prefix);
        drop(entry.insert("strip_prefix".to_owned(), Value::String(prefix)));
    }
    Ok(())
}

#[inline]
pub fn render(pins: &Value) -> Result<String, DxError> {
    let mut out = serde_json::to_string_pretty(&sorted(pins))
        .map_err(|error| DxError::failure(error.to_string()))?;
    out.push('\n');
    Ok(out)
}

fn sorted(value: &Value) -> Value {
    match *value {
        Value::Object(ref map) => {
            let ordered: BTreeMap<&String, Value> = map
                .iter()
                .map(|(name, child)| (name, sorted(child)))
                .collect();
            let mut out = Map::new();
            for (name, child) in ordered {
                let _unused = out.insert(name.clone(), child);
            }
            Value::Object(out)
        }
        Value::Array(ref items) => Value::Array(items.iter().map(sorted).collect()),
        ref other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
            other.clone()
        }
    }
}

fn version_of(pins: &Value) -> Result<&str, DxError> {
    pins.get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| DxError::failure("pins.json has no version"))
}

fn first_cell(pins: &Value) -> Result<(&String, &Value), DxError> {
    pins.get("cells")
        .and_then(Value::as_object)
        .and_then(|cells| cells.iter().find(|(_, cell)| downloads(cell)))
        .ok_or_else(|| DxError::failure("pins.json has no downloadable cell"))
}

fn gem_name<'input>(url: &'input str, version: &str) -> Result<&'input str, DxError> {
    let file = url.rsplit('/').next().unwrap_or(url);
    file.split_once(&format!("-{version}"))
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| DxError::failure("the gem url does not hold the version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PINS: &str = r#"{
  "cells": {
    "linux_x86_64": {
      "binary": "bin/tool",
      "executable": true,
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Tool/releases/download/v1.0.0/tool-1.0.0-linux.tar.gz"
      ]
    },
    "macos_arm64": {
      "binary": "bin/tool",
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Tool/releases/download/v1.0.0/tool-1.0.0-linux.tar.gz"
      ]
    }
  },
  "version": "1.0.0"
}
"#;

    const GEM: &str = r#"{"cells":{"linux_x86_64":{"binary":"b","sha256":"aa","type":"gem","urls":["https://rubygems.org/downloads/sorbet-static-0.6.1-x86_64-linux.gem"]}},"version":"0.6.1"}"#;

    const ARCHIVES: &str = r#"{
  "archives": {
    "lib": {
      "sha256": "aa",
      "strip_prefix": "lib-lib-v2.0.0",
      "urls": [
        "https://github.com/Org/Lib/archive/refs/tags/lib-v2.0.0.tar.gz"
      ],
      "version": "2.0.0"
    },
    "lib_tool": {
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Lib/releases/download/lib-v2.0.0/tool"
      ],
      "version": "2.0.0"
    },
    "nightly": {
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Tool/releases/download/10082026/tool-1.0.0.tar.xz"
      ],
      "version": "1.0.0"
    },
    "odd": {
      "sha256": "aa",
      "urls": [
        "https://github.com/Org/Odd/archive/v2.0.0.zip"
      ],
      "version": "2.0.0"
    },
    "unversioned": {
      "sha256": "aa"
    },
    "vendor": {
      "sha256": "aa",
      "urls": [
        "https://example.com/vendor-1.0.0.tar.gz"
      ],
      "version": "1.0.0"
    }
  }
}
"#;

    fn fake(url: &str) -> Result<String, DxError> {
        match url {
            "https://api.github.com/repos/Org/Tool/releases/latest" => {
                Ok(r#"{"tag_name":"v1.2.0","published_at":"2026-01-01T00:00:00Z"}"#.to_owned())
            }
            "https://api.github.com/repos/Org/Lib/releases/latest" => {
                Ok(r#"{"tag_name":"lib-v2.1.0","published_at":"2026-01-01T00:00:00Z"}"#.to_owned())
            }
            "https://api.github.com/repos/Org/Odd/releases/latest" => {
                Ok(r#"{"tag_name":"3.0.0"}"#.to_owned())
            }
            "https://api.github.com/repos/Org/Odd/releases" => {
                Ok(r#"[{"tag_name":"3.0.0"}]"#.to_owned())
            }
            "https://rubygems.org/api/v1/versions/sorbet-static.json" => Ok(
                r#"[{"number":"0.7.0.pre","prerelease":true},{"number":"0.6.9","prerelease":false},{"number":"0.6.1","prerelease":false}]"#
                    .to_owned(),
            ),
            other => Err(DxError::failure(format!("unexpected {other}"))),
        }
    }

    struct Downloads<'run>(&'run dyn Fn(&str) -> Result<String, DxError>);

    impl Fetch for Downloads<'_> {
        fn download_sha256(&self, url: &str) -> Result<String, DxError> {
            (self.0)(url)
        }

        fn get(&self, url: &str) -> Result<String, DxError> {
            if url.contains("/releases/tags/") {
                return Ok("{}".to_owned());
            }
            Err(DxError::failure(format!("unexpected {url}")))
        }
    }

    struct Upstream<'run> {
        digest: &'run str,
        pages: Vec<(&'run str, String)>,
    }

    impl Fetch for Upstream<'_> {
        fn download_sha256(&self, _url: &str) -> Result<String, DxError> {
            Ok(self.digest.to_owned())
        }

        fn get(&self, url: &str) -> Result<String, DxError> {
            self.pages
                .iter()
                .find(|&&(wanted, _)| wanted == url)
                .map(|(_, page)| page.clone())
                .ok_or_else(|| DxError::failure(format!("unexpected {url}")))
        }
    }

    struct Recorded<'run> {
        seen: &'run RefCell<Vec<String>>,
        upstream: &'run Upstream<'run>,
    }

    impl Fetch for Recorded<'_> {
        fn download_sha256(&self, url: &str) -> Result<String, DxError> {
            self.seen.borrow_mut().push(url.to_owned());
            self.upstream.download_sha256(url)
        }

        fn get(&self, url: &str) -> Result<String, DxError> {
            self.upstream.get(url)
        }
    }

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn rewrite(
        path: &str,
        text: &str,
        archive: Option<&str>,
        latest: &str,
        fetch: &dyn Fetch,
    ) -> Result<Option<String>, DxError> {
        super::rewrite(path, text, archive, latest, fetch)
            .map(|moved| moved.map(|rewritten| rewritten.text))
    }

    #[test]
    fn github_pins_follow_the_latest_release() {
        let found = newest_version(
            &parse(PINS),
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert_eq!(found.unwrap().unwrap().version, "1.2.0");
    }

    #[test]
    fn gem_pins_follow_the_newest_stable_gem() {
        let found = newest_version(
            &parse(GEM),
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert_eq!(found.unwrap().unwrap().version, "0.6.9");
    }

    #[test]
    fn rewrite_moves_version_urls_and_digests() {
        let seen = RefCell::new(Vec::new());
        let download = |url: &str| {
            seen.borrow_mut().push(url.to_owned());
            Ok("bb".repeat(32))
        };
        let out = rewrite("a/pins.json", PINS, None, "1.2.0", &Downloads(&download))
            .unwrap()
            .unwrap();
        let want = PINS
            .replace("1.0.0", "1.2.0")
            .replace("\"aa\"", &format!("\"{}\"", "bb".repeat(32)));
        assert_eq!(out, want);
        assert_eq!(seen.borrow().len(), 1);
    }

    #[test]
    fn rewrite_to_the_same_version_changes_nothing() {
        let download = |_: &str| Err(DxError::failure("no download"));
        assert_eq!(
            rewrite("a/pins.json", PINS, None, "1.0.0", &Downloads(&download)).unwrap(),
            None
        );
    }

    #[test]
    fn outdated_reports_a_newer_release_once() {
        let found = outdated(
            "a/pins.json",
            PINS,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].package, "a/pins.json");
        assert_eq!(found.candidates[0].latest, "1.2.0");
        let current = PINS.replace("1.0.0", "1.2.0");
        let found_2 = outdated(
            "a/pins.json",
            &current,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        assert!(found_2.candidates.is_empty() && found_2.errors.is_empty());
    }

    #[test]
    fn a_pin_newer_than_the_latest_release_is_not_a_downgrade() {
        for text in [
            PINS.replace("1.0.0", "1.10.0"),
            ARCHIVES.replace("2.0.0", "2.10.0"),
        ] {
            let found = outdated(
                "a/pins.json",
                &text,
                "https://api.github.com",
                "https://rubygems.org",
                &fake,
            );
            assert_eq!(found.candidates, [], "{text}");
        }
    }

    #[test]
    fn an_archive_with_no_release_to_follow_is_named_with_the_reason() {
        let commit = "82a5df325c8b68d7f08d78293fd541047503ddac";
        let at_commit = format!("https://github.com/o/r/archive/{commit}.tar.gz");
        let vendor = "https://example.com/v1.0.0.zip";
        let nightly = "https://github.com/o/r/releases/download/nightly/tool-1.0.0.zip";
        for (version, urls, reason) in [
            (None, vec![vendor], "no version"),
            (Some(commit), vec![at_commit.as_str()], "commit"),
            (Some("1.0.0"), vec![], "no url"),
            (Some("1.0.0"), vec![vendor], "on GitHub"),
            (Some("1.0.0"), vec![vendor, nightly], "no GitHub url"),
        ] {
            let text = json!({"archives": {"lib": {"urls": urls, "version": version}}}).to_string();
            let found = outdated("a/pins.json", &text, "", "", &|url: &str| {
                Err(DxError::failure(format!("unexpected {url}")))
            });
            let [ref skipped] = *found.unknown.as_slice() else {
                panic!("{text}: {found:?}");
            };
            assert_eq!(skipped.package, "a/pins.json#lib");
            assert!(skipped.reason.contains(reason), "{text}: {skipped:?}");
            assert_eq!((found.candidates, found.errors), (vec![], vec![]), "{text}");
        }
    }

    #[test]
    fn cells_with_no_release_to_follow_are_unknown_and_not_failures() {
        let text = json!({
            "cells": {"linux_x86_64": {"urls": ["https://example.com/v1.0.0.zip"]}},
            "version": "1.0.0",
        })
        .to_string();
        let found = outdated("a/pins.json", &text, "", "", &|url: &str| {
            Err(DxError::failure(format!("unexpected {url}")))
        });
        let [ref skipped] = *found.unknown.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!(skipped.package, "a/pins.json");
        assert!(skipped.reason.contains("on GitHub"), "{skipped:?}");
        assert_eq!((found.candidates, found.errors), (vec![], vec![]));
    }

    #[test]
    fn a_file_with_no_download_of_its_own_is_not_a_failed_lookup() {
        for (pins, unknown) in [
            (
                json!({"xcode_version": "16.4"}),
                vec!["a/pins.json#xcode_version"],
            ),
            (
                json!({
                    "archives": {"lib": {"urls": ["https://example.com/a"], "version": "1.0.0"}},
                    "cells": {"linux_x86_64": {"components": []}},
                    "version": "1.0.0",
                }),
                vec!["a/pins.json#lib"],
            ),
        ] {
            let found = outdated("a/pins.json", &pins.to_string(), "", "", &|url: &str| {
                Err(DxError::failure(format!("unexpected {url}")))
            });
            let skipped: Vec<&str> = found
                .unknown
                .iter()
                .map(|pin| pin.package.as_str())
                .collect();
            assert_eq!(skipped, unknown, "{pins}");
            assert_eq!((found.candidates, found.errors), (vec![], vec![]), "{pins}");
        }
    }

    #[test]
    fn a_github_url_is_followed_wherever_it_is_listed() {
        let mirror = "https://example.com/lib-1.0.0.zip";
        let asset = "https://github.com/o/r/releases/download/v1.0.0/lib-1.0.0.zip";
        let source = "https://github.com/o/r/archive/v1.0.0.zip";
        let apache = "https://archive.apache.org/lib-1.0.0.zip";
        let good = "ab".repeat(32);
        let release = json!({
            "tag_name": "v2.0.0",
            "published_at": "2026-01-01T00:00:00Z",
            "assets": [{"name": "lib-2.0.0.zip", "digest": format!("sha256:{good}")}],
        })
        .to_string();
        let upstream = Upstream {
            digest: &good,
            pages: vec![
                (
                    "https://api.github.com/repos/o/r/releases/latest",
                    release.clone(),
                ),
                (
                    "https://api.github.com/repos/o/r/releases/tags/v2.0.0",
                    release,
                ),
                (
                    "https://archive.apache.org/lib-2.0.0.zip.sha256",
                    good.clone(),
                ),
            ],
        };
        for (urls, downloaded, listed) in [
            ([asset, mirror], asset, (GITHUB_DIGEST, asset)),
            ([mirror, asset], asset, (GITHUB_DIGEST, asset)),
            ([apache, source], source, (PUBLISHER_CHECKSUM, apache)),
            ([mirror, source], source, (OWN_DOWNLOAD, source)),
        ] {
            let next = |url: &str| url.replace("1.0.0", "2.0.0");
            let cell = json!({"sha256": "aa", "urls": urls});
            let cells = json!({"cells": {"linux_x86_64": cell}, "version": "1.0.0"});
            let archive = json!({"sha256": "aa", "urls": urls, "version": "1.0.0"});
            let archives = json!({"archives": {"lib": archive}});
            for (pins, name, package) in [
                (cells, None, "a/pins.json"),
                (archives, Some("lib"), "a/pins.json#lib"),
            ] {
                let text = pins.to_string();
                let found = outdated("a/pins.json", &text, github::DEFAULT_BASE, "", &upstream);
                let offered: Vec<(&str, &str)> = found
                    .candidates
                    .iter()
                    .map(|cand| (cand.package.as_str(), cand.latest.as_str()))
                    .collect();
                assert_eq!(offered, [(package, "2.0.0")], "{text}: {found:?}");
                assert_eq!((found.errors, found.unknown), (vec![], vec![]), "{text}");

                let seen = RefCell::new(Vec::new());
                let fetch = Recorded {
                    seen: &seen,
                    upstream: &upstream,
                };
                let moved = super::rewrite("a/pins.json", &text, name, "2.0.0", &fetch)
                    .unwrap()
                    .unwrap();
                assert_eq!(*seen.borrow(), [next(downloaded)], "{text}");
                assert_eq!(
                    parse(&moved.text),
                    parse(&next(&text).replace("\"aa\"", &format!("\"{good}\""))),
                );
                let (source_name, url) = listed;
                assert_eq!(
                    moved.sources.to_string(),
                    format!("{source_name}: {}", next(url)),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn tools_outside_the_quality_file_are_followed_like_archives() {
        let php = PINS.replacen(
            "\n  },\n  \"version\"",
            r#"
  },
  "tools": {
    "phpstan": {
      "sha256": "cc",
      "urls": [
        "https://github.com/Org/Tool/releases/download/v1.1.0/phpstan.phar"
      ],
      "version": "1.1.0"
    }
  },
  "version""#,
            1,
        );
        let path = "php/pins.json";
        let found = outdated(
            path,
            &php,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        let packages: Vec<&str> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect();
        assert_eq!(packages, [path, "php/pins.json#phpstan"]);
        assert_eq!((found.errors, found.unknown), (vec![], vec![]));
        let digest = |_: &str| Ok("bb".repeat(32));
        let download = Downloads(&digest);
        assert_eq!(
            rewrite(path, &php, None, "1.2.0", &download)
                .unwrap()
                .unwrap(),
            php.replace("1.0.0", "1.2.0")
                .replace("\"aa\"", &format!("\"{}\"", "bb".repeat(32)))
        );
        assert_eq!(
            rewrite(path, &php, Some("phpstan"), "1.2.0", &download)
                .unwrap()
                .unwrap(),
            php.replace("1.1.0", "1.2.0")
                .replace("\"cc\"", &format!("\"{}\"", "bb".repeat(32)))
        );
    }

    #[test]
    fn a_pin_under_a_key_dx_does_not_follow_is_named() {
        let entry = json!({"sha256": "aa", "urls": ["https://example.com/x-1.zip"]});
        let archives = json!({"lib": {"version": "2.0.0"}});
        for (path, key, value, named) in [
            ("a/pins.json", "pcre2", entry.clone(), true),
            ("a/pins.json", "hosts", json!({"linux": {"x": entry}}), true),
            (
                "a/pins.json",
                "sdk",
                json!({"integrity": "sha256-qOhU="}),
                true,
            ),
            (
                "a/pins.json",
                "typescript",
                json!({"integrity": "sha512-y2Tv=="}),
                true,
            ),
            ("a/pins.json", "playwright", json!("1.66.0"), true),
            ("a/pins.json", "version", json!("6.12.0"), true),
            ("a/pins.json", "version", json!("2.0.0"), false),
            (
                "a/pins.json",
                "mirror",
                json!("https://example.com/6.12.0"),
                false,
            ),
            ("a/pins.json", "versions", json!(["3.12"]), false),
            (QUALITY_FILE, "sources", json!({"x": entry}), true),
        ] {
            let text = json!({"archives": archives, key: value}).to_string();
            let found = outdated(path, &text, "", "", &fake);
            let package = format!("{path}#{key}");
            let skipped = found.unknown.iter().any(|pin| pin.package == package);
            assert_eq!(skipped, named, "{text}: {found:?}");
        }
        let cells = PINS.replacen("{\n", "{\"playwright\": \"1.66.0\",\n", 1);
        let found = outdated("a/pins.json", &cells, "https://api.github.com", "", &fake);
        let named: Vec<&str> = found
            .unknown
            .iter()
            .map(|pin| pin.package.as_str())
            .collect();
        assert_eq!(named, ["a/pins.json#playwright"]);
    }

    #[test]
    fn outdated_reports_a_failed_lookup() {
        let found = outdated(
            "a/pins.json",
            PINS,
            "https://api.github.com",
            "https://rubygems.org",
            &|_: &str| Err(DxError::failure("HTTP 500")),
        );
        assert_eq!(found.errors.len(), 1);
    }

    fn paths_in(root: &Path) -> Vec<String> {
        let found = listed(root);
        assert!(found.errors.is_empty(), "{:?}", found.errors);
        found.paths
    }

    #[test]
    fn listed_reads_json_pins_of_each_lang_json() {
        let scratch = dx_test_scratch::tempdir("pins_listed");
        let root = scratch.path();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(
            root.join("b/lang.json"),
            r#"{"pins":["toolchain/pins.json","x/pins.bzl"]}"#,
        )
        .unwrap();
        fs::write(root.join("a/lang.json"), r#"{"pins":["pins.json"]}"#).unwrap();
        assert_eq!(paths_in(root), vec!["a/pins.json", "b/toolchain/pins.json"]);
    }

    #[test]
    fn listed_names_a_lang_json_it_cannot_read_or_parse_and_keeps_the_others() {
        for (name, bytes, said) in [
            ("text", &b"\xff"[..], "cannot read a/lang.json: "),
            ("json", &b"{"[..], "cannot parse a/lang.json: "),
        ] {
            let scratch = dx_test_scratch::tempdir(&format!("pins_bad_{name}"));
            let root = scratch.path();
            dx_test_scratch::write_file(root, "b/lang.json", r#"{"pins":["pins.json"]}"#);
            fs::create_dir_all(root.join("a")).unwrap();
            fs::write(root.join("a/lang.json"), bytes).unwrap();
            let found = listed(root);
            assert_eq!(found.paths, ["b/pins.json"], "{name}");
            let [ref error] = *found.errors.as_slice() else {
                panic!("{name}: {found:?}");
            };
            assert_eq!(error.location().unwrap().file(), "a/lang.json");
            assert!(error.message().starts_with(said), "{error}");
            assert!(error.message().contains("run the command again"), "{error}");
        }
    }

    #[test]
    fn listed_skips_entries_without_a_lang_json() {
        let scratch = dx_test_scratch::tempdir("pins_absent");
        let root = scratch.path();
        fs::create_dir_all(root.join("empty")).unwrap();
        dx_test_scratch::write_file(root, "file", "");
        assert_eq!(paths_in(root), Vec::<String>::new());
    }

    #[test]
    fn a_folder_in_place_of_a_file_is_not_an_absent_file() {
        let scratch = dx_test_scratch::tempdir("pins_folder");
        let root = scratch.path();
        assert!(!has_file(root, GENERATED_BUILD).unwrap());
        fs::create_dir_all(root.join(GENERATED_BUILD)).unwrap();
        let error = has_file(root, GENERATED_BUILD).expect_err("a folder");
        assert_eq!(error.location().unwrap().file(), GENERATED_BUILD);
        assert!(
            error
                .message()
                .starts_with(&format!("cannot read {GENERATED_BUILD}: ")),
            "{error}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_is_not_an_absent_file() {
        let scratch = dx_test_scratch::tempdir("pins_dangling");
        let link = scratch.path().join(GENERATED_BUILD);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("missing", &link).unwrap();
        let error = has_file(scratch.path(), GENERATED_BUILD).expect_err("a dangling link");
        assert_eq!(error.location().unwrap().file(), GENERATED_BUILD);
    }

    #[cfg(unix)]
    #[test]
    fn links_that_lead_nowhere_readable_are_not_absent_files() {
        let scratch = dx_test_scratch::tempdir("pins_loop");
        let link = scratch.path().join(QUALITY_FILE);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(link.file_name().unwrap(), &link).unwrap();
        let error = listed(scratch.path()).errors.remove(0);
        assert_eq!(error.location().unwrap().file(), QUALITY_FILE);
        assert!(
            error
                .message()
                .starts_with(&format!("cannot read {QUALITY_FILE}: ")),
            "{error}"
        );
    }

    #[test]
    fn a_lock_holds_a_tool_when_every_platform_has_the_version() {
        for (lock, holds) in [
            (
                r#"{"jq": {"a": {"upstream_version": "2"}, "b": {"upstream_version": "2"}}}"#,
                true,
            ),
            (
                r#"{"jq": {"a": {"upstream_version": "2"}, "b": {"upstream_version": "1"}}}"#,
                false,
            ),
            (r#"{"jq": {"a": {}}}"#, false),
            (r#"{"jq": {}}"#, false),
            ("{}", false),
        ] {
            assert_eq!(lock_holds(lock, "jq", "2").unwrap(), holds, "{lock}");
        }
        for lock in ["", "<<<<<<< ours"] {
            let error = lock_holds(lock, "jq", "2").expect_err(lock);
            assert!(error.message().contains(QUALITY_LOCK), "{error}");
        }
    }

    #[test]
    fn the_lock_says_where_the_digests_of_a_quality_tool_come_from() {
        for (lock, sources) in [
            (
                r#"{"jq": {"a": {"checksum_source": "file"}, "b": {"checksum_source": null}}}"#,
                format!("file: a; {OWN_DOWNLOAD}: b"),
            ),
            (
                r#"{"jq": {"a": {}, "b": {}}}"#,
                format!("{OWN_DOWNLOAD}: a, b"),
            ),
            (r#"{"yq": {"a": {}}}"#, String::new()),
        ] {
            let package = format!("{QUALITY_FILE}#jq");
            let found = sources_in(QUALITY_LOCK, lock, &package, &fake).unwrap();
            assert_eq!(found.to_string(), sources, "{lock}");
        }
    }

    #[test]
    fn a_platform_with_another_checksum_source_is_named() {
        let scratch = dx_test_scratch::tempdir("pins_sources");
        let path = scratch.path().join(QUALITY_LOCK);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            r#"{"jq": {
                "a": {"checksum_source": "file"},
                "b": {"checksum_source": "file"},
                "c": {"checksum_source": "file"},
                "d": {"checksum_source": "file"}
            }}"#,
        )
        .unwrap();
        let old = |_: &str| {
            Ok(r#"{"jq": {
                "a": {"checksum_source": "sums"},
                "b": {"checksum_source": "file"},
                "c": {"checksum_source": null}
            }}"#
            .to_owned())
        };
        for (package, named) in [
            (format!("{QUALITY_FILE}#jq"), &["a (sums -> file)"][..]),
            (format!("{QUALITY_FILE}#yq"), &[]),
            ("a/pins.json#jq".to_owned(), &[]),
        ] {
            let found = changed_sources(scratch.path(), &package, &old);
            assert_eq!(found.unwrap(), named, "{package}");
        }
    }

    fn sources_in(
        file: &str,
        text: &str,
        package: &str,
        fetch: &dyn Fetch,
    ) -> Result<DigestSources, DxError> {
        let scratch = dx_test_scratch::tempdir("pins_digests");
        let path = scratch.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        digest_sources(scratch.path(), package, fetch)
    }

    #[test]
    fn a_download_must_match_the_digest_its_publisher_lists_and_still_have_one() {
        let good = "ab".repeat(32);
        let swapped = "cd".repeat(32);
        let asset = "https://github.com/o/r/releases/download/lib-v1.0.0%2B1/a.1.0.0%2B1.tar.gz";
        let release = "https://api.github.com/repos/o/r/releases/tags/lib-v2.0.0%2B1";
        let old_release = "https://api.github.com/repos/o/r/releases/tags/lib-v1.0.0%2B1";
        let gems = "https://rubygems.org/api/v1/versions/tool.json";
        let builds = "https://builds.hex.pm/builds/otp/builds.txt";
        for (url, page, old_page, listed, unlisted, old_listed) in [
            (
                asset,
                release,
                old_release,
                r#"{"assets":[{"name":"a","digest":"sha256:ee"},{"name":"a.2.0.0+1.tar.gz","digest":"sha256:{digest}"}]}"#,
                r#"{"assets":[{"name":"a.2.0.0+1.tar.gz","digest":null}]}"#,
                r#"{"assets":[{"name":"a.1.0.0+1.tar.gz","digest":"sha256:aa"}]}"#,
            ),
            (
                "https://rubygems.org/downloads/tool-1.0.0-x86_64-linux.gem",
                gems,
                gems,
                r#"[{"number":"2.0.0","platform":"ruby","sha":"ee"},{"number":"2.0.0","platform":"x86_64-linux","sha":"{digest}"}]"#,
                r#"[{"number":"2.0.0","platform":"ruby","sha":"ee"}]"#,
                r#"[{"number":"1.0.0","platform":"x86_64-linux","sha":"aa"}]"#,
            ),
            (
                "https://rubygems.org/downloads/tool-1.0.0.gem",
                gems,
                gems,
                r#"[{"number":"2.0.0","platform":"java","sha":"ee"},{"number":"2.0.0","platform":"ruby","sha":"{digest}"}]"#,
                "[]",
                r#"[{"number":"1.0.0","platform":"ruby","sha":"aa"}]"#,
            ),
            (
                "https://builds.hex.pm/builds/otp/OTP-1.0.0.tar.gz",
                builds,
                builds,
                "OTP-2.0.0-rc1 c0ffee 2026-01-01T00:00:00Z ee\nOTP-2.0.0 c0ffee 2026-01-02T00:00:00Z {digest}\n",
                "OTP-2.0.0-rc1 c0ffee 2026-01-01T00:00:00Z ee\n",
                "OTP-1.0.0 c0ffee 2025-01-01T00:00:00Z aa\n",
            ),
            (
                "https://dl.static-php.dev/bulk/php-1.0.0.tar.gz",
                "https://dl.static-php.dev/bulk/php-2.0.0.tar.gz.sha256",
                "https://dl.static-php.dev/bulk/php-1.0.0.tar.gz.sha256",
                "{digest}  php-2.0.0.tar.gz\n",
                "",
                "aa  php-1.0.0.tar.gz\n",
            ),
        ] {
            let text = format!(
                r#"{{"cells":{{"linux_x86_64":{{"sha256":"aa","urls":["{url}"]}}}},"version":"1.0.0"}}"#
            );
            let want = text
                .replace("1.0.0", "2.0.0")
                .replace("\"aa\"", &format!("\"{good}\""));
            let moved_url = url.replace("1.0.0", "2.0.0");
            let publisher = if url == asset {
                GITHUB_DIGEST
            } else {
                PUBLISHER_CHECKSUM
            };
            let dropped = if page == old_page {
                old_listed
            } else {
                unlisted
            };
            for (digest, answer, old_answer, source) in [
                (
                    &good,
                    Some(listed.replace("{digest}", &good)),
                    old_listed,
                    Some(publisher),
                ),
                (
                    &good,
                    Some(listed.replace("{digest}", &good.to_uppercase())),
                    unlisted,
                    Some(publisher),
                ),
                (
                    &swapped,
                    Some(listed.replace("{digest}", &good)),
                    old_listed,
                    None,
                ),
                (
                    &good,
                    Some(unlisted.to_owned()),
                    unlisted,
                    Some(OWN_DOWNLOAD),
                ),
                (&good, Some(dropped.to_owned()), old_listed, None),
                (&good, None, unlisted, None),
            ] {
                let shown = format!("{url} {digest} {answer:?} {old_answer}");
                let answered = answer.is_some();
                let upstream = Upstream {
                    digest,
                    pages: answer
                        .map(|answer| (page, answer))
                        .into_iter()
                        .chain((page != old_page).then(|| (old_page, old_answer.to_owned())))
                        .collect(),
                };
                let moved = super::rewrite("a/pins.json", &text, None, "2.0.0", &upstream);
                let Some(source) = source else {
                    let error = moved.expect_err(&shown);
                    assert!(error.message().contains(&moved_url) || !answered);
                    continue;
                };
                let moved = moved.unwrap().unwrap();
                assert_eq!(parse(&moved.text), parse(&want), "{shown}");
                assert_eq!(
                    moved.sources.to_string(),
                    format!("{source}: {moved_url}"),
                    "{shown}"
                );
                let read = sources_in("a/pins.json", &moved.text, "a/pins.json", &upstream);
                assert_eq!(read.unwrap(), moved.sources, "{shown}");
            }
        }
    }

    #[test]
    fn a_download_no_publisher_lists_a_digest_for_is_pinned_and_named() {
        let text = |version: &str, digest: &str| {
            format!(
                r#"{{"archives":{{
                    "lib":{{"sha256":"{digest}","urls":["https://github.com/o/r/archive/refs/tags/v{version}.tar.gz"],"version":"{version}"}},
                    "vendor":{{"sha256":"aa","urls":["https://example.com/vendor-1.0.0.zip"],"version":"1.0.0"}}
                }}}}"#
            )
        };
        let digest = "ab".repeat(32);
        let upstream = Upstream {
            digest: &digest,
            pages: vec![],
        };
        let moved = rewrite(
            "a/pins.json",
            &text("1.0.0", "aa"),
            Some("lib"),
            "2.0.0",
            &upstream,
        )
        .unwrap()
        .unwrap();
        assert_eq!(parse(&moved), parse(&text("2.0.0", &digest)));
        for (package, url) in [
            (
                "a/pins.json#lib",
                "https://github.com/o/r/archive/refs/tags/v2.0.0.tar.gz",
            ),
            ("a/pins.json#vendor", "https://example.com/vendor-1.0.0.zip"),
        ] {
            let named = sources_in("a/pins.json", &moved, package, &upstream).unwrap();
            assert_eq!(named.to_string(), format!("{OWN_DOWNLOAD}: {url}"));
        }
    }

    #[test]
    fn listed_adds_the_quality_tools_when_the_workspace_has_them() {
        let scratch = dx_test_scratch::tempdir("pins_quality");
        let file = scratch.path().join(QUALITY_FILE);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "{}").unwrap();
        assert_eq!(paths_in(scratch.path()), vec![QUALITY_FILE]);
    }

    #[test]
    fn render_keeps_sorted_keys_and_a_trailing_newline() {
        assert_eq!(render(&parse(PINS)).unwrap(), PINS);
        let shuffled = r#"{"version":"1.0.0","cells":{"b":{"urls":[],"binary":"x"},"a":{}}}"#;
        let out = render(&parse(shuffled)).unwrap();
        assert!(out.ends_with("}\n"));
        assert!(out.find("\"a\"").unwrap() < out.find("\"b\"").unwrap());
        assert!(out.find("\"binary\"").unwrap() < out.find("\"urls\"").unwrap());
        assert!(out.find("\"cells\"").unwrap() < out.find("\"version\"").unwrap());
    }

    #[test]
    fn a_failed_download_fails_the_rewrite() {
        let download = |_: &str| Err(DxError::failure("HTTP 404"));
        drop(
            rewrite("a/pins.json", PINS, None, "1.2.0", &Downloads(&download))
                .expect_err("expected an error"),
        );
    }

    #[test]
    fn listed_skips_pins_that_leave_their_directory() {
        let scratch = dx_test_scratch::tempdir("pins_escape");
        let root = scratch.path();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(
            root.join("a/lang.json"),
            r#"{"pins":["../x.json","/abs/x.json","ok/pins.json","./y.json"]}"#,
        )
        .unwrap();
        assert_eq!(paths_in(root), vec!["a/ok/pins.json"]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn listed_skips_directories_whose_names_are_not_utf8() {
        let scratch = dx_test_scratch::tempdir("pins_bytes");
        let root = scratch.path();
        let odd = root.join(dx_test_scratch::non_utf8_name("bad", ""));
        fs::create_dir_all(&odd).unwrap();
        fs::write(odd.join("lang.json"), r#"{"pins":["pins.json"]}"#).unwrap();
        assert_eq!(paths_in(root), Vec::<String>::new());
    }

    #[test]
    fn outdated_follows_each_github_archive_that_names_its_version_in_the_tag() {
        let seen = RefCell::new(Vec::new());
        let fetch = |url: &str| {
            seen.borrow_mut().push(url.to_owned());
            fake(url)
        };
        let found = outdated(
            "a/pins.json",
            ARCHIVES,
            "https://api.github.com",
            "https://rubygems.org",
            &fetch,
        );
        let got: Vec<(&str, &str, &str)> = found
            .candidates
            .iter()
            .map(|cand| {
                (
                    cand.package.as_str(),
                    cand.current.as_str(),
                    cand.latest.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("a/pins.json#lib", "2.0.0", "2.1.0"),
                ("a/pins.json#lib_tool", "2.0.0", "2.1.0"),
            ]
        );
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "a/pins.json#odd");
        assert!(found.errors[0].reason.contains("3.0.0"));
        let skipped: Vec<&str> = found
            .unknown
            .iter()
            .map(|unknown| unknown.package.as_str())
            .collect();
        assert_eq!(
            skipped,
            [
                "a/pins.json#nightly",
                "a/pins.json#unversioned",
                "a/pins.json#vendor",
            ]
        );
        assert_eq!(
            *seen.borrow(),
            [
                "https://api.github.com/repos/Org/Lib/releases/latest",
                "https://api.github.com/repos/Org/Odd/releases/latest",
                "https://api.github.com/repos/Org/Odd/releases",
            ]
        );
    }

    #[test]
    fn outdated_checks_cells_and_archives_of_one_file() {
        let both = PINS.replacen(
            "{\n",
            r#"{"archives":{"lib":{"sha256":"aa","urls":["https://github.com/Org/Lib/archive/refs/tags/lib-v2.0.0.tar.gz"],"version":"2.0.0"}},"#,
            1,
        );
        let found = outdated(
            "a/pins.json",
            &both,
            "https://api.github.com",
            "https://rubygems.org",
            &fake,
        );
        let packages: Vec<&str> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .collect();
        assert_eq!(packages, vec!["a/pins.json", "a/pins.json#lib"]);
        assert_eq!(found.errors, []);
    }

    #[test]
    fn an_update_is_offered_with_its_publish_date_or_not_at_all() {
        let quality = r#"{"tools":{
            "hub":{"release_page":"https://github.com/o/r/releases/tag/v{version}","version":"1.0.0"},
            "wheel":{"release_page":"https://pypi.org/project/wheel/{version}/","version":"1.0.0"}
        }}"#;
        let archives = r#"{"archives":{"lib":{"urls":["https://github.com/o/r/archive/v1.0.0.zip"],"version":"1.0.0"}}}"#;
        let day = "2026-01-01T00:00:00Z";
        for (path, text, packages) in [
            ("a/pins.json", PINS, ["a/pins.json"].as_slice()),
            ("a/pins.json", GEM, &["a/pins.json"]),
            ("a/pins.json", archives, &["a/pins.json#lib"]),
            (
                QUALITY_FILE,
                quality,
                &[
                    "core/quality/artifacts/pins.json#hub",
                    "core/quality/artifacts/pins.json#wheel",
                ],
            ),
        ] {
            for published in [Some(day), Some("soon"), None] {
                let date = |key: &str| {
                    published.map_or_else(String::new, |at| format!(",\"{key}\":\"{at}\""))
                };
                let found = outdated(path, text, "hub", "gems", &|url: &str| {
                    Ok(match url {
                        "gems/api/v1/versions/sorbet-static.json" => {
                            format!("[{{\"number\":\"2.0.0\"{}}}]", date("created_at"))
                        }
                        "https://pypi.org/pypi/wheel/json" => format!(
                            "{{\"releases\":{{\"2.0.0\":[{{\"filename\":\"w\"{}}}]}}}}",
                            date("upload_time_iso_8601")
                        ),
                        _ => format!("{{\"tag_name\":\"v2.0.0\"{}}}", date("published_at")),
                    })
                });
                let offered: Vec<(&str, Option<&str>)> = found
                    .candidates
                    .iter()
                    .map(|cand| (cand.package.as_str(), cand.published.as_deref()))
                    .collect();
                let failed: Vec<&str> = found
                    .errors
                    .iter()
                    .map(|error| error.package.as_str())
                    .collect();
                if published == Some(day) {
                    let want: Vec<(&str, Option<&str>)> =
                        packages.iter().map(|name| (*name, published)).collect();
                    assert_eq!((offered, failed), (want, vec![]), "{text}");
                } else {
                    assert_eq!((offered, failed), (vec![], packages.to_vec()), "{text}");
                }
            }
        }
    }

    #[test]
    fn a_tag_in_another_spelling_than_the_version_is_followed_and_rewritten() {
        for (tag, version, listed, latest, moved_tag) in [
            (
                "2026-09-27",
                "20260927",
                "2026-12-16",
                "20261216",
                "2026-12-16",
            ),
            (
                "Release_1_18_0",
                "1.18.0",
                "Release_1_19_0",
                "1.19.0",
                "Release_1_19_0",
            ),
        ] {
            let pins = |release: &str, number: &str, digest: &str| {
                format!(
                    r#"{{"cells":{{"linux_x86_64":{{"sha256":"{digest}","strip_prefix":"tool-{number}","urls":["https://github.com/o/r/releases/download/{release}/tool-{number}.tar.gz"]}}}},"version":"{number}"}}"#
                )
            };
            let text = pins(tag, version, "aa");
            let found = outdated("a/pins.json", &text, "hub", "", &|_: &str| {
                Ok(format!(
                    "{{\"tag_name\":\"{listed}\",\"published_at\":\"2026-01-01T00:00:00Z\"}}"
                ))
            });
            assert_eq!(found.errors, [], "{tag}");
            assert_eq!(found.candidates[0].latest, latest, "{tag}");
            let digest = |_: &str| Ok("bb".to_owned());
            let moved = rewrite("a/pins.json", &text, None, latest, &Downloads(&digest))
                .unwrap()
                .unwrap();
            assert_eq!(
                parse(&moved),
                parse(&pins(moved_tag, latest, "bb")),
                "{tag}"
            );
        }
    }

    #[test]
    fn rewrite_moves_one_archive_and_leaves_the_others() {
        let download = |url: &str| {
            assert_eq!(
                url,
                "https://github.com/Org/Lib/archive/refs/tags/lib-v2.1.0.tar.gz"
            );
            Ok("bb".repeat(32))
        };
        let out = rewrite(
            "a/pins.json",
            ARCHIVES,
            Some("lib"),
            "2.1.0",
            &Downloads(&download),
        )
        .unwrap()
        .unwrap();
        let pins = parse(&out);
        let lib = &pins["archives"]["lib"];
        assert_eq!(lib["version"], "2.1.0");
        assert_eq!(lib["strip_prefix"], "lib-lib-v2.1.0");
        assert_eq!(lib["sha256"], "bb".repeat(32));
        assert_eq!(
            pins["archives"]["lib_tool"],
            parse(ARCHIVES)["archives"]["lib_tool"]
        );
        assert_eq!(
            rewrite(
                "a/pins.json",
                ARCHIVES,
                Some("lib"),
                "2.0.0",
                &Downloads(&download)
            )
            .unwrap(),
            None
        );
        drop(
            rewrite(
                "a/pins.json",
                ARCHIVES,
                Some("missing"),
                "2.1.0",
                &Downloads(&download),
            )
            .expect_err("expected an error"),
        );
        drop(
            rewrite(
                "a/pins.json",
                ARCHIVES,
                Some("unversioned"),
                "2.1.0",
                &Downloads(&download),
            )
            .expect_err("expected an error"),
        );
    }

    #[test]
    fn rewrite_moves_the_strip_prefix_of_cells() {
        let text = r#"{"cells":{"linux_x86_64":{"sha256":"aa","strip_prefix":"tool-1.0.0-linux","urls":["https://github.com/Org/Tool/releases/download/v1.0.0/tool-1.0.0-linux.tar.xz"]}},"version":"1.0.0"}"#;
        let out = rewrite(
            "a/pins.json",
            text,
            None,
            "1.2.0",
            &Downloads(&|_: &str| Ok("bb".repeat(32))),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            parse(&out)["cells"]["linux_x86_64"]["strip_prefix"],
            "tool-1.2.0-linux"
        );
    }

    #[test]
    fn split_names_the_file_and_the_archive() {
        assert_eq!(split("a/pins.json"), ("a/pins.json", None));
        assert_eq!(split("a/pins.json#lib"), ("a/pins.json", Some("lib")));
    }
}
