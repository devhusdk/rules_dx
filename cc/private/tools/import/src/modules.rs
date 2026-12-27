use dx_lock::{Download, Error};
use serde::Deserialize;
use std::collections::BTreeMap;

const REGISTRY: &str = "https://bcr.bazel.build/modules";
const BOOST: &str = "boost-";

const OTHER_NAMES: &[(&str, &str)] = &[
    ("abseil", "abseil-cpp"),
    ("benchmark", "google_benchmark"),
    ("capnproto", "capnp-cpp"),
    ("eigen3", "eigen"),
    ("expat", "libexpat"),
    ("gtest", "googletest"),
    ("libcurl", "curl"),
    ("ms-gsl", "gsl"),
    ("msgpack", "msgpack-c"),
    ("msgpack-cxx", "msgpack-c"),
    ("opencv4", "opencv"),
    ("pybind11", "pybind11_bazel"),
    ("tbb", "onetbb"),
    ("zeromq", "libzmq"),
];

const OTHER_PROJECTS: &[&str] = &["gsl", "llvm", "msgpack-c"];

#[derive(Deserialize)]
struct Metadata {
    versions: Vec<String>,
    #[serde(default)]
    yanked_versions: BTreeMap<String, String>,
}

pub(crate) struct Module {
    pub(crate) name: String,
    pub(crate) versions: Vec<String>,
}

fn names(package: &str) -> Vec<String> {
    let package = package.to_lowercase();
    if OTHER_PROJECTS.contains(&package.as_str()) {
        return Vec::new();
    }
    if let Some((_, module)) = OTHER_NAMES.iter().find(|(name, _)| *name == package) {
        return vec![(*module).to_owned()];
    }
    if let Some(library) = package.strip_prefix(BOOST) {
        return vec![format!("boost.{}", library.replace('-', "_"))];
    }
    let mut names = vec![
        package.clone(),
        package.replace('-', "_"),
        package.replace('_', "-"),
    ];
    names.dedup();
    names
}

fn is_name(name: &str) -> bool {
    name.starts_with(|ch: char| ch.is_ascii_lowercase())
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch))
}

pub(crate) fn find(package: &str, download: &dyn Download) -> Result<Option<Module>, Error> {
    for name in names(package) {
        if !is_name(&name) {
            continue;
        }
        let url = format!("{REGISTRY}/{name}/metadata.json");
        let bytes = match download.bytes(&url) {
            Ok(bytes) => bytes,
            Err(error) if error.is_missing() => continue,
            Err(error) => return Err(error),
        };
        let metadata: Metadata = serde_json::from_slice(&bytes)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        let mut versions = metadata.versions;
        versions.retain(|version| !metadata.yanked_versions.contains_key(version));
        if !versions.is_empty() {
            return Ok(Some(Module { name, versions }));
        }
    }
    Ok(None)
}
