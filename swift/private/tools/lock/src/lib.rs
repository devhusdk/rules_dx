use core::fmt;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use dx_lock::{
    Archive, Download, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
};
use dx_lockfiles::package_resolved;
use dx_semver::Version;
use serde_json::{Map, Value, json};

const RESOURCES: &str = "swift_resources";

pub struct Swift<'a> {
    download: &'a dyn Download,
    manifest: String,
    state: String,
    binary: PathBuf,
}

impl fmt::Debug for Swift<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Swift")
            .field("manifest", &self.manifest)
            .field("state", &self.state)
            .field("binary", &self.binary)
            .finish_non_exhaustive()
    }
}

struct Pin {
    identity: String,
    strip_prefix: String,
    traits: Option<BTreeSet<String>>,
    url: String,
    version: String,
}

struct Described {
    pin: Pin,
    products: BTreeMap<String, Vec<String>>,
    settings: BTreeMap<String, Map<String, Value>>,
    resources: BTreeMap<String, Map<String, Value>>,
    sha256: String,
    standards: [(&'static str, Value); 2],
    targets: BTreeMap<String, Value>,
    traits: TraitManifest,
}

struct Fetched {
    dumped: Value,
    package: PathBuf,
    sha256: String,
}

enum Source<'l> {
    Fetched(Fetched),
    Kept(&'l Package),
}

impl Pin {
    fn failed(&self, message: &str) -> Error {
        Error::new(format!("pin {}: {message}", self.identity))
    }
}

const PLATFORMS: [&str; 4] = ["ios", "linux", "macos", "windows"];
const CONFIGURATIONS: [&str; 2] = ["debug", "release"];
const DEFAULT_TRAITS: &str = "default";
const REQUESTS: &str = "swift_requests";
const DECLARED: &str = "swift_declared_traits";
const LANGUAGE_MODES: [&str; 4] = ["4", "4.2", "5", "6"];

#[derive(Default)]
struct Settings {
    cxx_interoperability: bool,
    default_isolation: Option<String>,
    defines: Vec<String>,
    experimental_features: Vec<String>,
    header_paths: Vec<String>,
    language_mode: Option<&'static str>,
    linkopts: Vec<String>,
    strict_memory_safety: bool,
    unsafe_flags: Vec<String>,
    upcoming_features: Vec<String>,
}

impl<'a> Swift<'a> {
    fn api(&self, url: &str) -> Result<Value, Error> {
        let bytes = self.download.bytes(url).map_err(|error| {
            let message = format!("{url}: {error}");
            if error.is_missing() {
                Error::missing(message)
            } else {
                Error::new(message)
            }
        })?;
        serde_json::from_slice(&bytes).map_err(|error| Error::new(format!("{url}: {error}")))
    }

    fn tag(&self, owner: &str, repo: &str, version: &str) -> Result<Value, Error> {
        for tag in [version.to_owned(), format!("v{version}")] {
            let url = format!("https://api.github.com/repos/{owner}/{repo}/git/ref/tags/{tag}");
            match self.api(&url) {
                Err(error) if error.is_missing() => {}
                Err(error) => return Err(error),
                Ok(reference) => {
                    return reference
                        .get("object")
                        .cloned()
                        .ok_or_else(|| Error::new(format!("{url} has no object")));
                }
            }
        }
        Err(Error::new(format!(
            "https://github.com/{owner}/{repo} has no tag {version} or v{version}"
        )))
    }

    fn fetch(&self, scratch: &Scratch, pin: &Pin) -> Result<Fetched, Error> {
        let identity = &pin.identity;
        let failed = |message: String| pin.failed(&message);
        let bytes = self
            .download
            .bytes(&pin.url)
            .map_err(|error| failed(format!("{}: {error}", pin.url)))?;
        let sha256 = dx_digest::sha256_hex(&bytes);
        let root = scratch.tmp().join(identity);
        std::fs::create_dir_all(&root).map_err(|error| failed(error.to_string()))?;
        let source = root.join("source");
        let _extracted = dx_archive::extract_bytes(
            &bytes,
            dx_archive::Format::TarGz,
            &source,
            dx_archive::Limits::default(),
        )
        .map_err(|error| failed(error.to_string()))?;
        let package = source.join(&pin.strip_prefix);
        let dumped = self
            .package_json(scratch, &package, &["dump-package"])
            .map_err(failed)?;
        Ok(Fetched {
            dumped,
            package,
            sha256,
        })
    }

    fn describe(
        &self,
        scratch: &Scratch,
        pin: Pin,
        manifest: TraitManifest,
        fetched: Fetched,
    ) -> Result<Described, Error> {
        let Fetched {
            dumped,
            package,
            sha256,
        } = fetched;
        let failed = |message: String| pin.failed(&message);
        let traits = manifest.enabled(pin.traits.as_ref()).map_err(failed)?;
        let list = Vec::from_iter(traits.iter().map(String::as_str)).join(",");
        let mut args = Vec::new();
        if !list.is_empty() {
            args.extend(["--traits", &list]);
        } else if pin.traits.is_some() {
            args.push("--disable-default-traits");
        }
        args.extend(["describe", "--type", "json"]);
        let described = self
            .package_json(scratch, &package, &args)
            .map_err(failed)?;
        let (products, targets) = library_targets(&described).map_err(failed)?;
        let root = std::fs::canonicalize(&package).map_err(|error| failed(error.to_string()))?;
        let mut recorded = BTreeMap::new();
        for (name, target) in &targets {
            if target["module_type"] != "SwiftTarget" {
                continue;
            }
            let fields = resources(target, &root).map_err(failed)?;
            if !fields.is_empty() {
                recorded.extend([(name.clone(), fields)]);
            }
        }
        let mut settings = target_settings(&dumped, &targets, &traits).map_err(failed)?;
        for fields in settings.values_mut() {
            let Some(include) = fields.get("include").and_then(Value::as_str) else {
                continue;
            };
            let module_map = joined(include, "module.modulemap");
            if package.join(&module_map).is_file() {
                fields.extend([("module_map".to_owned(), json!(module_map))]);
            }
        }
        Ok(Described {
            pin,
            products,
            resources: recorded,
            settings,
            sha256,
            standards: [
                ("swift_c_standard", "cLanguageStandard"),
                ("swift_cxx_standard", "cxxLanguageStandard"),
            ]
            .map(|(key, declared)| (key, dumped.get(declared).cloned().unwrap_or_default())),
            targets,
            traits: manifest,
        })
    }

    #[must_use]
    #[inline]
    pub fn new(swift: PathBuf, spec: &Spec, download: &'a dyn Download) -> Self {
        Self {
            download,
            manifest: spec.manifest.first().cloned().unwrap_or_default(),
            state: spec.state.first().cloned().unwrap_or_default(),
            binary: swift,
        }
    }

    fn package_json(
        &self,
        scratch: &Scratch,
        package: &std::path::Path,
        args: &[&str],
    ) -> Result<Value, String> {
        let mut swift = scratch.command(&self.binary);
        let stdout = Scratch::run(
            swift
                .arg("package")
                .arg("--disable-sandbox")
                .args(args)
                .current_dir(package),
            RESOLVER_TIMEOUT,
        )
        .map_err(|error| error.to_string())?;
        serde_json::from_slice(&stdout).map_err(|error| error.to_string())
    }

    fn pins(&self, scratch: &Scratch) -> Result<(TraitManifest, Vec<Pin>), Error> {
        let dumped = self
            .package_json(scratch, scratch.set(), &["dump-package"])
            .map_err(|message| Error::new(format!("{}: {message}", self.manifest)))?;
        let root = TraitManifest::read(&dumped)
            .map_err(|message| Error::new(format!("{}: {message}", self.manifest)))?;
        let path = scratch.set().join(&self.state);
        if !path.exists() {
            self.write_state(scratch, &dumped)?;
        }
        let mut pins = self.read_state(&path)?;
        if let Some(problem) = unmet_dependency(&dumped, &pins) {
            self.write_state(scratch, &dumped)
                .map_err(|error| Error::new(format!("{}: {problem}; {error}", self.state)))?;
            pins = self.read_state(&path)?;
        }
        let pins: Result<Vec<Pin>, Error> = pins
            .into_iter()
            .map(|pin| {
                let identity = pin.identity;
                let location = pin.location;
                let Some(revision) = pin.revision else {
                    return Err(Error::new(format!(
                        "pin {identity} is from a registry; only github.com is supported"
                    )));
                };
                let (owner, repo) = github_repository(&location).ok_or_else(|| {
                    Error::new(format!(
                        "pin {identity} is at {location}; only github.com is supported"
                    ))
                })?;
                Ok(Pin {
                    strip_prefix: format!("{repo}-{revision}"),
                    traits: None,
                    identity,
                    url: format!("https://github.com/{owner}/{repo}/archive/{revision}.tar.gz"),
                    version: pin.version.unwrap_or(revision),
                })
            })
            .collect();
        Ok((root, pins?))
    }

    fn read_state(&self, path: &std::path::Path) -> Result<Vec<package_resolved::Pin>, Error> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        package_resolved::pins(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }

    fn write_state(&self, scratch: &Scratch, dumped: &Value) -> Result<(), Error> {
        let text = std::fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let mut pins = BTreeMap::new();
        for Dependency {
            line,
            owner,
            repo,
            url,
            version,
        } in exact_dependencies(&self.manifest, &text, dumped)?
        {
            let at = |message: String| Error::new(format!("{}:{line}: {message}", self.manifest));
            let mut object = self
                .tag(owner, repo, version)
                .map_err(|error| at(error.to_string()))?;
            if object.get("type").and_then(Value::as_str) == Some("tag") {
                let tag = field(&object, "url")
                    .map_err(|error| at(error.to_string()))?
                    .to_owned();
                object = self
                    .api(&tag)
                    .map_err(|error| at(error.to_string()))?
                    .get("object")
                    .cloned()
                    .ok_or_else(|| at(format!("{tag} has no object")))?;
            }
            let revision =
                field(&object, "sha").map_err(|error| at(format!("{url} {version}: {error}")))?;
            pins.extend([(
                repo.to_lowercase(),
                (url.to_owned(), version.to_owned(), revision.to_owned()),
            )]);
        }
        let quoted = |raw: &str| Value::from(raw).to_string();
        let entries: Vec<String> = pins
            .iter()
            .map(|(identity, pin)| {
                let (url, version, revision) = (&pin.0, &pin.1, &pin.2);
                format!(
                    "    {{\n      \"identity\" : {},\n      \"kind\" : \"remoteSourceControl\",\n      \"location\" : {},\n      \"state\" : {{\n        \"revision\" : {},\n        \"version\" : {}\n      }}\n    }}",
                    quoted(identity),
                    quoted(url),
                    quoted(revision),
                    quoted(version)
                )
            })
            .collect();
        let state = format!(
            "{{\n  \"pins\" : [\n{}\n  ],\n  \"version\" : 3\n}}\n",
            entries.join(",\n")
        );
        dx_atomic_fs::write_scratch(&scratch.set().join(&self.state), state.as_bytes())
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))
    }
}

