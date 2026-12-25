use alloc::collections::BTreeMap;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};

use crate::cabal_fields::is_name;
use crate::{Error, is_version, yaml};

pub const LOCK: &str = "stack.yaml.lock";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lock {
    pub others: Vec<Other>,
    pub packages: Vec<Package>,
    pub snapshot_files: Vec<String>,
    pub snapshots: Vec<Snapshot>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub cabal_sha256: Option<String>,
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Origin {
    File(String),
    Git(String),
    Url(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Other {
    pub name: Option<String>,
    pub origin: Origin,
    pub revision: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub sha256: String,
    pub url: String,
}

#[derive(Deserialize)]
struct LockFile {
    packages: Vec<Entry<PackageLocation>>,
    #[serde(default)]
    snapshots: Vec<Entry<SnapshotLocation>>,
}

#[derive(Deserialize)]
struct Entry<T> {
    completed: T,
}

#[derive(Deserialize)]
struct SnapshotFields {
    compiler: Option<IgnoredAny>,
    packages: Option<Vec<PackageLocation>>,
    resolver: Option<IgnoredAny>,
    snapshot: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(try_from = "SnapshotFields")]
struct SnapshotLayer(Vec<PackageLocation>);

impl TryFrom<SnapshotFields> for SnapshotLayer {
    type Error = String;

    fn try_from(fields: SnapshotFields) -> Result<Self, Self::Error> {
        fields
            .compiler
            .or(fields.snapshot)
            .or(fields.resolver)
            .map(|IgnoredAny| Self(fields.packages.unwrap_or_default()))
            .ok_or_else(|| "the snapshot names neither a compiler nor a snapshot".to_owned())
    }
}

#[derive(Deserialize)]
struct PackageFields {
    #[serde(default, deserialize_with = "written")]
    hackage: Option<String>,
    #[serde(flatten)]
    others: BTreeMap<String, yaml_serde::Value>,
}

#[derive(Deserialize)]
#[serde(try_from = "PackageFields")]
enum PackageLocation {
    Hackage(Package),
    Other(Other),
}

impl TryFrom<PackageFields> for PackageLocation {
    type Error = String;

    fn try_from(fields: PackageFields) -> Result<Self, Self::Error> {
        if let Some(entry) = fields.hackage {
            return package(&entry)
                .map(Self::Hackage)
                .ok_or_else(|| format!("cannot read the hackage entry {entry:?}"));
        }
        let field = |key: &str| {
            fields
                .others
                .get(key)
                .and_then(yaml_serde::Value::as_str)
                .map(str::to_owned)
        };
        origin(&fields.others)?
            .map(|found| {
                Self::Other(Other {
                    name: field("name"),
                    origin: found,
                    revision: field("commit").or_else(|| field("sha256")),
                    version: field("version"),
                })
            })
            .ok_or_else(|| "the package names no source".to_owned())
    }
}

fn origin(fields: &BTreeMap<String, yaml_serde::Value>) -> Result<Option<Origin>, String> {
    let Some((key, value)) = [
        "git", "github", "hg", "url", "archive", "location", "filepath",
    ]
    .into_iter()
    .find_map(|key| Some((key, fields.get(key)?))) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .or_else(|| value.get("url")?.as_str())
        .or_else(|| value.get("filepath")?.as_str())
        .ok_or_else(|| format!("the package has no text as its {key}"))?;
    Ok(Some(match key {
        "git" => Origin::Git(text.to_owned()),
        "github" => Origin::Git(format!("https://github.com/{text}")),
        "hg" => Origin::Url(text.to_owned()),
        _ if text.contains("://") => Origin::Url(text.to_owned()),
        _ => Origin::File(text.to_owned()),
    }))
}

#[derive(Deserialize)]
struct LocationFields {
    compiler: Option<IgnoredAny>,
    #[serde(default, deserialize_with = "written")]
    filepath: Option<String>,
    sha256: Option<String>,
    #[serde(default, deserialize_with = "written")]
    url: Option<String>,
}

#[derive(Deserialize)]
#[serde(try_from = "LocationFields")]
enum SnapshotLocation {
    Compiler,
    File(String),
    Url(Snapshot),
}

impl TryFrom<LocationFields> for SnapshotLocation {
    type Error = String;

    fn try_from(fields: LocationFields) -> Result<Self, Self::Error> {
        if let Some(url) = fields.url {
            return match fields.sha256 {
                Some(sha256) => Ok(Self::Url(Snapshot { sha256, url })),
                None => Err(format!("the snapshot {url} has no sha256")),
            };
        }
        if let Some(file) = fields.filepath {
            return Ok(Self::File(file));
        }
        fields
            .compiler
            .map(|IgnoredAny| Self::Compiler)
            .ok_or_else(|| "the snapshot names no url, filepath or compiler".to_owned())
    }
}

fn written<'de, D: Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    String::deserialize(value).map(Some)
}

#[inline]
pub fn lock(text: &str) -> Result<Lock, Error> {
    let file: LockFile = yaml(text)?;
    let mut lock = Lock::default();
    for entry in file.packages {
        match entry.completed {
            PackageLocation::Hackage(package) => lock.packages.push(package),
            PackageLocation::Other(other) => lock.others.push(other),
        }
    }
    for entry in file.snapshots {
        match entry.completed {
            SnapshotLocation::Compiler => {}
            SnapshotLocation::File(path) => lock.snapshot_files.push(path),
            SnapshotLocation::Url(snapshot) => lock.snapshots.push(snapshot),
        }
    }
    Ok(lock)
}

#[inline]
pub fn snapshot(text: &str) -> Result<Vec<Package>, Error> {
    Ok(yaml::<SnapshotLayer>(text)?
        .0
        .into_iter()
        .filter_map(|location| match location {
            PackageLocation::Hackage(package) => Some(package),
            PackageLocation::Other(_) => None,
        })
        .collect())
}

fn package(entry: &str) -> Option<Package> {
    let (id, pin) = entry.split_once('@').unwrap_or((entry, "rev:0"));
    let (name, version) = id.rsplit_once('-')?;
    let cabal_sha256 = if let Some(blob) = pin.strip_prefix("sha256:") {
        let (sha256, size) = blob.split_once(',').unwrap_or((blob, "0"));
        is_number(size).then_some(())?;
        Some(sha256.to_owned())
    } else {
        is_number(pin.strip_prefix("rev:")?).then_some(())?;
        None
    };
    (is_name(name) && is_version(version)).then(|| Package {
        cabal_sha256,
        name: name.to_owned(),
        version: version.to_owned(),
    })
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned(name: &str, version: &str, cabal_sha256: Option<&str>) -> Package {
        Package {
            cabal_sha256: cabal_sha256.map(str::to_owned),
            name: name.to_owned(),
            version: version.to_owned(),
        }
    }

    #[test]
    fn a_lock_lists_its_completed_locations() {
        for (text, packages, others, snapshots) in [
            ("packages: []\n", Vec::new(), Vec::new(), Vec::new()),
            (
                "# comment\n\npackages:\n- completed:\n    hackage: acme-widgets-1.2.3@sha256:0012,100\n    pantry-tree:\n      sha256: ff\n      size: 1\n  original:\n    hackage: acme-widgets-1.2\n- original:\n    hackage: safe-0.3\n  completed:\n    hackage: safe-0.3.21@rev:1\n- completed:\n    name: archived\n    sha256: 0abc\n    url: https://example.invalid/a.tar.gz\n    version: '1.0'\n  original:\n    url: https://example.invalid/a.tar.gz\nsnapshots:\n- completed:\n    sha256: 1234567\n    size: 7\n    url: https://example.invalid/lts.yaml\n  original: lts-24.15\n- completed:\n    compiler: ghc-9.10.1\n  original:\n    compiler: ghc-9.10.1\n",
                vec![
                    pinned("acme-widgets", "1.2.3", Some("0012")),
                    pinned("safe", "0.3.21", None),
                ],
                vec![Other {
                    name: Some("archived".to_owned()),
                    origin: Origin::Url("https://example.invalid/a.tar.gz".to_owned()),
                    revision: Some("0abc".to_owned()),
                    version: Some("1.0".to_owned()),
                }],
                vec![Snapshot {
                    sha256: "1234567".to_owned(),
                    url: "https://example.invalid/lts.yaml".to_owned(),
                }],
            ),
            (
                "\u{feff}{packages: [{completed: {hackage: 'a-1'}}], snapshots: []}",
                vec![pinned("a", "1", None)],
                Vec::new(),
                Vec::new(),
            ),
        ] {
            assert_eq!(
                lock(text),
                Ok(Lock {
                    others,
                    packages,
                    snapshot_files: Vec::new(),
                    snapshots,
                }),
                "{text}"
            );
        }
    }

    #[test]
    fn a_package_outside_hackage_keeps_where_it_comes_from() {
        let text = |value: &str| value.to_owned();
        for (location, origin) in [
            (
                "commit: 'abc123'\n    git: https://example.invalid/a.git",
                Origin::Git(text("https://example.invalid/a.git")),
            ),
            ("github: o/a", Origin::Git(text("https://github.com/o/a"))),
            (
                "hg: https://example.invalid/a",
                Origin::Url(text("https://example.invalid/a")),
            ),
            (
                "archive: https://example.invalid/a.zip",
                Origin::Url(text("https://example.invalid/a.zip")),
            ),
            (
                "location: {url: 'https://example.invalid/a.zip'}",
                Origin::Url(text("https://example.invalid/a.zip")),
            ),
            (
                "location: {filepath: ../a.tar.gz}",
                Origin::File(text("../a.tar.gz")),
            ),
            ("filepath: ../a.tar.gz", Origin::File(text("../a.tar.gz"))),
        ] {
            let found = lock(&format!("packages:\n- completed:\n    {location}\n"))
                .expect(location)
                .others;
            assert_eq!(
                found,
                [Other {
                    name: None,
                    origin,
                    revision: location.contains("commit").then(|| "abc123".to_owned()),
                    version: None,
                }],
                "{location}"
            );
        }
    }

    #[test]
    fn a_lock_lists_the_snapshots_it_reads_from_files() {
        let text = "packages: []\nsnapshots:\n- completed:\n    filepath: ../own.yaml\n";
        assert_eq!(
            lock(text).expect(text).snapshot_files,
            ["../own.yaml".to_owned()]
        );
    }

    #[test]
    fn a_snapshot_lists_its_hackage_packages() {
        assert_eq!(
            snapshot(
                "compiler: ghc-9.10.1\nflags:\n  a:\n    b: true\npackages:\n- hackage: safe-0.3.21@sha256:aaaa,1\n  pantry-tree:\n    size: 2\n- hackage: split-0.2.4\n"
            ),
            Ok(vec![
                pinned("safe", "0.3.21", Some("aaaa")),
                pinned("split", "0.2.4", None),
            ])
        );
        for layer in [
            "snapshot: lts-24.15\nflags: {}\n",
            "resolver: lts-24.15\ndrop-packages: [a]\n",
            "compiler: ghc-9.10.1\npackages:\n",
        ] {
            assert_eq!(snapshot(layer), Ok(Vec::new()), "{layer}");
        }
        for (text, message) in [
            (
                "flags: {}\n",
                "the snapshot names neither a compiler nor a snapshot",
            ),
            (
                "compiler: ghc-9.10.1\npackages:\n- hackage:\n",
                "cannot read the hackage entry \"\"",
            ),
        ] {
            let error = snapshot(text).expect_err(text).to_string();
            assert!(error.contains(message), "{text}: {error}");
        }
    }

    #[test]
    fn a_lock_that_cannot_be_read_is_an_error() {
        for (text, message) in [
            ("", "missing field `packages`"),
            ("snapshots: []\n", "missing field `packages`"),
            ("packages: 1\n", "invalid type"),
            (
                "packages:\n- original:\n    hackage: a-1\n",
                "missing field `completed`",
            ),
            (
                "packages:\n- completed:\n    hackage: acme\n",
                "cannot read the hackage entry \"acme\" at line 2",
            ),
            (
                "packages:\n- completed:\n    hackage:\n",
                "cannot read the hackage entry \"\" at line 2",
            ),
            (
                "packages:\n- completed:\n    hackage: a-1@sha:00\n",
                "cannot read the hackage entry \"a-1@sha:00\" at line 2",
            ),
            (
                "packages:\n- completed:\n    name: a\n    version: '1'\n",
                "the package names no source at line 2",
            ),
            (
                "packages:\n- completed:\n    git: 1\n",
                "the package has no text as its git at line 2",
            ),
            (
                "packages: []\nsnapshots:\n- completed:\n    size: 7\n",
                "the snapshot names no url, filepath or compiler at line 3",
            ),
            (
                "packages: []\nsnapshots:\n- completed:\n    url: https://x\n",
                "the snapshot https://x has no sha256",
            ),
            ("packages: [\n", "did not find expected"),
            (
                "packages: []\n>>>>>>> b\n",
                "merge conflict marker on line 2",
            ),
        ] {
            let error = lock(text).expect_err(text).to_string();
            assert!(error.contains(message), "{text}: {error}");
        }
    }
}
