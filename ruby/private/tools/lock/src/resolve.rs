//! Resolves a Gemfile into the dx lock and a Bundler-style lockfile for the Ruby rules.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::fmt::{self, Write as _};
use dx_families::Hub;
use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use std::fs;
use std::io::{self, Cursor};

/// Base URL of the gem index.
pub const BASE: &str = "https://rubygems.org";

const GEM_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16_u32,
    max_entry_bytes: MEMBER_LIMIT,
    max_total_bytes: 256 << 20_u32,
};

const MEMBER_LIMIT: u64 = 64 << 20_u32;

const PINS: &str = include_str!("../../../../pins.json");

const ROUNDS: usize = 64;

// Explicit discriminants make the derived ordering put text before numbers.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
enum Segment {
    Number(u64) = 1,
    Text(String) = 0,
}

#[derive(Clone, Debug)]
struct Indexed {
    deps: BTreeMap<String, Vec<Requirement>>,
    platform: Option<String>,
    ruby: Vec<Requirement>,
    sha256: String,
    text: String,
    version: Version,
}

/// One version requirement of a gem, such as `~> 2.4`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Requirement {
    op: String,
    version: String,
}

/// The gem resolver.
pub struct Ruby<'download> {
    download: &'download dyn Download,
    manifest: String,
    pinned: String,
    state: String,
}

#[derive(Clone, Debug)]
struct Version(Vec<Segment>);

/// A gem a Gemfile asks for.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Wanted {
    /// Whether only development and test groups ask for the gem.
    pub dev: bool,
    /// The version requirements, `>= 0` when the Gemfile gives none.
    pub requirements: Vec<Requirement>,
}

impl Requirement {
    fn allows(&self, version: &Version) -> bool {
        let Some(base) = Version::parse(&self.version) else {
            return false;
        };
        let order = version.compare(&base);
        match self.op.as_str() {
            "~>" => order != Ordering::Less && version.compare(&base.bump()) == Ordering::Less,
            ">=" => order != Ordering::Less,
            "<=" => order != Ordering::Greater,
            "!=" => order != Ordering::Equal,
            ">" => order == Ordering::Greater,
            "<" => order == Ordering::Less,
            _ => order == Ordering::Equal,
        }
    }

    fn is_any(&self) -> bool {
        self.op == ">="
            && match (Version::parse(&self.version), Version::parse("0")) {
                (Some(left), Some(right)) => left.compare(&right) == Ordering::Equal,
                (None, None) => true,
                (Some(_), None) | (None, Some(_)) => false,
            }
    }

    fn names_prerelease(&self) -> bool {
        Version::parse(&self.version).is_some_and(|version| version.prerelease())
    }

    /// Parses one requirement clause.
    ///
    /// # Errors
    /// Fails on an unknown operator or a version that is not a gem version.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, Error> {
        let trimmed = text.trim();
        let ops = ["~>", ">=", "<=", "!=", ">", "<", "="];
        let (op, rest) = ops
            .iter()
            .find_map(|op| trimmed.strip_prefix(op).map(|rest| (*op, rest)))
            .unwrap_or(("=", trimmed));
        let version = rest.trim();
        if Version::parse(version).is_none() {
            return Err(Error::new(format!("{trimmed:?} is not a gem requirement")));
        }
        Ok(Self {
            op: op.to_owned(),
            version: version.to_owned(),
        })
    }

    fn text(&self) -> String {
        format!("{} {}", self.op, self.version)
    }
}