fn unmet_dependency(dumped: &Value, pins: &[package_resolved::Pin]) -> Option<String> {
    elements(dumped.get("dependencies"))
        .iter()
        .filter_map(|dependency| dependency.pointer("/sourceControl/0"))
        .find_map(|source| {
            let identity = source["identity"].as_str()?;
            let Some(pin) = pins.iter().find(|pin| pin.identity == identity) else {
                return Some(format!("{identity} has no pin"));
            };
            (!meets(&source["requirement"], pin)).then(|| {
                let found = [&pin.version, &pin.branch, &pin.revision]
                    .into_iter()
                    .flatten()
                    .next()
                    .map_or("", String::as_str);
                format!("{identity} {found} does not meet the requirement in Package.swift")
            })
        })
}

fn meets(requirement: &Value, pin: &package_resolved::Pin) -> bool {
    let asked = |kind: &str| requirement.pointer(&format!("/{kind}/0"));
    if let Some(exact) = asked("exact") {
        return exact.as_str() == pin.version.as_deref();
    }
    if let Some(branch) = asked("branch") {
        return branch.as_str() == pin.branch.as_deref();
    }
    if let Some(revision) = asked("revision") {
        return revision.as_str() == pin.revision.as_deref();
    }
    let version = |text: Option<&str>| {
        let text = text?;
        Version::parse(text).ok()
    };
    let bound = |key: &str| {
        version(
            asked("range")
                .and_then(|range| range.get(key))
                .and_then(Value::as_str),
        )
    };
    match (
        bound("lowerBound"),
        version(pin.version.as_deref()),
        bound("upperBound"),
    ) {
        (Some(lower), Some(locked), Some(upper)) => lower <= locked && locked < upper,
        _ => false,
    }
}

