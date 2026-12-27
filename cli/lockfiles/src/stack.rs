use alloc::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

use crate::cabal_fields::is_name;
use crate::{Error, is_version, yaml};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Origin {
    File(String),
    Git(String),
    Url(String),
}

impl Origin {
    #[inline]
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::File(text) | Self::Git(text) | Self::Url(text) => text,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Other {
    pub origin: Origin,
    pub revision: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Layer {
    pub allow_newer: bool,
    pub allow_newer_deps: Vec<String>,
    pub compiler: Option<String>,
    pub dropped: Vec<String>,
    pub flags: BTreeMap<String, BTreeMap<String, bool>>,
    pub folders: Vec<String>,
    pub packages: Vec<Dependency>,
    pub parent: Option<Parent>,
    pub settings: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Dependency {
    Hackage(Package),
    Other { found: Other, subdirs: bool },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Parent {
    Compiler(String),
    File(String),
    Url(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct LayerFile {
    allow_newer: Option<bool>,
    allow_newer_deps: Option<Vec<String>>,
    compiler: Option<String>,
    drop_packages: Option<Vec<String>>,
    extra_deps: Option<Vec<yaml_serde::Value>>,
    flags: Option<BTreeMap<String, BTreeMap<String, bool>>>,
    packages: Option<Vec<yaml_serde::Value>>,
    resolver: Option<yaml_serde::Value>,
    snapshot: Option<yaml_serde::Value>,
    #[serde(flatten)]
    settings: BTreeMap<String, yaml_serde::Value>,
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
                    origin: found,
                    revision: field("commit").or_else(|| field("sha256")),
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

fn written<'de, D: Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    String::deserialize(value).map(Some)
}

#[inline]
pub fn project(text: &str) -> Result<Layer, Error> {
    let mut file: LayerFile = yaml(text)?;
    let folders = match file.packages.take() {
        Some(listed) => listed
            .iter()
            .map(|folder| {
                folder
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| refused("an entry of packages is not a folder"))
            })
            .collect::<Result<_, _>>()?,
        None => vec![".".to_owned()],
    };
    file.packages = file.extra_deps.take();
    Ok(Layer {
        folders,
        ..layer_of(file)?
    })
}

#[inline]
pub fn layer(text: &str) -> Result<Layer, Error> {
    layer_of(yaml(text)?)
}

fn refused(message: impl Into<String>) -> Error {
    Error {
        line: None,
        message: message.into(),
    }
}

fn layer_of(file: LayerFile) -> Result<Layer, Error> {
    let parent = file
        .snapshot
        .or(file.resolver)
        .map(|value| parent(&value))
        .transpose()?;
    if parent.is_none() && file.compiler.is_none() {
        return Err(refused("the file names neither a snapshot nor a compiler"));
    }
    Ok(Layer {
        allow_newer: file.allow_newer.unwrap_or_default(),
        allow_newer_deps: file.allow_newer_deps.unwrap_or_default(),
        compiler: file.compiler,
        dropped: file.drop_packages.unwrap_or_default(),
        flags: file.flags.unwrap_or_default(),
        folders: Vec::new(),
        packages: file
            .packages
            .unwrap_or_default()
            .iter()
            .map(dependency)
            .collect::<Result<_, _>>()?,
        parent,
        settings: file
            .settings
            .into_iter()
            .filter(|(_, value)| !is_empty(value))
            .map(|(key, _)| key)
            .collect(),
    })
}

fn is_empty(value: &yaml_serde::Value) -> bool {
    value.is_null()
        || value.as_sequence().is_some_and(Vec::is_empty)
        || value
            .as_mapping()
            .is_some_and(yaml_serde::Mapping::is_empty)
}

fn parent(value: &yaml_serde::Value) -> Result<Parent, Error> {
    let field = |key: &str| value.get(key).and_then(yaml_serde::Value::as_str);
    if let Some(url) = field("url") {
        return Ok(Parent::Url(url.to_owned()));
    }
    if let Some(file) = field("filepath") {
        return Ok(Parent::File(file.to_owned()));
    }
    let name = value
        .as_str()
        .or_else(|| field("compiler"))
        .ok_or_else(|| refused("the snapshot names no url, filepath or compiler"))?;
    let stackage = |path: &str| {
        Parent::Url(format!(
            "https://raw.githubusercontent.com/commercialhaskell/stackage-snapshots/master/{path}.yaml"
        ))
    };
    if name.starts_with("ghc-") {
        return Ok(Parent::Compiler(name.to_owned()));
    }
    if let Some(version) = name.strip_prefix("lts-") {
        return match version.split_once('.') {
            Some((major, minor)) if is_number(major) && is_number(minor) => {
                Ok(stackage(&format!("lts/{major}/{minor}")))
            }
            _ => Err(refused(format!(
                "{name} is not a snapshot, such as lts-24.15"
            ))),
        };
    }
    if let Some(date) = name.strip_prefix("nightly-") {
        let parts: Vec<&str> = date
            .split('-')
            .map(|part| part.trim_start_matches('0'))
            .collect();
        return if parts.len() == 3 && parts.iter().all(|part| is_number(part)) {
            Ok(stackage(&format!("nightly/{}", parts.join("/"))))
        } else {
            Err(refused(format!(
                "{name} is not a snapshot, such as nightly-2026-01-31"
            )))
        };
    }
    if let Some((repository, path)) = name
        .strip_prefix("github:")
        .and_then(|rest| rest.split_once(':'))
    {
        return Ok(Parent::Url(format!(
            "https://raw.githubusercontent.com/{repository}/master/{path}"
        )));
    }
    Ok(if name.contains("://") {
        Parent::Url(name.to_owned())
    } else {
        Parent::File(name.to_owned())
    })
}

fn dependency(value: &yaml_serde::Value) -> Result<Dependency, Error> {
    if let Some(text) = value.as_str() {
        if let Some(found) = package(text) {
            return Ok(Dependency::Hackage(found));
        }
        let origin = if text.contains("://") {
            Origin::Url(text.to_owned())
        } else {
            Origin::File(text.to_owned())
        };
        return Ok(Dependency::Other {
            found: Other {
                origin,
                revision: None,
            },
            subdirs: false,
        });
    }
    let location: PackageLocation = yaml_serde::from_value(value.clone())
        .map_err(|error| refused(format!("a package entry: {error}")))?;
    Ok(match location {
        PackageLocation::Hackage(found) => Dependency::Hackage(found),
        PackageLocation::Other(found) => Dependency::Other {
            found,
            subdirs: value.get("subdirs").is_some(),
        },
    })
}

fn package(entry: &str) -> Option<Package> {
    let (id, pin) = entry.split_once('@').unwrap_or((entry, "rev:0"));
    let (name, version) = id.rsplit_once('-')?;
    let number = pin.strip_prefix("sha256:").map_or_else(
        || pin.strip_prefix("rev:"),
        |blob| Some(blob.split_once(',').map_or("0", |(_, size)| size)),
    )?;
    (is_number(number) && is_name(name) && is_version(version)).then(|| Package {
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

    fn pinned(name: &str, version: &str) -> Package {
        Package {
            name: name.to_owned(),
            version: version.to_owned(),
        }
    }

    #[test]
    fn a_package_outside_hackage_keeps_where_it_comes_from() {
        let text = |value: &str| value.to_owned();
        for (location, origin) in [
            (
                "commit: 'abc123'\n  git: https://example.invalid/a.git",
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
            let found = layer(&format!("compiler: ghc-9.12.5\npackages:\n- {location}\n"))
                .expect(location)
                .packages;
            assert_eq!(
                found,
                [Dependency::Other {
                    found: Other {
                        origin,
                        revision: location.contains("commit").then(|| "abc123".to_owned()),
                    },
                    subdirs: false,
                }],
                "{location}"
            );
        }
    }

    #[test]
    fn a_project_lists_its_folders_and_the_layer_it_adds() {
        let text = "snapshot: lts-24.15\npackages: [app, lib]\nextra-deps:\n- split-0.2.5@rev:1\n- vendor/old\n- https://example.invalid/a.tar.gz\n- github: o/r\n  commit: abc\n  subdirs: [core]\nflags: {a: {b: true}}\ndrop-packages: [c]\nallow-newer: true\nallow-newer-deps: [d]\nnix: {enable: true}\nextra-package-dbs: []\ndocker: {}\nghc-options:\n";
        let other = |origin, revision: Option<&str>, subdirs| Dependency::Other {
            found: Other {
                origin,
                revision: revision.map(str::to_owned),
            },
            subdirs,
        };
        assert_eq!(
            project(text),
            Ok(Layer {
                allow_newer: true,
                allow_newer_deps: vec!["d".to_owned()],
                compiler: None,
                dropped: vec!["c".to_owned()],
                flags: BTreeMap::from([(
                    "a".to_owned(),
                    BTreeMap::from([("b".to_owned(), true)])
                )]),
                folders: vec!["app".to_owned(), "lib".to_owned()],
                packages: vec![
                    Dependency::Hackage(pinned("split", "0.2.5")),
                    other(Origin::File("vendor/old".to_owned()), None, false),
                    other(
                        Origin::Url("https://example.invalid/a.tar.gz".to_owned()),
                        None,
                        false
                    ),
                    other(
                        Origin::Git("https://github.com/o/r".to_owned()),
                        Some("abc"),
                        true
                    ),
                ],
                parent: Some(Parent::Url("https://raw.githubusercontent.com/commercialhaskell/stackage-snapshots/master/lts/24/15.yaml".to_owned())),
                settings: vec!["nix".to_owned()],
            })
        );
        assert_eq!(
            project("compiler: ghc-9.12.5\n").map(|found| found.folders),
            Ok(vec![".".to_owned()])
        );
        assert_eq!(
            layer("resolver: ghc-9.12.5\npackages:\n- hackage: a-1\n")
                .map(|found| (found.folders, found.packages)),
            Ok((Vec::new(), vec![Dependency::Hackage(pinned("a", "1"))]))
        );
    }

    #[test]
    fn a_layer_names_the_snapshot_below_it() {
        let stackage =
            "https://raw.githubusercontent.com/commercialhaskell/stackage-snapshots/master";
        for (snapshot, expected) in [
            ("ghc-9.12.5", Parent::Compiler("ghc-9.12.5".to_owned())),
            (
                "{compiler: ghc-9.12.5}",
                Parent::Compiler("ghc-9.12.5".to_owned()),
            ),
            (
                "nightly-2026-01-31",
                Parent::Url(format!("{stackage}/nightly/2026/1/31.yaml")),
            ),
            (
                "github:o/r:snapshots/a.yaml",
                Parent::Url(
                    "https://raw.githubusercontent.com/o/r/master/snapshots/a.yaml".to_owned(),
                ),
            ),
            (
                "https://example.invalid/a.yaml",
                Parent::Url("https://example.invalid/a.yaml".to_owned()),
            ),
            (
                "{url: 'https://example.invalid/a.yaml', sha256: 00}",
                Parent::Url("https://example.invalid/a.yaml".to_owned()),
            ),
            ("../own.yaml", Parent::File("../own.yaml".to_owned())),
            ("{filepath: own.yaml}", Parent::File("own.yaml".to_owned())),
        ] {
            assert_eq!(
                layer(&format!("snapshot: {snapshot}\n")).map(|found| found.parent),
                Ok(Some(expected)),
                "{snapshot}"
            );
        }
    }

    #[test]
    fn a_project_that_cannot_be_read_is_an_error() {
        for (text, message) in [
            ("packages: [.]\n", "neither a snapshot nor a compiler"),
            ("snapshot: lts-24\n", "lts-24 is not a snapshot"),
            ("snapshot: nightly-2026\n", "nightly-2026 is not a snapshot"),
            ("snapshot: {size: 1}\n", "the snapshot names no url"),
            (
                "snapshot: ghc-9.12.5\npackages: [{location: a}]\n",
                "an entry of packages is not a folder",
            ),
            (
                "snapshot: ghc-9.12.5\nextra-deps: [{name: a}]\n",
                "the package names no source",
            ),
            (
                "snapshot: ghc-9.12.5\nextra-deps: [{hackage: acme}]\n",
                "cannot read the hackage entry \"acme\"",
            ),
            (
                "snapshot: ghc-9.12.5\nextra-deps: [{hackage: ''}]\n",
                "cannot read the hackage entry \"\"",
            ),
            (
                "snapshot: ghc-9.12.5\nextra-deps: [{hackage: 'a-1@sha:00'}]\n",
                "cannot read the hackage entry \"a-1@sha:00\"",
            ),
            (
                "snapshot: ghc-9.12.5\nextra-deps: [{git: 1}]\n",
                "the package has no text as its git",
            ),
            ("snapshot: ghc-9.12.5\nflags: 1\n", "invalid type"),
            (
                "snapshot: ghc-9.12.5\n>>>>>>> b\n",
                "merge conflict marker on line 2",
            ),
            ("snapshot: [\n", "did not find expected"),
        ] {
            let error = project(text).expect_err(text).to_string();
            assert!(error.contains(message), "{text}: {error}");
        }
    }
}