impl fmt::Debug for Ruby<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ruby")
            .field("manifest", &self.manifest)
            .field("pinned", &self.pinned)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl<'download> Ruby<'download> {
    fn describe(&self, name: &str, found: &Indexed, old: Option<&Lock>) -> Result<Package, Error> {
        let url = gem_url(name, &found.text);
        if let Some(package) = old.and_then(|lock| {
            lock.packages.iter().find(|package| {
                package.name == name
                    && package.version == found.text
                    && matches!(package.archives.as_slice(), &[ref archive] if archive.urls == [url.clone()] && archive.sha256 == found.sha256)
            })
        }) {
            return Ok(Package {
                extra: gem_deps(found),
                ..package.clone()
            });
        }
        let failed = |message: String| Error::new(format!("gem {name} {}: {message}", found.text));
        let bytes = self
            .download
            .bytes(&url)
            .map_err(|error| failed(format!("{url}: {error}")))?;
        let digest = dx_digest::sha256_hex(&bytes);
        if !found.sha256.is_empty() && digest != found.sha256 {
            return Err(failed(format!(
                "{url} has the sha256 {digest}, the index states {}",
                found.sha256
            )));
        }
        let provides =
            gem_provides(name, &bytes).map_err(|error| failed(format!("{url}: {error}")))?;
        Ok(Package {
            archives: vec![Archive {
                sha256: digest,
                urls: vec![url],
                ..Archive::default()
            }],
            deps: found.deps.keys().cloned().collect(),
            dev: false,
            extra: gem_deps(found),
            name: name.to_owned(),
            provides: provides.into_iter().collect(),
            version: found.text.clone(),
        })
    }

    fn index(
        &self,
        name: &str,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<Vec<Indexed>, Error> {
        if let Some(found) = listed.get(name) {
            return Ok(found.clone());
        }
        let url = info_url(name);
        let body = self
            .download
            .bytes(&url)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        let text =
            String::from_utf8(body).map_err(|error| Error::new(format!("{url}: {error}")))?;
        let found = parse_info(name, &text)?;
        drop(listed.insert(name.to_owned(), found.clone()));
        Ok(found)
    }

    /// Builds a resolver from the hub's manifest and state file names.
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec, download: &'download dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            pinned: pinned_ruby(),
            state: spec.state.first().cloned().unwrap_or_default(),
        }
    }

    fn pick(
        &self,
        name: &str,
        requirements: &[Requirement],
        preferred: Option<&str>,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<Indexed, Error> {
        let ruby = Version::parse(&self.pinned).ok_or_else(|| {
            Error::new(format!(
                "the pinned Ruby {:?} is not a version",
                self.pinned
            ))
        })?;
        let prerelease = requirements.iter().any(Requirement::names_prerelease);
        let matches = |entry: &Indexed| {
            (prerelease || !entry.version.prerelease())
                && requirements
                    .iter()
                    .all(|requirement| requirement.allows(&entry.version))
        };
        let runs = |entry: &Indexed| entry.ruby.iter().all(|clause| clause.allows(&ruby));
        let allowed = |entry: &Indexed| entry.platform.is_none() && matches(entry) && runs(entry);
        let versions = self.index(name, listed)?;
        let kept = preferred.and_then(|text| {
            versions
                .iter()
                .find(|entry| entry.text == text && allowed(entry))
        });
        if let Some(found) = kept.or_else(|| {
            versions
                .iter()
                .filter(|entry| allowed(entry))
                .max_by(|left, right| left.version.compare(&right.version))
        }) {
            return Ok(found.clone());
        }
        let wanted_texts: Vec<String> = requirements.iter().map(Requirement::text).collect();
        let wanted = wanted_texts.join(" and ");
        let newest = |entries: &mut dyn Iterator<Item = &Indexed>| {
            entries
                .max_by(|left, right| left.version.compare(&right.version))
                .cloned()
        };
        if let Some(found) = newest(
            &mut versions
                .iter()
                .filter(|entry| entry.platform.is_none() && matches(entry)),
        ) {
            let needs: Vec<String> = found.ruby.iter().map(Requirement::text).collect();
            return Err(Error::new(format!(
                "no version of {name} satisfies {wanted} on the pinned Ruby {}; {name} {} needs ruby {}",
                self.pinned,
                found.text,
                needs.join(" and ")
            )));
        }
        if let Some(found) = newest(&mut versions.iter().filter(|entry| matches(entry))) {
            let platforms: BTreeSet<&str> = versions
                .iter()
                .filter(|entry| entry.text == found.text)
                .filter_map(|entry| entry.platform.as_deref())
                .collect();
            return Err(Error::new(format!(
                "no version of {name} satisfies {wanted} on the ruby platform; {name} {} ships only platform builds ({}), and the gem hub builds every gem from its ruby platform source",
                found.text,
                platforms.into_iter().collect::<Vec<_>>().join(", ")
            )));
        }
        Err(Error::new(format!(
            "no version of {name} satisfies {wanted}"
        )))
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
}

impl Resolver for Ruby<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name));
        let manifest = read(&self.manifest)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = parse_gemfile(&manifest)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let (previous, bundled) = read(&self.state)
            .map(|text| previous_state(&text))
            .unwrap_or_default();
        let mut listed = BTreeMap::new();
        let mut chosen: BTreeMap<String, Indexed> = BTreeMap::new();
        let mut settled = false;
        for _ in 0..ROUNDS {
            let mut wanted: BTreeMap<String, Vec<Requirement>> = root
                .iter()
                .map(|(name, entry)| (name.clone(), entry.requirements.clone()))
                .collect();
            let mut queue: Vec<String> = root.keys().cloned().collect();
            let mut seen = BTreeSet::new();
            while let Some(name) = queue.pop() {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let Some(found) = chosen.get(&name) else {
                    continue;
                };
                for (dep, requirements) in &found.deps {
                    let entry = wanted.entry(dep.clone()).or_default();
                    for requirement in requirements {
                        if !entry.contains(requirement) {
                            entry.push(requirement.clone());
                        }
                    }
                    queue.push(dep.clone());
                }
            }
            let mut next = BTreeMap::new();
            for (name, requirements) in &wanted {
                let preferred = chosen
                    .get(name)
                    .map(|found| found.text.as_str())
                    .or_else(|| previous.get(name).map(String::as_str));
                drop(next.insert(
                    name.clone(),
                    self.pick(name, requirements, preferred, &mut listed)?,
                ));
            }
            let same = next.len() == chosen.len()
                && next.iter().all(|(name, found)| {
                    chosen.get(name).is_some_and(|was| was.text == found.text)
                });
            chosen = next;
            if same {
                settled = true;
                break;
            }
        }
        if !settled {
            return Err(Error::new(format!(
                "{} has no resolution after {ROUNDS} rounds",
                self.manifest
            )));
        }
        let mut packages = BTreeMap::new();
        for (name, found) in &mut chosen {
            let package = self.describe(name, found, old)?;
            if let Some(archive) = package.archives.first() {
                found.sha256.clone_from(&archive.sha256);
            }
            drop(packages.insert(name.clone(), package));
        }
        let mut runtime = BTreeSet::new();
        let mut queue: Vec<String> = root
            .iter()
            .filter(|pair| !pair.1.dev)
            .map(|(name, _)| name.clone())
            .collect();
        while let Some(name) = queue.pop() {
            if runtime.insert(name.clone())
                && let Some(package) = packages.get(&name)
            {
                queue.extend(package.deps.iter().cloned());
            }
        }
        for (name, package) in &mut packages {
            package.dev = !runtime.contains(name);
        }
        fs::write(
            scratch.set().join(&self.state),
            state_text(&root, &chosen, bundled.as_deref()),
        )
        .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: packages.into_values().collect(),
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