#[derive(Debug)]
pub struct Dependency<'d> {
    line: usize,
    owner: &'d str,
    repo: &'d str,
    url: &'d str,
    version: &'d str,
}

#[inline]
pub fn exact_dependencies<'d>(
    manifest: &str,
    text: &str,
    dumped: &'d Value,
) -> Result<Vec<Dependency<'d>>, Error> {
    let mut all = Vec::new();
    for dependency in elements(dumped.get("dependencies")) {
        let source = dependency.pointer("/sourceControl/0");
        let url = source
            .and_then(|source| source.pointer("/location/remote/0"))
            .and_then(|location| {
                location
                    .get("urlString")
                    .and_then(Value::as_str)
                    .or_else(|| location.as_str())
            })
            .ok_or_else(|| {
                Error::new(format!(
                    "{manifest}: a dependency is not a source control dependency"
                ))
            })?;
        let line = text
            .lines()
            .position(|line| line.contains(url))
            .map_or(1, |index| index + 1);
        let version = source
            .and_then(|source| source.pointer("/requirement/exact/0"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Error::new(format!(
                    "{manifest}:{line}: {url} is not an exact version requirement; run `dx update --apply <set>` to pick its version, where <set> is the name of the swiftpm.lock tag in MODULE.bazel"
                ))
            })?;
        let (owner, repo) = github_repository(url).ok_or_else(|| {
            Error::new(format!(
                "{manifest}:{line}: {url} is not on github.com; only github.com is supported"
            ))
        })?;
        all.push(Dependency {
            line,
            owner,
            repo,
            url,
            version,
        });
    }
    Ok(all)
}

