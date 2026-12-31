extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::fmt::{self, Write as _};
use dx_gemfile::{Gem, Ruby as RubyLine};
use dx_lock::{
    Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec, Upgrade,
};
use dx_lockfiles::gemfile_lock;
use dx_platforms::HOST_PLATFORMS;
use std::fs;
use std::io::{self, Cursor, ErrorKind};

pub const BASE: &str = "https://rubygems.org";

const BUNDLER: &str = "bundler";

const DIRECT: &str = "gemfile";

const GEM_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16u32,
    max_entry_bytes: MEMBER_LIMIT,
    max_total_bytes: 256 << 20u32,
};

const GIVEN_AWAY: &str = "given_away";

const MEMBER_LIMIT: u64 = 64 << 20u32;

const PINS: &str = include_str!("../../../../pins.json");

const ROUNDS: usize = 64;

const SOURCE_PLATFORM: &str = "ruby";

type Locked = BTreeMap<String, Vec<Indexed>>;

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

#[derive(Debug, Eq, PartialEq)]
struct Platform<'text> {
    cpu: Option<&'text str>,
    os: &'text str,
    version: Option<&'text str>,
}

#[derive(Debug, Default)]
struct Previous {
    bundled: Vec<String>,
    bundler_checksum: Option<String>,
    platforms: BTreeSet<String>,
    ruby: Vec<String>,
    variants: BTreeSet<(String, String)>,
    versions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Requirement {
    op: String,
    version: String,
}

pub struct Ruby<'download> {
    download: &'download dyn Download,
    manifest: String,
    pinned: String,
    state: String,
}

#[derive(Clone, Debug)]
struct Version(Vec<Segment>);

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Wanted {
    pub dev: bool,
    pub groups: Vec<String>,
    pub options: Vec<String>,
    pub requirements: Vec<Requirement>,
}

impl Indexed {
    fn full_version(&self) -> String {
        self.platform.as_ref().map_or_else(
            || self.text.clone(),
            |platform| format!("{}-{platform}", self.text),
        )
    }

    fn runs(&self, ruby: &Version) -> bool {
        self.ruby.iter().all(|clause| clause.allows(ruby))
    }
}