impl Version {
    fn bump(&self) -> Self {
        let mut release: Vec<u64> = self
            .0
            .iter()
            .map_while(|segment| match *segment {
                Segment::Number(number) => Some(number),
                Segment::Text(_) => None,
            })
            .collect();
        if release.len() > 1 {
            release.truncate(release.len().saturating_sub(1));
        }
        if let Some(last) = release.last_mut() {
            *last = last.saturating_add(1);
        }
        Self(release.into_iter().map(Segment::Number).collect())
    }

    fn compare(&self, other: &Self) -> Ordering {
        let zero = Segment::Number(0);
        for at in 0..self.0.len().max(other.0.len()) {
            let left = self.0.get(at).unwrap_or(&zero);
            let right = other.0.get(at).unwrap_or(&zero);
            let order = left.cmp(right);
            if order != Ordering::Equal {
                return order;
            }
        }
        Ordering::Equal
    }

    fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if trimmed.is_empty()
            || !trimmed
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '.')
        {
            return None;
        }
        let mut segments = Vec::new();
        let mut run = String::new();
        let flush = |pending: &mut String, parts: &mut Vec<Segment>| -> Option<()> {
            if pending.is_empty() {
                return Some(());
            }
            let segment = if pending.bytes().all(|byte| byte.is_ascii_digit()) {
                Segment::Number(pending.parse().ok()?)
            } else {
                Segment::Text(pending.clone())
            };
            parts.push(segment);
            pending.clear();
            Some(())
        };
        for character in trimmed.chars() {
            let switch = run
                .chars()
                .last()
                .is_some_and(|last| last.is_ascii_digit() != character.is_ascii_digit());
            if character == '.' || switch {
                flush(&mut run, &mut segments)?;
            }
            if character != '.' {
                run.push(character);
            }
        }
        flush(&mut run, &mut segments)?;
        Some(Self(segments))
    }

    fn prerelease(&self) -> bool {
        self.0
            .iter()
            .any(|segment| matches!(segment, Segment::Text(_)))
    }
}