pub type LibraryTargets = (BTreeMap<String, Vec<String>>, BTreeMap<String, Value>);

impl Resolver for Swift<'_> {
    #[inline]
    fn resolve(
        &self,
        scratch: &Scratch,
        old: Option<&Lock>,
        _known: Option<&Lock>,
    ) -> Result<Resolution, Error> {
        let mut kept = Vec::new();
        let mut described = Vec::new();
        let (root, pins) = self.pins(scratch)?;
        let mut sources = Vec::new();
        let mut manifests = BTreeMap::new();
        for pin in pins {
            let locked = old
                .and_then(|lock| unchanged(lock, &pin))
                .and_then(|package| Some((TraitManifest::locked(package)?, package)));
            let (manifest, source) = if let Some((manifest, package)) = locked {
                (manifest, Source::Kept(package))
            } else {
                let fetched = self.fetch(scratch, &pin)?;
                let manifest =
                    TraitManifest::read(&fetched.dumped).map_err(|error| pin.failed(&error))?;
                (manifest, Source::Fetched(fetched))
            };
            manifests.extend([(pin.identity.clone(), manifest)]);
            sources.push((pin, source));
        }
        let mut requested = requested_traits(&root, &manifests);
        for (mut pin, source) in sources {
            let Some(manifest) = manifests.remove(&pin.identity) else {
                continue;
            };
            pin.traits = requested.remove(&pin.identity);
            let fetched = match source {
                Source::Kept(package) if has_traits(package, &pin) => {
                    kept.push(package.clone());
                    continue;
                }
                Source::Kept(_) => self.fetch(scratch, &pin)?,
                Source::Fetched(fetched) => fetched,
            };
            described.push(self.describe(scratch, pin, manifest, fetched)?);
        }
        let owners = product_owners(&described, &kept);
        check_kept_products(&kept, &owners)?;
        let mut packages = Vec::new();
        for entry in &described {
            packages.push(package_of(entry, &owners)?);
        }
        packages.extend(kept);
        Ok(Resolution { packages })
    }
}

fn field<'v>(value: &'v Value, key: &str) -> Result<&'v str, Error> {
    value[key]
        .as_str()
        .ok_or_else(|| Error::new(format!("{key} is missing")))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn joined(base: &str, relative: &str) -> String {
    let mut segments = Vec::new();
    for segment in base.split('/').chain(relative.split('/')) {
        match segment {
            "" | "." => {}
            ".." => segments.truncate(segments.len().saturating_sub(1)),
            name => segments.push(name),
        }
    }
    if segments.is_empty() {
        ".".to_owned()
    } else {
        segments.join("/")
    }
}

fn github_repository(location: &str) -> Option<(&str, &str)> {
    location
        .strip_prefix("https://github.com/")
        .map(|rest| rest.trim_end_matches('/').trim_end_matches(".git"))
        .and_then(|rest| rest.split_once('/'))
        .filter(|&(owner, repo)| !owner.is_empty() && !repo.is_empty() && !repo.contains('/'))
}

fn elements(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn language_mode(version: &str) -> Option<&'static str> {
    let version = version.strip_suffix(".0").unwrap_or(version);
    LANGUAGE_MODES.into_iter().find(|&mode| mode == version)
}

#[inline]
pub fn package_language_mode(dumped: &Value) -> Result<&'static str, String> {
    let declared = strings(&dumped["swiftLanguageVersions"]);
    if !declared.is_empty() {
        return declared
            .iter()
            .filter_map(|version| language_mode(version))
            .max()
            .ok_or_else(|| {
                format!(
                    "declares the Swift language modes {}; supported are {}",
                    declared.join(", "),
                    LANGUAGE_MODES.join(", ")
                )
            });
    }
    let tools = dumped
        .pointer("/toolsVersion/_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut parts = tools.split('.');
    match (parts.next(), parts.next()) {
        (Some("4"), Some("0" | "1")) => Ok("4"),
        (Some("4"), _) => Ok("4.2"),
        (Some("5"), _) => Ok("5"),
        (Some("6"), _) => Ok("6"),
        _ => Err(format!("has the unsupported tools version {tools:?}")),
    }
}

#[derive(Debug)]
struct Request {
    conditions: Vec<String>,
    name: String,
}

#[derive(Debug)]
pub struct TraitManifest {
    declared: BTreeMap<String, Vec<String>>,
    requests: BTreeMap<String, Vec<Request>>,
}

impl TraitManifest {
    fn applying(&self, enabled: &BTreeSet<String>) -> impl Iterator<Item = (&String, &String)> {
        self.requests.iter().flat_map(|(identity, requests)| {
            requests
                .iter()
                .filter(|request| {
                    request.conditions.is_empty()
                        || request.conditions.iter().any(|name| enabled.contains(name))
                })
                .map(move |request| (identity, &request.name))
        })
    }

