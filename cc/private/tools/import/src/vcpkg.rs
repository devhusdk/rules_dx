use super::version::{Want, compare, is_ordered};
use super::{Found, Wish};
use dx_lock::{Download, Error};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const BASELINES: &str = "https://raw.githubusercontent.com/microsoft/vcpkg";
const CONFIGURATION: &str = "vcpkg-configuration.json";
const FEATURES: &str =
    "features do not move; set the build flags that its module has for them in .bazelrc";
const HELPERS: &str = "vcpkg-";
const OFFICIAL: &str = "https://github.com/microsoft/vcpkg";
const OWN: &str =
    "it comes from your own registry or port; build it with a rule of @rules_dx//cc:defs.bzl";
const PLATFORM: &str =
    "MODULE.bazel has it for every platform; use select() in the deps that need it";

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Manifest {
    builtin_baseline: Option<String>,
    dependencies: Vec<Dependency>,
    features: Value,
    name: Option<String>,
    overrides: Vec<Override>,
    vcpkg_configuration: Option<Configuration>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Feature {
    dependencies: Vec<Dependency>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Dependency {
    Full(Box<Full>),
    Name(String),
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Full {
    features: Vec<Value>,
    name: String,
    platform: Option<String>,
    #[serde(rename = "version>=")]
    version: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Override {
    name: String,
    version: Option<String>,
    version_date: Option<String>,
    version_semver: Option<String>,
    version_string: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Configuration {
    default_registry: Option<Registry>,
    overlay_ports: Vec<String>,
    registries: Vec<Registry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Registry {
    baseline: Option<String>,
    kind: String,
    packages: Vec<String>,
    repository: Option<String>,
}

#[derive(Deserialize)]
struct Baselines {
    default: BTreeMap<String, Baseline>,
}

#[derive(Deserialize)]
struct Baseline {
    baseline: String,
}

impl Dependency {
    fn full(self) -> Full {
        match self {
            Self::Full(full) => *full,
            Self::Name(name) => Full {
                name,
                ..Full::default()
            },
        }
    }
}

impl Override {
    fn version(&self) -> Option<&str> {
        [
            &self.version,
            &self.version_semver,
            &self.version_date,
            &self.version_string,
        ]
        .into_iter()
        .find_map(Option::as_deref)
        .map(without_port)
    }
}

impl Configuration {
    fn owns(&self, dir: &Path, name: &str) -> bool {
        self.registries.iter().any(|registry| {
            registry.packages.iter().any(|package| {
                package
                    .strip_suffix('*')
                    .map_or(package == name, |start| name.starts_with(start))
            })
        }) || self
            .overlay_ports
            .iter()
            .any(|ports| dir.join(ports).join(name).is_dir())
    }
}

impl Registry {
    fn official_baseline(&self) -> Option<&str> {
        let is_official = self.kind == "builtin"
            || self.repository.as_deref().is_some_and(|repository| {
                repository.trim_end_matches('/').trim_end_matches(".git") == OFFICIAL
            });
        self.baseline.as_deref().filter(|_| is_official)
    }
}

fn without_port(version: &str) -> &str {
    version
        .split_once('#')
        .map_or(version, |(version, _)| version)
}

fn parsed<'text, T: Deserialize<'text>>(file: &str, text: &'text str) -> Result<T, Error> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| Error::new(format!("{file}: {error}")))
}

fn baselines(
    found: &mut Found,
    file: &str,
    commit: Option<&str>,
    download: &dyn Download,
) -> Result<BTreeMap<String, Baseline>, Error> {
    let Some(commit) = commit else {
        return Ok(BTreeMap::new());
    };
    let is_commit = commit.len() == 40 && commit.chars().all(|ch| ch.is_ascii_hexdigit());
    let downloaded = if is_commit {
        download.bytes(&format!("{BASELINES}/{commit}/versions/baseline.json"))
    } else {
        Err(Error::missing("not a commit"))
    };
    match downloaded {
        Ok(bytes) => serde_json::from_slice::<Baselines>(&bytes)
            .map(|read| read.default)
            .map_err(|error| Error::new(format!("{file}: baseline {commit}: {error}"))),
        Err(error) if error.is_missing() => {
            found.leave(
                file,
                None,
                format!("baseline {commit}"),
                "github.com/microsoft/vcpkg does not have it; check the versions in MODULE.bazel",
            );
            Ok(BTreeMap::new())
        }
        Err(error) => Err(error),
    }
}

fn features(file: &str, manifest: &Manifest) -> Result<Vec<Dependency>, Error> {
    let all: Vec<&Value> = match &manifest.features {
        Value::Object(named) => named.values().collect(),
        Value::Array(listed) => listed.iter().collect(),
        _ => Vec::new(),
    };
    let mut dependencies = Vec::new();
    for feature in all {
        let feature = Feature::deserialize(feature)
            .map_err(|error| Error::new(format!("{file}: features: {error}")))?;
        dependencies.extend(feature.dependencies);
    }
    Ok(dependencies)
}

pub(crate) fn read(
    found: &mut Found,
    path: &Path,
    file: &str,
    text: &str,
    download: &dyn Download,
) -> Result<(), Error> {
    let mut manifest: Manifest = parsed(file, text)?;
    let beside = path.with_file_name(CONFIGURATION);
    let configuration = match manifest.vcpkg_configuration.take() {
        Some(configuration) => configuration,
        None if beside.is_file() => {
            let settings = fs::read_to_string(&beside)
                .map_err(|error| Error::new(format!("{file}: {CONFIGURATION}: {error}")))?;
            parsed(&format!("{file}: {CONFIGURATION}"), &settings)?
        }
        None => Configuration::default(),
    };
    let commit = configuration.default_registry.as_ref().map_or_else(
        || manifest.builtin_baseline.as_deref(),
        Registry::official_baseline,
    );
    let baselines = baselines(found, file, commit, download)?;
    let more = features(file, &manifest)?;
    let dir = path.parent().unwrap_or(path);
    for dependency in manifest.dependencies.into_iter().chain(more) {
        let full = dependency.full();
        let name = full.name;
        if manifest.name.as_ref() == Some(&name) || name.starts_with(HELPERS) {
            continue;
        }
        if configuration.owns(dir, &name) {
            found.leave(file, None, name, OWN);
            continue;
        }
        let fixed = manifest
            .overrides
            .iter()
            .find(|entry| entry.name == name)
            .and_then(Override::version);
        let least = full.version.as_deref().map(without_port);
        let baseline = baselines
            .get(&name)
            .map(|entry| without_port(&entry.baseline));
        let version = fixed.or_else(|| match (baseline, least) {
            (Some(baseline), Some(least))
                if is_ordered(baseline)
                    && is_ordered(least)
                    && compare(baseline, least).is_gt() =>
            {
                Some(baseline)
            }
            _ => least.or(baseline),
        });
        let shown = version.map_or_else(|| name.clone(), |version| format!("{name} {version}"));
        if !full.features.is_empty() {
            let names: Vec<&str> = full
                .features
                .iter()
                .filter_map(|feature| feature.as_str().or_else(|| feature.get("name")?.as_str()))
                .collect();
            found.leave(file, None, format!("{name}[{}]", names.join(",")), FEATURES);
        }
        if let Some(platform) = &full.platform {
            found.leave(file, None, format!("{name} for {platform}"), PLATFORM);
        }
        found.wishes.push(Wish {
            file: file.to_owned(),
            line: None,
            want: version.map_or(Want::Newest, |version| Want::At(version.to_owned())),
            name,
            shown,
        });
    }
    Ok(())
}