fn check_ruby(rest: &str, failed: &dyn Fn(&str) -> Error) -> Result<(), Error> {
    let pinned = pinned_ruby();
    let version = Version::parse(&pinned)
        .ok_or_else(|| failed(&format!("the pinned Ruby {pinned:?} is not a version")))?;
    for arg in rest.split(',') {
        let Some(clause) = quoted(arg) else { continue };
        let requirement = Requirement::parse(clause).map_err(|error| failed(&error.to_string()))?;
        if !requirement.allows(&version) {
            return Err(failed(&format!(
                "ruby {} does not allow the pinned Ruby {pinned}",
                requirement.text()
            )));
        }
    }
    Ok(())
}

fn gem_deps(found: &Indexed) -> BTreeMap<String, serde_json::Value> {
    if found.deps.is_empty() {
        return BTreeMap::new();
    }
    let deps = found
        .deps
        .iter()
        .map(|(dep, requirements)| {
            let suffix = requirement_suffix(requirements);
            let clauses = suffix
                .strip_prefix(" (")
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or("");
            (dep.clone(), serde_json::Value::from(clauses))
        })
        .collect();
    BTreeMap::from([("gem_deps".to_owned(), serde_json::Value::Object(deps))])
}

fn gem_entry(
    rest: &str,
    groups: &[Vec<String>],
    failed: &dyn Fn(&str) -> Error,
) -> Result<(String, Wanted), Error> {
    let mut args = rest.split(',');
    let name = args
        .next()
        .and_then(quoted)
        .ok_or_else(|| failed("gem has no quoted name"))?;
    let mut requirements = Vec::new();
    let mut own_groups = Vec::new();
    while let Some(arg) = args.next() {
        if let Some(clause) = quoted(arg) {
            requirements
                .push(Requirement::parse(clause).map_err(|error| failed(&error.to_string()))?);
            continue;
        }
        let argument = arg.trim().trim_start_matches(':');
        let (raw_key, value) = argument
            .split_once("=>")
            .or_else(|| argument.split_once(':'))
            .ok_or_else(|| failed(&format!("gem {name} has the argument {argument:?}")))?;
        let key = raw_key.trim();
        match key {
            "group" | "groups" => {
                let mut joined = value.to_owned();
                if joined.contains('[') {
                    while !joined.contains(']') {
                        let Some(next) = args.next() else { break };
                        joined.push(',');
                        joined.push_str(next);
                    }
                }
                own_groups.extend(symbols(&joined));
            }
            "require" | "platforms" | "platform" => {}
            _ => {
                return Err(failed(&format!(
                    "gem {name} uses {key}:, which is not supported; only rubygems.org gems can be locked"
                )));
            }
        }
    }
    if requirements.is_empty() {
        requirements.push(Requirement::parse(">= 0")?);
    }
    let all: Vec<String> = groups
        .iter()
        .flatten()
        .chain(&own_groups)
        .cloned()
        .collect();
    Ok((
        name.to_owned(),
        Wanted {
            dev: is_dev(&all),
            requirements,
        },
    ))
}