    #[inline]
    pub fn enabled(
        &self,
        requested: Option<&BTreeSet<String>>,
    ) -> Result<BTreeSet<String>, String> {
        if self.declared.is_empty() {
            return if requested.is_some_and(BTreeSet::is_empty) {
                Err("declares no traits, so `traits: []` cannot turn any off".to_owned())
            } else {
                Ok(BTreeSet::new())
            };
        }
        if let Some(unknown) = requested
            .into_iter()
            .flatten()
            .find(|name| *name != DEFAULT_TRAITS && !self.declared.contains_key(name.as_str()))
        {
            return Err(format!(
                "has no trait {unknown}; it declares {}",
                Vec::from_iter(self.declared.keys().cloned()).join(", ")
            ));
        }
        Ok(requested.map_or_else(
            || self.expanded(&default_traits()),
            |names| self.expanded(names),
        ))
    }

    fn expanded(&self, requested: &BTreeSet<String>) -> BTreeSet<String> {
        let mut pending: Vec<&str> = requested.iter().map(String::as_str).collect();
        let mut enabled = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if enabled.insert(name.to_owned()) {
                pending.extend(
                    self.declared
                        .get(name)
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                );
            }
        }
        let _default = enabled.remove(DEFAULT_TRAITS);
        enabled
    }

    fn extra(&self) -> Map<String, Value> {
        let requests: Map<String, Value> = self
            .requests
            .iter()
            .map(|(identity, requests)| {
                let named: Vec<Value> = requests
                    .iter()
                    .map(|request| json!({"name": request.name, "traits": request.conditions}))
                    .collect();
                (identity.clone(), json!(named))
            })
            .collect();
        let mut extra = Map::from_iter([(REQUESTS.to_owned(), Value::Object(requests))]);
        if !self.declared.is_empty() {
            extra.extend([(DECLARED.to_owned(), json!(self.declared))]);
        }
        extra
    }

    fn locked(package: &Package) -> Option<Self> {
        let requests = package.extra.get(REQUESTS)?.as_object()?;
        Some(Self {
            declared: package
                .extra
                .get(DECLARED)
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(name, enabled)| (name.clone(), strings(enabled)))
                .collect(),
            requests: requests
                .iter()
                .map(|(identity, named)| (identity.clone(), requests_in(named, "/traits")))
                .collect(),
        })
    }

    #[inline]
    pub fn read(dumped: &Value) -> Result<Self, String> {
        let mut requests: BTreeMap<String, Vec<Request>> = BTreeMap::new();
        for source in elements(dumped.get("dependencies"))
            .iter()
            .filter_map(|dependency| dependency.pointer("/sourceControl/0"))
        {
            let identity = source["identity"]
                .as_str()
                .ok_or("a dependency has no identity")?;
            let named = source.get("traits").map_or_else(
                || {
                    vec![Request {
                        conditions: Vec::new(),
                        name: DEFAULT_TRAITS.to_owned(),
                    }]
                },
                |traits| requests_in(traits, "/condition/traits"),
            );
            requests.extend([(identity.to_owned(), named)]);
        }
        Ok(Self {
            declared: elements(dumped.get("traits"))
                .iter()
                .filter_map(|described| {
                    Some((
                        described["name"].as_str()?.to_owned(),
                        strings(&described["enabledTraits"]),
                    ))
                })
                .collect(),
            requests,
        })
    }
}

fn default_traits() -> BTreeSet<String> {
    BTreeSet::from([DEFAULT_TRAITS.to_owned()])
}

fn requests_in(named: &Value, conditions: &str) -> Vec<Request> {
    elements(Some(named))
        .iter()
        .filter_map(|request| {
            Some(Request {
                conditions: request.pointer(conditions).map(strings).unwrap_or_default(),
                name: request["name"].as_str()?.to_owned(),
            })
        })
        .collect()
}

#[must_use]
#[inline]
pub fn requested_traits(
    root: &TraitManifest,
    packages: &BTreeMap<String, TraitManifest>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut all: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    loop {
        let mut next: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let reached = packages.iter().filter_map(|(identity, package)| {
            Some((package, package.expanded(all.get(identity)?)))
        });
        for (package, enabled) in
            core::iter::once((root, root.expanded(&default_traits()))).chain(reached)
        {
            for identity in package.requests.keys() {
                let _known = next.entry(identity.clone()).or_default();
            }
            for (identity, name) in package.applying(&enabled) {
                let _new = next
                    .entry(identity.clone())
                    .or_default()
                    .insert(name.clone());
            }
        }
        if next == all {
            all.retain(|_, requested| *requested != default_traits());
            return all;
        }
        all = next;
    }
}

fn applies(
    condition: &Value,
    platform: &str,
    configuration: &str,
    traits: &BTreeSet<String>,
) -> bool {
    let platforms = strings(&condition["platformNames"]);
    let wanted = strings(&condition["traits"]);
    (platforms.is_empty() || platforms.iter().any(|name| name == platform))
        && condition["config"]
            .as_str()
            .is_none_or(|config| config == configuration)
        && (wanted.is_empty() || wanted.iter().any(|name| traits.contains(name)))
}

