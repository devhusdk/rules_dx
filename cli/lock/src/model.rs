extern crate alloc;
use alloc::collections::{BTreeMap, BTreeSet};

use dx_platforms::HOST_PLATFORMS;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Error;

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    #[serde(default, rename = "type", skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub strip_prefix: String,
    pub urls: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub ecosystem: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, Vec<Package>>,
    pub inputs: BTreeMap<String, String>,
    pub packages: Vec<Package>,
    pub schema: u32,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub archives: Vec<Archive>,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub dev: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
    pub name: String,
    #[serde(default)]
    pub provides: Vec<String>,
    pub version: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Resolution {
    #[serde(default)]
    pub groups: BTreeMap<String, Vec<Package>>,
    pub packages: Vec<Package>,
}

impl Resolution {
    #[inline]
    pub fn from_json(bytes: &[u8]) -> Result<Self, Error> {
        serde_json::from_slice(bytes).map_err(|error| Error::new(format!("resolution: {error}")))
    }
}

fn required_extra(ecosystem: &str) -> &'static [&'static str] {
    match ecosystem {
        "fpm" => &["fpm_source_dir"],
        "swiftpm" => &["swift_c_standard", "swift_cxx_standard"],
        _ => &[],
    }
}

impl Lock {
    fn is_complete(&self, package: &Package) -> bool {
        required_extra(&self.ecosystem)
            .iter()
            .all(|key| package.extra.contains_key(*key))
    }

    #[must_use]
    #[inline]
    pub fn is_fresh(&self, ecosystem: &str, inputs: &BTreeMap<String, String>) -> bool {
        self.ecosystem == ecosystem
            && self.inputs == *inputs
            && self
                .packages
                .iter()
                .chain(self.groups.values().flatten())
                .all(|package| self.is_complete(package))
    }

    #[inline]
    pub fn from_json(text: &str) -> Result<Self, Error> {
        let lock: Self =
            serde_json::from_str(text).map_err(|error| Error::new(error.to_string()))?;
        let problems = lock.problems();
        if problems.is_empty() {
            Ok(lock)
        } else {
            Err(Error::new(problems.join("\n")))
        }
    }

    #[must_use]
    #[inline]
    pub fn locked(&self, name: &str, version: &str, url: &str) -> Option<&Package> {
        self.packages.iter().find(|package| {
            package.name == name
                && package.version == version
                && self.is_complete(package)
                && matches!(package.archives.as_slice(), [archive] if archive.urls == [url])
        })
    }

    #[inline]
    pub fn normalize(&mut self) {
        normalize(&mut self.packages);
        for packages in self.groups.values_mut() {
            normalize(packages);
        }
    }

    #[must_use]
    #[inline]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.schema != SCHEMA {
            problems.push(format!("schema is {}; want {SCHEMA}", self.schema));
        }
        if self.inputs.is_empty() {
            problems.push("inputs is empty".to_owned());
        }
        for (file, digest) in &self.inputs {
            if !dx_digest::is_sha256_hex(digest) {
                problems.push(format!("input {file} has no sha256"));
            }
        }
        problems.extend(self.shape_problems());
        for package in self.packages.iter().chain(self.groups.values().flatten()) {
            for archive in &package.archives {
                if archive.sha256.is_empty() {
                    problems.push(format!(
                        "package {} has an archive with no sha256",
                        package.name
                    ));
                }
            }
        }
        problems
    }

    #[must_use]
    #[inline]
    pub fn shape_problems(&self) -> Vec<String> {
        let mut problems = closure_problems(&self.packages);
        for (group, packages) in &self.groups {
            if group_problem(group) {
                problems.push(format!(
                    "group {group:?} has a name outside letters, digits, `_`, `.` and `-`"
                ));
            }
            if !self.packages.is_empty() {
                problems.push(format!("group {group} sits next to top-level packages"));
            }
            problems.extend(
                closure_problems(packages)
                    .into_iter()
                    .map(|problem| format!("group {group}: {problem}")),
            );
        }
        problems
    }

    #[must_use]
    #[inline]
    pub fn to_bytes(&self) -> String {
        let value = serde_json::to_value(self).unwrap_or(Value::Null);
        let mut text = serde_json::to_string_pretty(&sorted(value)).unwrap_or_default();
        text.push('\n');
        text
    }
}

fn name_problem(name: &str) -> Option<&'static str> {
    let segment_ok = |segment: &str| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '@' | '_' | '+' | '.' | '-'))
    };
    (!name.split('/').all(segment_ok))
        .then_some("has a name outside letters, digits, `@`, `_`, `+`, `.`, `-` and `/`")
}

fn sort_dedup(items: &mut Vec<String>) {
    items.sort();
    items.dedup();
}

fn normalize(packages: &mut [Package]) {
    for package in &mut *packages {
        sort_dedup(&mut package.deps);
        sort_dedup(&mut package.provides);
        package.archives.sort_by(|left, right| {
            (&left.platform, &left.urls).cmp(&(&right.platform, &right.urls))
        });
    }
    packages.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
}

fn group_problem(group: &str) -> bool {
    group.is_empty()
        || !group
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

fn closure_problems(packages: &[Package]) -> Vec<String> {
    let mut problems = Vec::new();
    let names: BTreeSet<&str> = packages
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    let mut seen = BTreeSet::new();
    for package in packages {
        let name = &package.name;
        if let Some(problem) = name_problem(name) {
            problems.push(format!("package {name:?} {problem}"));
        }
        if !seen.insert(name.as_str()) {
            problems.push(format!("package {name} is listed twice"));
        }
        if package.version.is_empty() {
            problems.push(format!("package {name} has no version"));
        }
        if package.archives.is_empty() {
            problems.push(format!("package {name} has no archive"));
        }
        problems.extend(archive_problems(name, &package.archives));
        for dep in &package.deps {
            if !names.contains(dep.as_str()) {
                problems.push(format!("package {name} needs {dep}, which is not locked"));
            }
        }
        if package.provides.iter().any(String::is_empty) {
            problems.push(format!("package {name} provides an empty import name"));
        }
    }
    problems
}

fn archive_problems(name: &str, archives: &[Archive]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut platforms = BTreeSet::new();
    for archive in archives {
        let platform = archive.platform.as_str();
        if !platform.is_empty() && !HOST_PLATFORMS.contains(&platform) {
            problems.push(format!(
                "package {name} has the unknown platform {platform}"
            ));
        }
        if !platforms.insert(platform) {
            problems.push(format!(
                "package {name} has two archives for {}",
                if platform.is_empty() {
                    "every platform"
                } else {
                    platform
                }
            ));
        }
        if archive.urls.is_empty() {
            problems.push(format!("package {name} has an archive with no URL"));
        }
        for url in &archive.urls {
            if !url.starts_with("https://") || url.chars().any(char::is_whitespace) {
                problems.push(format!("package {name} has the URL {url:?}; want https"));
            }
        }
        if !archive.sha256.is_empty() && !dx_digest::is_sha256_hex(&archive.sha256) {
            problems.push(format!(
                "package {name} has the sha256 {:?}; want 64 hex characters",
                archive.sha256
            ));
        }
    }
    problems
}

fn sorted(node: Value) -> Value {
    match node {
        Value::Object(map) => {
            let ordered: BTreeMap<String, Value> = map
                .into_iter()
                .map(|(key, value)| (key, sorted(value)))
                .collect();
            Value::Object(ordered.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => other,
    }
}
