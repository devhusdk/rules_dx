use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::{Error, checked, is_version};

pub const LOCK: &str = "stack.yaml.lock";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lock {
    pub packages: Vec<Package>,
    pub snapshots: Vec<Snapshot>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub cabal_sha256: Option<String>,
    pub name: String,
    pub version: String,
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
struct SnapshotFile {
    packages: Vec<PackageLocation>,
}

#[derive(Deserialize)]
struct Entry<T> {
    completed: T,
}

#[derive(Deserialize)]
struct PackageLocation {
    hackage: Option<String>,
}

#[derive(Deserialize)]
struct SnapshotLocation {
    sha256: Option<String>,
    url: Option<String>,
}

#[inline]
pub fn lock(text: &str) -> Result<Lock, Error> {
    let file: LockFile = yaml(text)?;
    let mut snapshots = Vec::new();
    for entry in file.snapshots {
        let Some(url) = entry.completed.url else {
            continue;
        };
        let sha256 = entry
            .completed
            .sha256
            .ok_or_else(|| Error::new(format!("the snapshot {url} has no sha256")))?;
        snapshots.push(Snapshot { sha256, url });
    }
    Ok(Lock {
        packages: hackage(file.packages.into_iter().map(|entry| entry.completed))?,
        snapshots,
    })
}

#[inline]
pub fn snapshot(text: &str) -> Result<Vec<Package>, Error> {
    hackage(yaml::<SnapshotFile>(text)?.packages)
}

fn yaml<T: DeserializeOwned>(text: &str) -> Result<T, Error> {
    yaml_serde::from_str(checked(text)?).map_err(|error| Error {
        line: error.location().map(|location| location.line()),
        message: error.to_string(),
    })
}

fn hackage(locations: impl IntoIterator<Item = PackageLocation>) -> Result<Vec<Package>, Error> {
    locations
        .into_iter()
        .filter_map(|location| location.hackage)
        .map(|entry| {
            package(&entry)
                .ok_or_else(|| Error::new(format!("cannot read the hackage entry {entry:?}")))
        })
        .collect()
}

fn package(entry: &str) -> Option<Package> {
    let (id, pin) = entry.split_once('@').unwrap_or((entry, ""));
    let (name, version) = id.rsplit_once('-')?;
    (!name.is_empty() && is_version(version)).then(|| Package {
        cabal_sha256: pin
            .strip_prefix("sha256:")
            .and_then(|rest| rest.split(',').next())
            .map(str::to_owned),
        name: name.to_owned(),
        version: version.to_owned(),
    })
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
        for (text, packages, snapshots) in [
            ("packages: []\n", Vec::new(), Vec::new()),
            (
                "# comment\n\npackages:\n- completed:\n    hackage: acme-widgets-1.2.3@sha256:0012,100\n    pantry-tree:\n      sha256: ff\n      size: 1\n  original:\n    hackage: acme-widgets-1.2\n- original:\n    hackage: safe-0.3\n  completed:\n    hackage: safe-0.3.21@rev:1\n- completed:\n    name: archived\n    url: https://example.invalid/a.tar.gz\n    version: '1.0'\n  original:\n    url: https://example.invalid/a.tar.gz\nsnapshots:\n- completed:\n    sha256: 1234567\n    size: 7\n    url: https://example.invalid/lts.yaml\n  original: lts-24.15\n- completed:\n    compiler: ghc-9.10.1\n  original:\n    compiler: ghc-9.10.1\n",
                vec![
                    pinned("acme-widgets", "1.2.3", Some("0012")),
                    pinned("safe", "0.3.21", None),
                ],
                vec![Snapshot {
                    sha256: "1234567".to_owned(),
                    url: "https://example.invalid/lts.yaml".to_owned(),
                }],
            ),
            (
                "\u{feff}{packages: [{completed: {hackage: 'a-1'}}], snapshots: []}",
                vec![pinned("a", "1", None)],
                Vec::new(),
            ),
        ] {
            assert_eq!(
                lock(text),
                Ok(Lock {
                    packages,
                    snapshots
                }),
                "{text}"
            );
        }
    }

    #[test]
    fn a_snapshot_lists_its_hackage_packages() {
        assert_eq!(
            snapshot(
                "flags:\n  a:\n    b: true\npackages:\n- hackage: safe-0.3.21@sha256:aaaa,1\n  pantry-tree:\n    size: 2\n- hackage: split-0.2.4\n"
            ),
            Ok(vec![
                pinned("safe", "0.3.21", Some("aaaa")),
                pinned("split", "0.2.4", None),
            ])
        );
        assert_eq!(
            snapshot("flags: {}\n").map_err(|error| error.message),
            Err("missing field `packages`".to_owned())
        );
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
                "cannot read the hackage entry \"acme\"",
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