fn gem_provides(name: &str, bytes: &[u8]) -> Result<BTreeSet<String>, String> {
    let mut metadata = None;
    let mut data = None;
    dx_archive::visit(
        Cursor::new(bytes),
        dx_archive::Format::Tar,
        GEM_LIMITS,
        |path, _, body| {
            match path {
                "metadata.gz" => {
                    let unzipped = dx_archive::gunzip(body, MEMBER_LIMIT)
                        .map_err(|error| io::Error::other(format!("metadata.gz: {error}")))?;
                    let text = String::from_utf8(unzipped)
                        .map_err(|error| io::Error::other(format!("metadata.gz: {error}")))?;
                    metadata = Some(text);
                }
                "data.tar.gz" => {
                    let mut raw = Vec::new();
                    let _len = body.read_to_end(&mut raw)?;
                    data = Some(raw);
                }
                _ => {}
            }
            Ok(())
        },
    )
    .map_err(|error| error.to_string())?;
    let metadata_text = metadata.ok_or("has no metadata.gz")?;
    let data_bytes = data.ok_or("has no data.tar.gz")?;
    let mut require_paths = Vec::new();
    let lines = metadata_text
        .lines()
        .skip_while(|line| *line != "require_paths:")
        .skip(1);
    for line in lines {
        let Some(item) = line.strip_prefix("- ") else {
            break;
        };
        require_paths.push(
            item.trim()
                .trim_matches(['"', '\''])
                .trim_end_matches('/')
                .to_owned(),
        );
    }
    if require_paths.is_empty() {
        require_paths.push("lib".to_owned());
    }
    let mut relative = Vec::new();
    dx_archive::visit(
        Cursor::new(data_bytes),
        dx_archive::Format::TarGz,
        GEM_LIMITS,
        |path, _, _| {
            for dir in &require_paths {
                if let Some(rest) = path.strip_prefix(&format!("{dir}/")) {
                    relative.push(rest.to_owned());
                }
            }
            Ok(())
        },
    )
    .map_err(|error| format!("data.tar.gz: {error}"))?;
    let files: BTreeSet<&str> = relative
        .iter()
        .filter_map(|rest| rest.strip_suffix(".rb"))
        .collect();
    let mut provides = BTreeSet::new();
    for rest in &relative {
        let candidate = match rest.split_once('/') {
            None => rest.strip_suffix(".rb"),
            Some((top, _)) if files.contains(top) => Some(top),
            Some((top, tail)) => match tail.split_once('/') {
                Some((sub, _)) => Some(nested_root(rest, top, sub)),
                None => tail
                    .strip_suffix(".rb")
                    .map(|stem| nested_root(rest, top, stem)),
            },
        };
        if let Some(root) = candidate.filter(|candidate_name| !candidate_name.is_empty()) {
            provides.extend([root.to_owned()]);
        }
    }
    if provides.is_empty() {
        provides.extend([name.to_owned()]);
    }
    Ok(provides)
}

/// The URL of a gem's download.
#[inline]
#[must_use]
pub fn gem_url(name: &str, version: &str) -> String {
    format!("{BASE}/gems/{name}-{version}.gem")
}

/// The URL of a gem's compact index entry.
#[inline]
#[must_use]
pub fn info_url(name: &str) -> String {
    format!("{BASE}/info/{name}")
}

fn is_dev(groups: &[String]) -> bool {
    !groups.is_empty()
        && groups
            .iter()
            .all(|group| group == "development" || group == "test")
}

