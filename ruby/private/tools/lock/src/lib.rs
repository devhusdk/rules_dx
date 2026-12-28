extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::fmt::{self, Write as _};
use dx_gemfile::{Gem, Ruby as RubyLine};
use dx_lock::{
    Archive, Download, Error, Lock, Package, Resolution, Resolver, Scratch, Spec, Upgrade,
};
use dx_lockfiles::gemfile_lock;
use std::fs;
use std::io::{self, Cursor, ErrorKind};

pub const BASE: &str = "https://rubygems.org";

const GEM_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 16u32,
    max_entry_bytes: MEMBER_LIMIT,
    max_total_bytes: 256 << 20u32,
};

const GIVEN_AWAY: &str = "given_away";

const MEMBER_LIMIT: u64 = 64 << 20u32;

const PINS: &str = include_str!("../../../../pins.json");

const ROUNDS: usize = 64;

type Previous = (BTreeMap<String, String>, Option<String>);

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
        if let Some(package) = old
            .and_then(|lock| lock.locked(name, &found.text, &url))
            .filter(|package| {
                package
                    .archives
                    .iter()
                    .all(|archive| archive.sha256 == found.sha256)
            })
        {
            let mut provides = package.provides.clone();
            provides.extend(given_away(package));
            return Ok(Package {
                extra: gem_deps(found),
                provides,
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
        let provides = gem_provides(&bytes).map_err(|error| failed(format!("{url}: {error}")))?;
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

    fn previous(&self, scratch: &Scratch) -> Result<Previous, Error> {
        let state = match fs::read_to_string(scratch.set().join(&self.state)) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::new(format!("{}: {error}", self.state))),
        };
        previous_state(&state).map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }

    fn write_state(&self, scratch: &Scratch, text: &str) -> Result<(), Error> {
        dx_atomic_fs::write_scratch(&scratch.set().join(&self.state), text.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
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
        let (previous, bundled) = self.previous(scratch)?;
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
        self.write_state(scratch, &state_text(&root, &chosen, bundled.as_deref()))?;
        Ok(Resolution {
            packages: packages.into_values().collect(),
        })
    }

    #[inline]
    fn upgrade(&self, scratch: &Scratch, upgrade: &Upgrade<'_>) -> Result<(), Error> {
        let (mut kept, bundled) = self.previous(scratch)?;
        kept.retain(|name, _| !upgrade.includes(name));
        self.write_state(scratch, &kept_text(&kept, bundled.as_deref()))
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

fn gem_entry(gem: &Gem, failed: &dyn Fn(&str) -> Error) -> Result<Wanted, Error> {
    let name = &gem.name;
    for option in &gem.options {
        if !matches!(option.key.as_str(), "require" | "platforms" | "platform") {
            return Err(failed(&format!(
                "gem {name} uses {}, which is not supported; only rubygems.org gems can be locked",
                option.key
            )));
        }
    }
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

fn kept_text(versions: &BTreeMap<String, String>, bundled: Option<&str>) -> String {
    let mut text = format!("GEM\n  remote: {BASE}/\n  specs:\n");
    for (name, version) in versions {
        writeln!(text, "    {name} ({version})").unwrap_or_default();
    }
    push_bundled(&mut text, bundled);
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

fn previous_state(text: &str) -> Result<Previous, dx_lockfiles::Error> {
    if text.trim().is_empty() {
        return Ok((BTreeMap::new(), None));
    }
    let lock = gemfile_lock::parse(text)?;
    let versions = lock
        .gems
        .iter()
        .filter(|gem| gem.section == "GEM" && !gem.version.contains('-'))
        .map(|gem| (gem.name.to_owned(), gem.version.to_owned()))
        .collect();
    Ok((versions, lock.bundler.map(str::to_owned)))
}

fn push_bundled(text: &mut String, bundled: Option<&str>) {
    if let Some(version) = bundled {
        write!(text, "\nBUNDLED WITH\n   {version}\n").unwrap_or_default();
    }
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
    push_bundled(&mut text, bundled);
    text
}