impl Settings {
    fn add(&mut self, tool: &str, kind: &str, value: &Value, platform: &str) -> Result<(), String> {
        let values = value
            .as_str()
            .map_or_else(|| strings(value), |one| vec![one.to_owned()]);
        let first = values.first().map(String::as_str).unwrap_or_default();
        match kind {
            "define" if tool == "swift" => self.defines.extend(
                values
                    .iter()
                    .map(|define| define.split('=').next().unwrap_or_default().to_owned()),
            ),
            "define" => self.defines.extend(values),
            "headerSearchPath" => self.header_paths.extend(values),
            "enableUpcomingFeature" => self.upcoming_features.extend(values),
            "enableExperimentalFeature" => self.experimental_features.extend(values),
            "swiftLanguageMode" => {
                let mode = language_mode(first).ok_or_else(|| {
                    format!(
                        "swiftLanguageMode {first}; supported are {}",
                        LANGUAGE_MODES.join(", ")
                    )
                })?;
                self.language_mode = Some(mode);
            }
            "defaultIsolation" => self.default_isolation = Some(first.to_owned()),
            "linkedLibrary" if platform == "windows" => {
                let library = first.strip_suffix(".lib").unwrap_or(first);
                self.link(format!("-DEFAULTLIB:{library}.lib"));
            }
            "linkedLibrary" => self.link(format!("-l{first}")),
            "linkedFramework" if matches!(platform, "ios" | "macos") => {
                self.link(format!("-Wl,-framework,{first}"));
            }
            "interoperabilityMode" if first == "Cxx" => self.cxx_interoperability = true,
            "strictMemorySafety" => self.strict_memory_safety = true,
            "unsafeFlags" if tool == "linker" => self.linkopts.extend(values),
            "unsafeFlags" => self.unsafe_flags.extend(
                values
                    .into_iter()
                    .filter(|flag| flag != "-warnings-as-errors"),
            ),
            "interoperabilityMode"
            | "linkedFramework"
            | "treatAllWarnings"
            | "treatWarning"
            | "enableWarning"
            | "disableWarning" => {}
            other => return Err(format!("the unknown setting {other}")),
        }
        Ok(())
    }

    fn link(&mut self, flag: String) {
        if !self.linkopts.contains(&flag) {
            self.linkopts.push(flag);
        }
    }

    fn fields(mut self, path: &str, cxx_standard: Option<&str>) -> Map<String, Value> {
        for list in [
            &mut self.defines,
            &mut self.upcoming_features,
            &mut self.experimental_features,
        ] {
            list.sort();
            list.dedup();
        }
        let header_paths = self
            .header_paths
            .iter()
            .map(|header| joined(path, header))
            .collect();
        let mut copts = Vec::new();
        if self.cxx_interoperability {
            copts.push("-cxx-interoperability-mode=default".to_owned());
            if let Some(standard) = cxx_standard {
                copts.extend(["-Xcc".to_owned(), format!("-std={standard}")]);
            }
        }
        if let Some(isolation) = self.default_isolation {
            copts.extend(["-default-isolation".to_owned(), isolation]);
        }
        if self.strict_memory_safety {
            copts.push("-strict-memory-safety".to_owned());
        }
        copts.extend(self.unsafe_flags);
        let lists = [
            ("copts", copts),
            ("defines", self.defines),
            ("experimental_features", self.experimental_features),
            ("header_paths", header_paths),
            ("linkopts", self.linkopts),
            ("upcoming_features", self.upcoming_features),
        ];
        lists
            .into_iter()
            .filter(|(_, list)| !list.is_empty())
            .map(|(key, list)| (key.to_owned(), json!(list)))
            .chain(
                self.language_mode
                    .map(|mode| ("language_mode".to_owned(), json!(mode))),
            )
            .collect()
    }
}