/// Reads the gems a Gemfile asks for.
///
/// # Errors
/// Fails on a source other than rubygems.org, on a git, path or gemspec dependency, and on a line it does not read.
#[inline]
pub fn parse_gemfile(text: &str) -> Result<BTreeMap<String, Wanted>, Error> {
    let mut gems = BTreeMap::new();
    let mut groups: Vec<Vec<String>> = Vec::new();
    for (number, raw) in text.lines().enumerate() {
        let failed =
            |message: &str| Error::new(format!("line {}: {message}", number.saturating_add(1)));
        let line = raw.split_once('#').map_or(raw, |(code, _)| code).trim();
        if line.is_empty() {
            continue;
        }
        if line == "end" {
            if groups.pop().is_none() {
                return Err(failed("end without a group"));
            }
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match word {
            "source" => {
                let url = quoted(rest).ok_or_else(|| failed("source is not a quoted URL"))?;
                if url.trim_end_matches('/') != BASE {
                    return Err(failed(&format!("source {url} is not {BASE}")));
                }
            }
            "ruby" => check_ruby(rest, &failed)?,
            "group" => {
                let names = rest
                    .strip_suffix("do")
                    .ok_or_else(|| failed("group without do"))?;
                groups.push(symbols(names));
            }
            "gem" => {
                let (name, wanted) = gem_entry(rest, &groups, &failed)?;
                drop(gems.insert(name, wanted));
            }
            _ => {
                return Err(failed(&format!(
                    "{word} is not supported; only source, ruby, group and gem lines can be locked"
                )));
            }
        }
    }
    if !groups.is_empty() {
        return Err(Error::new("a group has no end"));
    }
    Ok(gems)
}

fn parse_info(name: &str, text: &str) -> Result<Vec<Indexed>, Error> {
    let failed = |line: &str| Error::new(format!("{}: unreadable line {line:?}", info_url(name)));
    let mut versions = Vec::new();
    for line in text.lines().skip_while(|line| *line != "---").skip(1) {
        let (head, tail) = line.split_once('|').ok_or_else(|| failed(line))?;
        let (full, deps) = head.split_once(' ').unwrap_or((head, ""));
        let (version, platform) = match full.split_once('-') {
            Some((version, platform)) => (version, Some(platform.to_owned())),
            None => (full, None),
        };
        let Some(parsed) = Version::parse(version) else {
            continue;
        };
        let mut needs = BTreeMap::new();
        for entry in deps.trim().split(',').filter(|dep| !dep.is_empty()) {
            let (dep, constraint) = entry.split_once(':').ok_or_else(|| failed(line))?;
            let clauses = constraint
                .split('&')
                .map(Requirement::parse)
                .collect::<Result<Vec<_>, _>>()?;
            drop(needs.insert(dep.to_owned(), clauses));
        }
        let field = |key: &str| {
            tail.split(',')
                .find_map(|field| field.strip_prefix(key))
                .unwrap_or_default()
        };
        let sha256 = field("checksum:").to_owned();
        let ruby = field("ruby:")
            .split('&')
            .filter(|clause| !clause.trim().is_empty())
            .map(Requirement::parse)
            .collect::<Result<Vec<_>, _>>()?;
        versions.push(Indexed {
            deps: needs,
            platform,
            ruby,
            sha256,
            text: version.to_owned(),
            version: parsed,
        });
    }
    Ok(versions)
}

/// The Ruby version the rules pin, or an empty string when the pins are unreadable.
#[inline]
#[must_use]
pub fn pinned_ruby() -> String {
    serde_json::from_str::<serde_json::Value>(PINS)
        .ok()
        .and_then(|pins| {
            pins.pointer("/portable_ruby/version")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

fn nested_root<'text>(rest: &'text str, top: &'text str, sub: &str) -> &'text str {
    rest.get(..top.len().saturating_add(1).saturating_add(sub.len()))
        .unwrap_or(top)
}

fn previous_state(text: &str) -> (BTreeMap<String, String>, Option<String>) {
    let mut versions = BTreeMap::new();
    let mut bundled = None;
    let mut section = "";
    for line in text.lines() {
        if !line.starts_with(' ') {
            section = line.trim();
            continue;
        }
        if section == "BUNDLED WITH" {
            bundled = Some(line.trim().to_owned());
            continue;
        }
        if section != "GEM" || line.starts_with("      ") || !line.starts_with("    ") {
            continue;
        }
        if let Some((name, version)) = line
            .trim()
            .strip_suffix(')')
            .and_then(|entry| entry.split_once(" ("))
            && !version.contains('-')
        {
            drop(versions.insert(name.to_owned(), version.to_owned()));
        }
    }
    (versions, bundled)
}

fn quoted(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| {
            let rest = trimmed.strip_prefix('\'')?;
            rest.strip_suffix('\'')
        })?;
    (!inner.contains(['"', '\''])).then_some(inner)
}

fn requirement_suffix(requirements: &[Requirement]) -> String {
    let mut clauses: Vec<String> = requirements
        .iter()
        .filter(|requirement| !requirement.is_any())
        .map(Requirement::text)
        .collect();
    if clauses.is_empty() {
        return String::new();
    }
    clauses.sort();
    clauses.reverse();
    clauses.dedup();
    format!(" ({})", clauses.join(", "))
}

/// Runs the `ruby_lock` subcommand and returns its exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("ruby") else {
        return dx_lock::missing_hub("ruby");
    };
    let spec = Ruby::spec(hub);
    dx_lock::run_process(&spec, &Ruby::new(&spec, &HttpFetch::new()), args)
}

fn state_text(
    root: &BTreeMap<String, Wanted>,
    chosen: &BTreeMap<String, Indexed>,
    bundled: Option<&str>,
) -> String {
    let mut text = format!("GEM\n  remote: {BASE}/\n  specs:\n");
    for (name, found) in chosen {
        writeln!(text, "    {name} ({})", found.text).unwrap_or_default();
        for (dep, requirements) in &found.deps {
            writeln!(text, "      {dep}{}", requirement_suffix(requirements)).unwrap_or_default();
        }
    }
    text.push_str("\nPLATFORMS\n  ruby\n\nDEPENDENCIES\n");
    for (name, wanted) in root {
        writeln!(text, "  {name}{}", requirement_suffix(&wanted.requirements)).unwrap_or_default();
    }
    text.push_str("\nCHECKSUMS\n");
    for (name, found) in chosen {
        writeln!(text, "  {name} ({}) sha256={}", found.text, found.sha256).unwrap_or_default();
    }
    if let Some(version) = bundled {
        write!(text, "\nBUNDLED WITH\n   {version}\n").unwrap_or_default();
    }
    text
}

fn symbols(text: &str) -> Vec<String> {
    text.split(',')
        .map(|item| {
            item.trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim()
                .trim_start_matches(':')
                .trim_matches(['"', '\''])
                .to_owned()
        })
        .filter(|item| !item.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allows(requirement: &str, version: &str) -> bool {
        Requirement::parse(requirement)
            .expect("requirement")
            .allows(&Version::parse(version).expect("version"))
    }

    fn compare(left: &str, right: &str) -> Ordering {
        Version::parse(left)
            .expect("version")
            .compare(&Version::parse(right).expect("version"))
    }

    #[test]
    fn pessimistic_requirements_bump_the_second_to_last_segment() {
        assert!(allows("~> 2.4.1", "2.4.9"));
        assert!(!allows("~> 2.4.1", "2.5.0"));
        assert!(allows("~> 2.3", "2.9"));
        assert!(!allows("~> 2.3", "3.0"));
        assert!(allows("~> 3", "3.9"));
        assert!(!allows("~> 3", "4.0"));
    }

    #[test]
    fn prereleases_sort_before_their_release() {
        assert_eq!(compare("1.0.0.rc1", "1.0.0"), Ordering::Less);
        assert_eq!(compare("1.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare("1.10", "1.9"), Ordering::Greater);
    }

    #[test]
    fn lockfile_clauses_are_sorted_like_bundler() {
        let requirements = vec![
            Requirement::parse("< 2.0").expect("clause"),
            Requirement::parse(">= 1.2.0").expect("clause"),
        ];
        assert_eq!(requirement_suffix(&requirements), " (>= 1.2.0, < 2.0)");
        assert_eq!(
            requirement_suffix(&[Requirement::parse(">= 0").expect("clause")]),
            ""
        );
    }
}
