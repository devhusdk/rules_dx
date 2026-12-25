use core::fmt;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use dx_lock::{
    Archive, Download, Error, Lock, Package, RESOLVER_TIMEOUT, Resolution, Resolver, Scratch, Spec,
};
use dx_lockfiles::package_resolved;
use serde_json::{Map, Value, json};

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
    url: String,
    version: String,
}

struct Described {
    pin: Pin,
    products: BTreeMap<String, Vec<String>>,
    settings: BTreeMap<String, Settings>,
    sha256: String,
    targets: BTreeMap<String, Value>,
}

#[derive(Default)]
struct Settings {
    c_defines: Vec<String>,
    defines: Vec<String>,
    experimental_features: Vec<String>,
    header_paths: Vec<String>,
    include: String,
    language_mode: String,
    upcoming_features: Vec<String>,
}

impl<'a> Swift<'a> {
    fn api(&self, url: &str) -> Result<Value, Error> {
        let bytes = self
            .download
            .bytes(url)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        serde_json::from_slice(&bytes).map_err(|error| Error::new(format!("{url}: {error}")))
    }

    fn describe(&self, scratch: &Scratch, pin: Pin) -> Result<Described, Error> {
        let identity = &pin.identity;
        let failed = |message: String| Error::new(format!("pin {identity}: {message}"));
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
            .package_json(scratch, &package, "dump-package", &[])
            .map_err(failed)?;
        if !elements(dumped.get("dependencies")).is_empty() {
            return Err(failed("declares dependencies on other packages; only packages without dependencies are supported".to_owned()));
        }
        let described = self
            .package_json(scratch, &package, "describe", &["--type", "json"])
            .map_err(failed)?;
        let (settings, conditional) = target_settings(&dumped).map_err(failed)?;
        let (products, targets) = library_targets(&described, &conditional).map_err(failed)?;
        Ok(Described {
            pin,
            products,
            settings,
            sha256,
            targets,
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
        command: &str,
        args: &[&str],
    ) -> Result<Value, String> {
        let mut swift = scratch.command(&self.binary);
        let stdout = Scratch::run(
            swift
                .arg("package")
                .arg("--disable-sandbox")
                .arg(command)
                .args(args)
                .current_dir(package),
            RESOLVER_TIMEOUT,
        )
        .map_err(|error| error.to_string())?;
        serde_json::from_slice(&stdout).map_err(|error| error.to_string())
    }

    fn pins(&self, scratch: &Scratch) -> Result<Vec<Pin>, Error> {
        let path = scratch.set().join(&self.state);
        if !path.exists() {
            self.write_state(scratch)?;
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
        package_resolved::pins(&text)
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?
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
                    identity,
                    strip_prefix: format!("{repo}-{revision}"),
                    url: format!("https://github.com/{owner}/{repo}/archive/{revision}.tar.gz"),
                    version: pin.version.unwrap_or(revision),
                })
            })
            .collect()
    }

    fn write_state(&self, scratch: &Scratch) -> Result<(), Error> {
        let text = std::fs::read_to_string(scratch.set().join(&self.manifest))
            .map_err(|error| Error::new(format!("{}: {error}", self.manifest)))?;
        let dumped = self
            .package_json(scratch, scratch.set(), "dump-package", &[])
            .map_err(|message| Error::new(format!("{}: {message}", self.manifest)))?;
        let mut pins = BTreeMap::new();
        for Dependency {
            line,
            owner,
            repo,
            url,
            version,
        } in exact_dependencies(&self.manifest, &text, &dumped)?
        {
            let at = |message: String| Error::new(format!("{}:{line}: {message}", self.manifest));
            let reference =
                format!("https://api.github.com/repos/{owner}/{repo}/git/ref/tags/{version}");
            let response = self
                .api(&reference)
                .map_err(|error| at(error.to_string()))?;
            let mut object = response
                .get("object")
                .cloned()
                .ok_or_else(|| at(format!("{reference} has no object")))?;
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
                field(&object, "sha").map_err(|error| at(format!("{reference}: {error}")))?;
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
                    "{manifest}:{line}: {url} is not an exact version requirement"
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
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let mut kept = Vec::new();
        let mut described = Vec::new();
        for pin in self.pins(scratch)? {
            match old.and_then(|lock| unchanged(lock, &pin)) {
                Some(package) => kept.push(package.clone()),
                None => described.push(self.describe(scratch, pin)?),
            }
        }
        let owners = product_owners(&described, &kept);
        check_kept_products(&kept, &owners)?;
        let mut packages = Vec::new();
        for entry in &described {
            packages.push(package_of(entry, &owners)?);
        }
        packages.extend(kept);
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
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

fn github_repository(location: &str) -> Option<(&str, &str)> {
    location
        .strip_prefix("https://github.com/")
        .map(|rest| rest.trim_end_matches('/').trim_end_matches(".git"))
        .and_then(|rest| rest.split_once('/'))
        .filter(|&(owner, repo)| !owner.is_empty() && !repo.is_empty() && !repo.contains('/'))
}

fn set_field(value: &mut Value, key: &str, field: Value) {
    if let Some(map) = value.as_object_mut() {
        map.extend([(key.to_owned(), field)]);
    }
}

fn elements(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn setting_values(setting: &Value, kind: &str) -> Vec<String> {
    let value = setting
        .get("kind")
        .and_then(|kinds| kinds.get(kind))
        .and_then(|kind| kind.get("_0"));
    value
        .map(strings)
        .unwrap_or_default()
        .into_iter()
        .chain(value.and_then(Value::as_str).map(str::to_owned))
        .collect()
}

fn is_mode_6(version: &str) -> bool {
    version.split('.').next() == Some("6")
}

fn supported_mode(is_6: bool) -> String {
    if is_6 { "6" } else { "5" }.to_owned()
}

#[must_use]
#[inline]
pub fn package_language_mode(dumped: &Value) -> String {
    let declared = strings(&dumped["swiftLanguageVersions"]);
    supported_mode(if declared.is_empty() {
        dumped
            .pointer("/toolsVersion/_version")
            .and_then(Value::as_str)
            .is_some_and(is_mode_6)
    } else {
        declared.iter().any(|version| is_mode_6(version))
    })
}

fn target_settings(
    dumped: &Value,
) -> Result<(BTreeMap<String, Settings>, BTreeSet<String>), String> {
    let mut all = BTreeMap::new();
    let mut conditional = BTreeSet::new();
    let package_mode = package_language_mode(dumped);
    for target in elements(dumped.get("targets")) {
        let name = target["name"].as_str().ok_or("a target has no name")?;
        let mut settings = Settings {
            include: target["publicHeadersPath"]
                .as_str()
                .unwrap_or("include")
                .to_owned(),
            language_mode: package_mode.clone(),
            ..Settings::default()
        };
        for setting in elements(target.get("settings")) {
            let tool = setting["tool"].as_str().unwrap_or_default();
            if !matches!(tool, "swift" | "c" | "cxx") {
                continue;
            }
            let defines = setting_values(setting, "define");
            let paths = setting_values(setting, "headerSearchPath");
            let modes = setting_values(setting, "swiftLanguageMode");
            let upcoming = setting_values(setting, "enableUpcomingFeature");
            let experimental = setting_values(setting, "enableExperimentalFeature");
            if [&defines, &paths, &modes, &upcoming, &experimental]
                .into_iter()
                .all(Vec::is_empty)
            {
                continue;
            }
            if !setting["condition"].is_null() {
                let _new = conditional.insert(name.to_owned());
                continue;
            }
            if tool == "swift" {
                settings.defines.extend(
                    defines
                        .into_iter()
                        .map(|define| define.split('=').next().unwrap_or_default().to_owned()),
                );
            } else {
                settings.c_defines.extend(defines);
            }
            settings.header_paths.extend(paths);
            settings.upcoming_features.extend(upcoming);
            settings.experimental_features.extend(experimental);
            if let Some(mode) = modes.first() {
                settings.language_mode = supported_mode(is_mode_6(mode));
            }
        }
        settings.defines.sort();
        settings.defines.dedup();
        settings.c_defines.sort();
        settings.c_defines.dedup();
        for features in [
            &mut settings.upcoming_features,
            &mut settings.experimental_features,
        ] {
            features.sort();
            features.dedup();
        }
        all.extend([(name.to_owned(), settings)]);
    }
    Ok((all, conditional))
}

#[inline]
pub fn library_targets(
    described: &Value,
    unsupported: &BTreeSet<String>,
) -> Result<LibraryTargets, String> {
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
            if !matches!(module_type, "SwiftTarget" | "ClangTarget")
                || target["type"] != "library"
                || unsupported.contains(&target_name)
            {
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
            package
                .archives
                .iter()
                .all(|archive| archive.strip_prefix == pin.strip_prefix)
        })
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
    setting: Option<&Settings>,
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
                    "pin {identity}: product {product} is in no pin"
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
        .map(|source| format!("{path}/{source}"))
        .collect();
    let mut value = json!({
        "deps": strings(&target["target_dependencies"]),
        "module": field(target, "c99name").map_err(|error| Error::new(format!("pin {identity}: {error}")))?,
        "path": path,
        "product_deps": product_deps,
        "srcs": srcs,
    });
    if target["module_type"] == "ClangTarget" {
        set_field(&mut value, "kind", json!("clang"));
    }
    if let Some(settings) = setting {
        if target["module_type"] == "ClangTarget" {
            set_field(
                &mut value,
                "include",
                json!(format!("{path}/{}", settings.include)),
            );
        }
        let defines = if target["module_type"] == "ClangTarget" {
            &settings.c_defines
        } else {
            set_field(&mut value, "language_mode", json!(settings.language_mode));
            for (key, features) in [
                ("experimental_features", &settings.experimental_features),
                ("upcoming_features", &settings.upcoming_features),
            ] {
                if !features.is_empty() {
                    set_field(&mut value, key, json!(features));
                }
            }
            &settings.defines
        };
        if !defines.is_empty() {
            set_field(&mut value, "defines", json!(defines));
        }
        if !settings.header_paths.is_empty() {
            set_field(
                &mut value,
                "header_paths",
                json!(
                    settings
                        .header_paths
                        .iter()
                        .map(|header| format!("{path}/{header}"))
                        .collect::<Vec<_>>()
                ),
            );
        }
    }
    Ok((value, deps))
}

fn package_of(entry: &Described, owners: &BTreeMap<&str, Vec<&str>>) -> Result<Package, Error> {
    let identity = &entry.pin.identity;
    let mut deps = Vec::new();
    let mut targets = Map::new();
    for (name, target) in &entry.targets {
        let (value, target_deps) = target_json(identity, target, entry.settings.get(name), owners)?;
        deps.extend(target_deps);
        targets.extend([(name.clone(), value)]);
    }
    let provides = entry
        .targets
        .values()
        .filter_map(|target| target["c99name"].as_str().map(str::to_owned))
        .collect();
    let extra = BTreeMap::from([
        ("swift_products".to_owned(), json!(entry.products)),
        ("swift_targets".to_owned(), Value::Object(targets)),
    ]);
    Ok(Package {
        archives: vec![Archive {
            kind: String::new(),
            platform: String::new(),
            sha256: entry.sha256.clone(),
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