#[inline]
pub fn target_settings(
    dumped: &Value,
    targets: &BTreeMap<String, Value>,
    traits: &BTreeSet<String>,
) -> Result<BTreeMap<String, Map<String, Value>>, String> {
    let cxx_standard = dumped["cxxLanguageStandard"].as_str();
    let mut all = BTreeMap::new();
    for target in elements(dumped.get("targets")) {
        let name = target["name"].as_str().ok_or("a target has no name")?;
        let Some(described) = targets.get(name) else {
            continue;
        };
        let path = field(described, "path").map_err(|error| error.to_string())?;
        let swift = described["module_type"] == "SwiftTarget";
        let mut settings = Vec::new();
        for setting in elements(target.get("settings")) {
            let tool = setting["tool"].as_str().unwrap_or_default();
            let (kind, value) = setting["kind"]
                .as_object()
                .and_then(|kind| kind.iter().next())
                .ok_or_else(|| format!("target {name} has a setting with no kind"))?;
            if tool != "linker" && (tool == "swift") != swift {
                continue;
            }
            settings.push((tool, kind, &value["_0"], &setting["condition"]));
        }
        let mut variants = BTreeMap::new();
        for platform in PLATFORMS {
            for configuration in CONFIGURATIONS {
                let mut found = Settings::default();
                for &(tool, kind, value, condition) in &settings {
                    if applies(condition, platform, configuration, traits) {
                        found
                            .add(tool, kind, value, platform)
                            .map_err(|error| format!("target {name} uses {error}"))?;
                    }
                }
                if swift {
                    found.defines.extend(traits.iter().cloned());
                    if found.language_mode.is_none() {
                        found.language_mode = Some(package_language_mode(dumped)?);
                    }
                }
                variants.extend([(
                    format!("{platform}_{configuration}"),
                    found.fields(path, cxx_standard),
                )]);
            }
        }
        let mut distinct: Vec<_> = variants.values().collect();
        distinct.dedup();
        let mut fields = match distinct.as_slice() {
            &[same] => same.clone(),
            _ => Map::from_iter([("variants".to_owned(), json!(variants))]),
        };
        if described["module_type"] == "SystemLibraryTarget" {
            fields = Map::from_iter([
                ("include".to_owned(), json!(path)),
                ("kind".to_owned(), json!("system")),
            ]);
        } else if !swift {
            let include = target["publicHeadersPath"].as_str().unwrap_or("include");
            fields.extend([
                ("include".to_owned(), json!(joined(path, include))),
                ("kind".to_owned(), json!("clang")),
            ]);
        }
        all.extend([(name.to_owned(), fields)]);
    }
    Ok(all)
}

#[inline]
pub fn resources(target: &Value, package: &std::path::Path) -> Result<Map<String, Value>, String> {
    let name = target["name"].as_str().unwrap_or_default();
    let mut processed = BTreeSet::new();
    let mut copied = BTreeSet::new();
    for resource in elements(target.get("resources")) {
        let path = resource["path"]
            .as_str()
            .ok_or_else(|| format!("target {name} has a resource with no path"))?;
        let relative = std::path::Path::new(path)
            .strip_prefix(package)
            .ok()
            .and_then(|relative| relative.to_str())
            .ok_or_else(|| format!("target {name} has a resource outside its package: {path}"))?
            .replace('\\', "/");
        let rule = resource["rule"]
            .as_object()
            .and_then(|rule| rule.keys().next())
            .ok_or_else(|| format!("target {name} has a resource with no rule"))?;
        let paths = match rule.as_str() {
            "process" => &mut processed,
            "copy" => &mut copied,
            other => return Err(format!("target {name} uses the resource rule {other}")),
        };
        paths.extend([relative]);
    }
    let mut fields = Map::new();
    for (key, paths) in [("resources", processed), ("copied_resources", copied)] {
        if !paths.is_empty() {
            fields.extend([(key.to_owned(), json!(paths))]);
        }
    }
    Ok(fields)
}

#[inline]
pub fn library_targets(described: &Value) -> Result<LibraryTargets, String> {
    let all: BTreeMap<&str, &Value> = described["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|target| Some((target["name"].as_str()?, target)))
        .collect();
    let mut products = BTreeMap::new();
    let mut targets = BTreeMap::new();
    'products: for product in described["products"].as_array().into_iter().flatten() {
        if product["type"].get("library").is_none() {
            continue;
        }
        let name = product["name"].as_str().ok_or("a product has no name")?;
        let roots = strings(&product["targets"]);
        let mut pending = roots.clone();
        let mut seen = BTreeMap::new();
        while let Some(target_name) = pending.pop() {
            if seen.contains_key(&target_name) {
                continue;
            }
            let target = all
                .get(target_name.as_str())
                .ok_or_else(|| format!("target {target_name} is not described"))?;
            let module_type = target["module_type"].as_str().unwrap_or_default();
            let builds = match module_type {
                "SwiftTarget" | "ClangTarget" => target["type"] == "library",
                "SystemLibraryTarget" => true,
                _ => false,
            };
            if !builds {
                continue 'products;
            }
            pending.extend(strings(&target["target_dependencies"]));
            seen.extend([(target_name, (*target).clone())]);
        }
        products.extend([(name.to_owned(), roots)]);
        targets.extend(seen);
    }
    Ok((products, targets))
}

fn unchanged<'l>(old: &'l Lock, pin: &Pin) -> Option<&'l Package> {
    old.locked(&pin.identity, &pin.version, &pin.url)
        .filter(|package| {
            package.extra.contains_key(RESOURCES)
                && package
                    .archives
                    .iter()
                    .all(|archive| archive.strip_prefix == pin.strip_prefix)
        })
}