impl<'text> Platform<'text> {
    fn libc(&self) -> Option<&'text str> {
        let version = self.version?;
        let bare = version.strip_prefix("gnu").unwrap_or(version);
        let name = bare
            .strip_suffix("eabihf")
            .or_else(|| bare.strip_suffix("eabi"))
            .unwrap_or(bare);
        (!name.is_empty()).then_some(name)
    }

    fn parse(text: &'text str) -> Self {
        let (cpu, system) = text
            .split_once('-')
            .map_or((None, text), |(cpu, system)| (Some(cpu), system));
        let split = system
            .find(|character: char| !character.is_ascii_alphabetic())
            .unwrap_or(system.len());
        let (os, rest) = system.split_at(split);
        let version = rest.trim_start_matches(['-', '_']);
        Self {
            cpu: cpu.map(|name| match name {
                "i386" | "i486" | "i586" | "i686" => "x86",
                other => other,
            }),
            os,
            version: (!version.is_empty()).then_some(version),
        }
    }

    fn runs_on(&self, host: &Self) -> bool {
        let is_universal = |cpu: Option<&str>| cpu == Some("universal");
        if self.os != host.os {
            return false;
        }
        if self.os == "mingw" && (is_universal(self.cpu) || is_universal(host.cpu)) {
            return true;
        }
        let is_any = |cpu: Option<&str>| cpu.is_none() || is_universal(cpu);
        let same_cpu = is_any(self.cpu)
            || is_any(host.cpu)
            || self.cpu == host.cpu
            || (self.cpu == Some("arm") && host.cpu.is_some_and(|cpu| cpu.starts_with("armv")));
        let same_version = if self.os == "linux" {
            self.libc() == host.libc()
                || (self.version.is_none()
                    && matches!(host.version, Some("musl" | "musleabi" | "musleabihf")))
        } else {
            self.version.is_none() || host.version.is_none() || self.version == host.version
        };
        same_cpu && same_version
    }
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
    fn admits(
        &self,
        found: &Indexed,
        locked: &mut Locked,
        previous: &Previous,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<bool, Error> {
        for (dep, requirements) in &found.deps {
            if let Some(entry) = locked.get(dep).and_then(|entries| entries.first()) {
                if !requirements
                    .iter()
                    .all(|requirement| requirement.allows(&entry.version))
                {
                    return Ok(false);
                }
                continue;
            }
            drop(self.index(dep, listed)?);
            let preferred = previous.versions.get(dep).map(String::as_str);
            let Ok(source) = self.pick(dep, requirements, preferred, listed) else {
                return Ok(false);
            };
            let entries = self.entries(dep, &source, listed)?;
            drop(locked.insert(dep.clone(), entries));
            if !self.admits(&source, locked, previous, listed)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn describe(
        &self,
        name: &str,
        found: &Indexed,
        builds: &[(&str, Indexed)],
        known: Option<&Lock>,
    ) -> Result<Package, Error> {
        let mut archives = gem_archives(name, builds);
        if let Some(package) = known
            .into_iter()
            .flat_map(|lock| &lock.packages)
            .find(|package| {
                package.name == name
                    && package.version == found.text
                    && same_archives(&package.archives, &archives)
            })
        {
            let mut provides = package.provides.clone();
            provides.extend(given_away(package));
            return Ok(Package {
                extra: gem_extra(found, builds),
                provides,
                ..package.clone()
            });
        }
        let failed = |message: String| Error::new(format!("gem {name} {}: {message}", found.text));
        let mut provides = None;
        for archive in &mut archives {
            if provides.is_some() && !archive.sha256.is_empty() {
                continue;
            }
            let url = archive.urls.join("");
            let bytes = self
                .download
                .bytes(&url)
                .map_err(|error| failed(format!("{url}: {error}")))?;
            let digest = dx_digest::sha256_hex(&bytes);
            if !archive.sha256.is_empty() && digest != archive.sha256 {
                return Err(failed(format!(
                    "{url} has the sha256 {digest}, the index states {}",
                    archive.sha256
                )));
            }
            archive.sha256 = digest;
            if provides.is_none() {
                provides =
                    Some(gem_provides(&bytes).map_err(|error| failed(format!("{url}: {error}")))?);
            }
        }
        Ok(Package {
            archives,
            deps: found.deps.keys().cloned().collect(),
            dev: false,
            extra: gem_extra(found, builds),
            name: name.to_owned(),
            provides: provides.unwrap_or_default().into_iter().collect(),
            version: found.text.clone(),
        })
    }

    fn builds(
        &self,
        name: &str,
        found: &Indexed,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<Vec<(&'static str, Indexed)>, Error> {
        if found.platform.is_none() {
            return Ok(vec![("", found.clone())]);
        }
        let ruby = self.pinned_version()?;
        let mut versions = self.index(name, listed)?;
        versions.retain(|entry| entry.text == found.text && entry.runs(&ruby));
        let builds = host_builds(&versions);
        if builds.iter().any(|(_, build)| build.deps != found.deps) {
            return Err(Error::new(format!(
                "{name} {} ships only platform builds, and they need different gems",
                found.text
            )));
        }
        Ok(builds)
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
        let ruby = self.pinned_version()?;
        let prerelease = requirements.iter().any(Requirement::names_prerelease);
        let matches = |entry: &Indexed| {
            (prerelease || !entry.version.prerelease())
                && requirements
                    .iter()
                    .all(|requirement| requirement.allows(&entry.version))
        };
        let versions = self.index(name, listed)?;
        let sources: BTreeSet<&str> = versions
            .iter()
            .filter(|entry| entry.platform.is_none())
            .map(|entry| entry.text.as_str())
            .collect();
        let buildable = |entry: &Indexed| {
            entry.platform.is_none()
                || (!sources.contains(entry.text.as_str())
                    && !host_builds(core::slice::from_ref(entry)).is_empty())
        };
        let allowed = |entry: &Indexed| buildable(entry) && matches(entry) && entry.runs(&ruby);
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
                .filter(|entry| buildable(entry) && matches(entry)),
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
                "no version of {name} satisfies {wanted} on a platform dx supports; {name} {} ships only platform builds ({})",
                found.text,
                platforms.into_iter().collect::<Vec<_>>().join(", ")
            )));
        }
        Err(Error::new(format!(
            "no version of {name} satisfies {wanted}"
        )))
    }

    fn pinned_version(&self) -> Result<Version, Error> {
        Version::parse(&self.pinned).ok_or_else(|| {
            Error::new(format!(
                "the pinned Ruby {:?} is not a version",
                self.pinned
            ))
        })
    }

    fn previous(&self, state: &str) -> Result<Previous, Error> {
        previous_state(state).map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }

    fn read_state(&self, scratch: &Scratch) -> Result<String, Error> {
        match fs::read_to_string(scratch.set().join(&self.state)) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(Error::new(format!("{}: {error}", self.state))),
        }
    }

    fn variants(
        &self,
        name: &str,
        version: &str,
        previous: &Previous,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<Vec<Indexed>, Error> {
        let mut built = self.index(name, listed)?;
        if !built
            .iter()
            .any(|entry| entry.text == version && entry.platform.is_none())
        {
            return Ok(Vec::new());
        }
        built.retain(|entry| entry.text == version && entry.platform.is_some());
        if previous.versions.get(name).map(String::as_str) == Some(version) {
            built.retain(|entry| {
                previous
                    .variants
                    .contains(&(name.to_owned(), entry.full_version()))
            });
        } else {
            let ruby = self.pinned_version()?;
            built.retain(|entry| entry.runs(&ruby));
            let wanted: BTreeSet<String> = previous
                .platforms
                .iter()
                .flat_map(|host| platforms_for(host, &built))
                .collect();
            built.retain(|entry| {
                entry
                    .platform
                    .as_ref()
                    .is_some_and(|platform| wanted.contains(platform))
            });
        }
        built.sort_by(|left, right| left.platform.cmp(&right.platform));
        Ok(built)
    }

    fn entries(
        &self,
        name: &str,
        found: &Indexed,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<Vec<Indexed>, Error> {
        let mut entries: Vec<Indexed> = self
            .builds(name, found, listed)?
            .into_iter()
            .map(|(_, build)| build)
            .collect();
        entries.sort_by(|left, right| left.platform.cmp(&right.platform));
        entries.dedup_by(|left, right| left.platform == right.platform);
        Ok(entries)
    }

    fn with_variants(
        &self,
        chosen: &BTreeMap<String, Indexed>,
        previous: &mut Previous,
        listed: &mut BTreeMap<String, Vec<Indexed>>,
    ) -> Result<Locked, Error> {
        let mut locked = Locked::new();
        for (name, found) in chosen {
            let entries = self.entries(name, found, listed)?;
            previous
                .platforms
                .extend(entries.iter().filter_map(|entry| entry.platform.clone()));
            drop(locked.insert(name.clone(), entries));
        }
        let mut queue: Vec<(String, String)> = chosen
            .iter()
            .map(|(name, found)| (name.clone(), found.text.clone()))
            .collect();
        while let Some((name, version)) = queue.pop() {
            for variant in self.variants(&name, &version, previous, listed)? {
                let mut grown = locked.clone();
                if !self.admits(&variant, &mut grown, previous, listed)? {
                    continue;
                }
                for (dep, entries) in &grown {
                    if !locked.contains_key(dep) {
                        queue.extend(
                            entries
                                .iter()
                                .map(|entry| (dep.clone(), entry.text.clone())),
                        );
                    }
                }
                grown.entry(name.clone()).or_default().push(variant);
                locked = grown;
            }
        }
        Ok(locked)
    }

    fn write_state(&self, scratch: &Scratch, text: &str) -> Result<(), Error> {
        dx_atomic_fs::write_scratch(&scratch.set().join(&self.state), text.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }
}

impl Resolver for Ruby<'_> {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name));
        let manifest = read(&self.manifest)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let root = parse_gemfile(&manifest)
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let mut previous = self.previous(&self.read_state(scratch)?)?;
        let old_bundler = old
            .into_iter()
            .flat_map(|lock| &lock.packages)
            .find(|package| package.name == BUNDLER)
            .map(|package| package.version.as_str());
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
                    .or_else(|| previous.versions.get(name).map(String::as_str))
                    .or_else(|| old_bundler.filter(|_| name == BUNDLER));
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
        let mut locked = self.with_variants(&chosen, &mut previous, &mut listed)?;
        let mut packages = BTreeMap::new();
        for (name, found) in &chosen {
            let mut builds = self.builds(name, found, &mut listed)?;
            if found.platform.is_none() {
                builds.extend(platform_builds(&locked, name));
            }
            let mut package = self.describe(name, found, &builds, known)?;
            if let Some(wanted) = root.get(name) {
                drop(package.extra.insert(DIRECT.to_owned(), declaration(wanted)));
            }
            if found.platform.is_none()
                && let Some(archive) = package.archives.first()
            {
                record_source_checksum(&mut locked, name, &archive.sha256);
            }
            drop(packages.insert(name.clone(), package));
        }
        name_umbrella_gems(&mut packages, &root);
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
        self.write_state(scratch, &state_text(&root, &locked, previous))?;
        Ok(Resolution {
            packages: packages.into_values().collect(),
        })
    }

    #[inline]
    fn upgrade(&self, scratch: &Scratch, upgrade: &Upgrade<'_>) -> Result<(), Error> {
        let state = self.read_state(scratch)?;
        drop(self.previous(&state)?);
        self.write_state(scratch, &kept_text(&state, upgrade))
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

fn check_ruby(line: &RubyLine, failed: &dyn Fn(&str) -> Error) -> Result<(), Error> {
    let pinned = pinned_ruby();
    let version = Version::parse(&pinned)
        .ok_or_else(|| failed(&format!("the pinned Ruby {pinned:?} is not a version")))?;
    for clause in &line.requirements {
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

fn gem_archives(name: &str, builds: &[(&str, Indexed)]) -> Vec<Archive> {
    builds
        .iter()
        .map(|(host, build)| Archive {
            platform: (*host).to_owned(),
            sha256: build.sha256.clone(),
            urls: vec![gem_url(name, &build.full_version())],
            ..Archive::default()
        })
        .collect()
}

fn dep_clauses(found: &Indexed) -> serde_json::Value {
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
    serde_json::Value::Object(deps)
}

fn gem_extra(found: &Indexed, builds: &[(&str, Indexed)]) -> BTreeMap<String, serde_json::Value> {
    let mut extra = BTreeMap::new();
    if !found.deps.is_empty() {
        drop(extra.insert("gem_deps".to_owned(), dep_clauses(found)));
    }
    let platform_deps: serde_json::Map<String, serde_json::Value> = builds
        .iter()
        .filter(|(_, build)| build.deps != found.deps)
        .map(|(host, build)| ((*host).to_owned(), dep_clauses(build)))
        .collect();
    if !platform_deps.is_empty() {
        drop(extra.insert(
            "gem_platform_deps".to_owned(),
            serde_json::Value::Object(platform_deps),
        ));
    }
    extra
}

fn declaration(wanted: &Wanted) -> serde_json::Value {
    let mut declared = serde_json::Map::new();
    for (key, values) in [("groups", &wanted.groups), ("options", &wanted.options)] {
        if !values.is_empty() {
            drop(declared.insert(key.to_owned(), values.clone().into()));
        }
    }
    serde_json::Value::Object(declared)
}

fn gem_entry(gem: &Gem, failed: &dyn Fn(&str) -> Error) -> Result<Wanted, Error> {
    let mut requirements = gem
        .requirements
        .iter()
        .map(|clause| Requirement::parse(clause))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| failed(&error.to_string()))?;
    if requirements.is_empty() {
        requirements.push(Requirement::parse(">= 0")?);
    }
    Ok(Wanted {
        groups: gem.groups.clone(),
        options: gem
            .options
            .iter()
            .map(|option| option.written.clone())
            .collect(),
        dev: gem
            .shared_groups()
            .iter()
            .all(|group| matches!(group.as_str(), "dev" | "test")),
        requirements,
    })
}

fn gem_provides(bytes: &[u8]) -> Result<BTreeSet<String>, String> {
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
    Ok(provides)
}

#[inline]
#[must_use]
pub fn gem_url(name: &str, version: &str) -> String {
    format!("{BASE}/gems/{name}-{version}.gem")
}

#[inline]
#[must_use]
pub fn info_url(name: &str) -> String {
    format!("{BASE}/info/{name}")
}

#[inline]
pub fn parse_gemfile(text: &str) -> Result<BTreeMap<String, Wanted>, Error> {
    let contents = dx_gemfile::parse(text).map_err(|error| Error::new(error.to_string()))?;
    let failed = |line: usize, message: &str| Error::new(format!("line {line}: {message}"));
    for source in &contents.sources {
        if source.url.trim_end_matches('/') != BASE {
            return Err(failed(
                source.line,
                &format!("source {} is not {BASE}", source.url),
            ));
        }
    }
    if let Some(ruby) = &contents.ruby {
        check_ruby(ruby, &|message| failed(ruby.line, message))?;
    }
    contents
        .gems
        .into_iter()
        .map(|gem| {
            let wanted = gem_entry(&gem, &|message| failed(gem.line, message))?;
            Ok((gem.name, wanted))
        })
        .collect()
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

fn host_builds(built: &[Indexed]) -> Vec<(&'static str, Indexed)> {
    HOST_PLATFORMS
        .iter()
        .filter_map(|&host| {
            let platform = platforms_for(&gem_platform(host)?, built).pop()?;
            let entry = built
                .iter()
                .find(|entry| entry.platform.as_deref() == Some(platform.as_str()))?;
            Some((host, entry.clone()))
        })
        .collect()
}

fn gem_platform(host: &str) -> Option<String> {
    let (os, cpu) = host.split_once('_')?;
    Some(match (os, cpu) {
        ("linux", "arm64") => "aarch64-linux".to_owned(),
        ("macos", _) => format!("{cpu}-darwin"),
        ("windows", "x86_64") => "x64-mingw-ucrt".to_owned(),
        ("windows", "arm64") => "aarch64-mingw-ucrt".to_owned(),
        _ => format!("{cpu}-{os}"),
    })
}

fn platform_builds(locked: &Locked, name: &str) -> Vec<(&'static str, Indexed)> {
    let variants: Vec<Indexed> = locked
        .get(name)
        .into_iter()
        .flatten()
        .filter(|entry| entry.platform.is_some())
        .cloned()
        .collect();
    host_builds(&variants)
}

fn record_source_checksum(locked: &mut Locked, name: &str, sha256: &str) {
    for entry in locked.get_mut(name).into_iter().flatten() {
        if entry.platform.is_none() {
            sha256.clone_into(&mut entry.sha256);
        }
    }
}

fn kept_text(state: &str, upgrade: &Upgrade<'_>) -> String {
    let mut text = String::new();
    let mut is_upgraded = false;
    for line in state.lines() {
        match line.len().saturating_sub(line.trim_start().len()) {
            4 => {
                is_upgraded = line
                    .split_whitespace()
                    .next()
                    .is_some_and(|name| upgrade.includes(name));
            }
            6 => {}
            _ => is_upgraded = false,
        }
        if !is_upgraded {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

fn given_away(package: &Package) -> Vec<String> {
    package
        .extra
        .get(GIVEN_AWAY)
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

fn name_umbrella_gems(
    packages: &mut BTreeMap<String, Package>,
    declared: &BTreeMap<String, Wanted>,
) {
    let provided: BTreeSet<String> = packages
        .values()
        .flat_map(|package| package.provides.iter().cloned())
        .collect();
    let names: Vec<String> = packages.keys().cloned().collect();
    for name in names {
        let Some(umbrella) = packages.get(&name) else {
            continue;
        };
        if umbrella.provides.iter().any(|root| *root != name) {
            continue;
        }
        let owners: Vec<String> = umbrella
            .deps
            .iter()
            .filter(|dep| **dep != name)
            .filter(|dep| {
                packages
                    .get(*dep)
                    .is_some_and(|package| package.provides.contains(&name))
            })
            .cloned()
            .collect();
        let takes = if owners.is_empty() {
            !umbrella.provides.is_empty() || !provided.contains(&name)
        } else {
            declared.contains_key(&name)
        };
        if takes {
            for owner in &owners {
                if let Some(package) = packages.get_mut(owner) {
                    package.provides.retain(|root| *root != name);
                    let mut given = given_away(package);
                    given.push(name.clone());
                    drop(
                        package
                            .extra
                            .insert(GIVEN_AWAY.to_owned(), serde_json::Value::from(given)),
                    );
                }
            }
        }
        if let Some(package) = packages.get_mut(&name) {
            package.provides = if takes { vec![name] } else { Vec::new() };
        }
    }
}

fn nested_root<'text>(rest: &'text str, top: &'text str, sub: &str) -> &'text str {
    rest.get(..top.len().saturating_add(1).saturating_add(sub.len()))
        .unwrap_or(top)
}

fn platforms_for(host: &str, built: &[Indexed]) -> Vec<String> {
    let target = Platform::parse(host);
    let runnable: Vec<&str> = built
        .iter()
        .filter_map(|entry| entry.platform.as_deref())
        .filter(|platform| Platform::parse(platform).runs_on(&target))
        .collect();
    let exact = runnable
        .iter()
        .find(|platform| Platform::parse(platform) == target);
    exact.map_or_else(
        || {
            runnable
                .iter()
                .map(|&platform| platform.to_owned())
                .collect()
        },
        |&platform| vec![platform.to_owned()],
    )
}

fn previous_state(text: &str) -> Result<Previous, dx_lockfiles::Error> {
    if text.trim().is_empty() {
        return Ok(Previous {
            platforms: HOST_PLATFORMS
                .iter()
                .filter_map(|&host| gem_platform(host))
                .collect(),
            ..Previous::default()
        });
    }
    let mut previous = Previous {
        bundled: section(text, "BUNDLED WITH"),
        bundler_checksum: section(text, "CHECKSUMS")
            .into_iter()
            .find(|line| line.split_whitespace().next() == Some(BUNDLER)),
        platforms: section(text, "PLATFORMS")
            .iter()
            .map(|line| line.trim().to_owned())
            .collect(),
        ruby: section(text, "RUBY VERSION"),
        ..Previous::default()
    };
    for gem in gemfile_lock::parse(text)?.gems {
        if gem.section != "GEM" {
            continue;
        }
        let name = gem.name.to_owned();
        if let Some((version, _)) = gem.version.split_once('-') {
            let _version = previous
                .versions
                .entry(name.clone())
                .or_insert_with(|| version.to_owned());
            let _new = previous.variants.insert((name, gem.version.to_owned()));
        } else {
            drop(previous.versions.insert(name, gem.version.to_owned()));
        }
    }
    Ok(previous)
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

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("ruby", Spec::from, args, |_, spec, http| {
        Box::new(Ruby::new(spec, http))
    })
}

fn same_archives(locked: &[Archive], wanted: &[Archive]) -> bool {
    locked.len() == wanted.len()
        && wanted.iter().all(|want| {
            locked.iter().any(|have| {
                have.platform == want.platform
                    && have.urls == want.urls
                    && (want.sha256.is_empty() || have.sha256 == want.sha256)
            })
        })
}

fn section(text: &str, title: &str) -> Vec<String> {
    text.lines()
        .skip_while(|line| line.trim_end() != title)
        .skip(1)
        .take_while(|line| line.starts_with(' '))
        .map(|line| line.trim_end().to_owned())
        .collect()
}

fn state_text(root: &BTreeMap<String, Wanted>, locked: &Locked, previous: Previous) -> String {
    let mut text = format!("GEM\n  remote: {BASE}/\n  specs:\n");
    let mut checksums: BTreeSet<String> = previous.bundler_checksum.into_iter().collect();
    for (name, entries) in locked.iter().filter(|pair| pair.0 != BUNDLER) {
        for found in entries {
            let version = found.full_version();
            writeln!(text, "    {name} ({version})").unwrap_or_default();
            for (dep, requirements) in &found.deps {
                writeln!(text, "      {dep}{}", requirement_suffix(requirements))
                    .unwrap_or_default();
            }
            let _new = checksums.insert(format!("  {name} ({version}) sha256={}", found.sha256));
        }
    }
    let mut platforms = previous.platforms;
    let _new = platforms.insert(SOURCE_PLATFORM.to_owned());
    text.push_str("\nPLATFORMS\n");
    for platform in platforms {
        writeln!(text, "  {platform}").unwrap_or_default();
    }
    text.push_str("\nDEPENDENCIES\n");
    for (name, wanted) in root {
        writeln!(text, "  {name}{}", requirement_suffix(&wanted.requirements)).unwrap_or_default();
    }
    text.push_str("\nCHECKSUMS\n");
    for checksum in checksums {
        writeln!(text, "{checksum}").unwrap_or_default();
    }
    for (title, lines) in [
        ("RUBY VERSION", previous.ruby),
        ("BUNDLED WITH", previous.bundled),
    ] {
        if !lines.is_empty() {
            writeln!(text, "\n{title}\n{}", lines.join("\n")).unwrap_or_default();
        }
    }
    text
}