fn has_traits(package: &Package, pin: &Pin) -> bool {
    package.extra.get("swift_traits") == pin.traits.as_ref().map(|all| json!(all)).as_ref()
}

fn product_owners<'a>(
    described: &'a [Described],
    kept: &'a [Package],
) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in described {
        for product in entry.products.keys() {
            owners.entry(product).or_default().push(&entry.pin.identity);
        }
    }
    for package in kept {
        for product in package
            .extra
            .get("swift_products")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(name, _)| name)
        {
            owners.entry(product).or_default().push(&package.name);
        }
    }
    owners
}

fn check_kept_products(kept: &[Package], owners: &BTreeMap<&str, Vec<&str>>) -> Result<(), Error> {
    for package in kept {
        for target in package
            .extra
            .get("swift_targets")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(Map::values)
        {
            for dependency in strings(&target["product_deps"]) {
                let found = dependency.split_once(':').is_some_and(|(owner, product)| {
                    owners.get(product).is_some_and(|all| all.contains(&owner))
                });
                if !found {
                    return Err(Error::new(format!(
                        "pin {}: {dependency} is gone; delete the lock to resolve every pin again",
                        package.name
                    )));
                }
            }
        }
    }
    Ok(())
}

fn target_json(
    identity: &str,
    target: &Value,
    settings: Option<&Map<String, Value>>,
    owners: &BTreeMap<&str, Vec<&str>>,
) -> Result<(Value, Vec<String>), Error> {
    let mut product_deps = Vec::new();
    let mut deps = Vec::new();
    for product in strings(&target["product_dependencies"]) {
        let owner = match owners.get(product.as_str()).map(Vec::as_slice) {
            Some(&[owner]) => owner,
            Some(many) => {
                return Err(Error::new(format!(
                    "pin {identity}: product {product} is in {}",
                    many.join(" and ")
                )));
            }
            None => {
                return Err(Error::new(format!(
                    "pin {identity}: product {product} is in no pin that builds; packages with macros or plugins are not supported, and `dx update --apply <set>` adds a missing pin, where <set> is the name of the swiftpm hub"
                )));
            }
        };
        product_deps.push(format!("{owner}:{product}"));
        deps.push(owner.to_owned());
    }
    let path =
        field(target, "path").map_err(|error| Error::new(format!("pin {identity}: {error}")))?;
    let srcs: Vec<String> = strings(&target["sources"])
        .iter()
        .map(|source| joined(path, source))
        .collect();
    let mut value = json!({
        "deps": strings(&target["target_dependencies"]),
        "module": field(target, "c99name").map_err(|error| Error::new(format!("pin {identity}: {error}")))?,
        "path": path,
        "product_deps": product_deps,
        "srcs": srcs,
    });
    if let (Some(fields), Some(settings)) = (value.as_object_mut(), settings) {
        fields.extend(settings.clone());
    }
    Ok((value, deps))
}

fn package_of(entry: &Described, owners: &BTreeMap<&str, Vec<&str>>) -> Result<Package, Error> {
    let identity = &entry.pin.identity;
    let mut deps = Vec::new();
    let mut targets = Map::new();
    let mut recorded = Map::new();
    for (name, target) in &entry.targets {
        if let Some(fields) = entry.resources.get(name) {
            recorded.extend([(name.clone(), Value::Object(fields.clone()))]);
        }
        let (value, target_deps) = target_json(identity, target, entry.settings.get(name), owners)?;
        deps.extend(target_deps);
        targets.extend([(name.clone(), value)]);
    }
    let provides = entry
        .targets
        .values()
        .filter_map(|target| target["c99name"].as_str().map(str::to_owned))
        .collect();
    let mut extra = BTreeMap::from([
        ("swift_products".to_owned(), json!(entry.products)),
        (RESOURCES.to_owned(), Value::Object(recorded)),
        ("swift_targets".to_owned(), Value::Object(targets)),
    ]);
    extra.extend(
        entry
            .standards
            .iter()
            .map(|(key, standard)| ((*key).to_owned(), standard.clone())),
    );
    extra.extend(entry.traits.extra());
    if let Some(traits) = &entry.pin.traits {
        extra.extend([("swift_traits".to_owned(), json!(traits))]);
    }
    Ok(Package {
        archives: vec![Archive {
            kind: String::new(),
            platform: String::new(),
            sha256: entry.sha256.clone(),
            sha512: String::new(),
            strip_prefix: entry.pin.strip_prefix.clone(),
            urls: vec![entry.pin.url.clone()],
        }],
        deps,
        dev: false,
        extra,
        name: identity.clone(),
        provides,
        version: entry.pin.version.clone(),
    })
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::with_tools("swift_lock", ["--swift"], args, |[swift], rest| {
        dx_lock::run_hub("swiftpm", Spec::from, rest, |_, spec, http| {
            Box::new(Swift::new(swift, spec, http))
        })
    })
}
