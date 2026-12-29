use alloc::collections::{BTreeMap, BTreeSet};
use serde::Deserialize as _;
use yaml_serde::{Deserializer, Mapping, Value};

use crate::{Error, checked};

mod omissions;
mod peers;

pub use omissions::{Absence, Doubt, Omissions};
pub use peers::{PeerState, Unmet, peer_state};

const DEPENDENCY_SECTIONS: [&str; 3] = ["dependencies", "optionalDependencies", "devDependencies"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub specifier: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Package {
    pub has_bin: bool,
    pub name: String,
    pub reference: String,
    pub resolution: BTreeMap<String, String>,
    pub version: Option<String>,
}

impl Package {
    #[inline]
    #[must_use]
    pub fn is_from_registry(&self) -> bool {
        is_registry_reference(&self.reference)
    }
}

fn is_registry_reference(reference: &str) -> bool {
    !reference.contains(':')
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Link {
    pub importer: String,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lock {
    pub importers: BTreeMap<String, Vec<Dependency>>,
    pub links: Vec<Link>,
    pub omissions: Omissions,
    pub packages: Vec<Package>,
    pub peers: BTreeMap<String, BTreeSet<String>>,
    pub transitive_peers: BTreeMap<String, BTreeSet<String>>,
}

impl Lock {
    #[inline]
    pub fn needed_peers(
        &self,
        entries: &[Dependency],
        is_used: &dyn Fn(&str) -> bool,
    ) -> Result<BTreeSet<&str>, Error> {
        let mut queue: Vec<&Dependency> = entries
            .iter()
            .filter(|entry| is_used(&entry.name))
            .collect();
        let mut needed = BTreeSet::new();
        while let Some(dependency) = queue.pop() {
            for peer in self.peers_of(dependency)? {
                if needed.insert(peer) {
                    queue.extend(entries.iter().filter(|entry| entry.name == peer));
                }
            }
        }
        Ok(needed)
    }

    fn peers_of(&self, dependency: &Dependency) -> Result<Vec<&str>, Error> {
        let Some(key) = locked_key(&dependency.name, &dependency.version) else {
            return Ok(Vec::new());
        };
        let package = split_key(&key).map(|(name, reference)| format!("{name}@{reference}"));
        let own = package
            .as_ref()
            .and_then(|found| self.peers.get(found))
            .ok_or_else(|| Error::new(format!("no package `{key}`")))?;
        let transitive = self
            .transitive_peers
            .get(&key)
            .ok_or_else(|| Error::new(format!("no snapshot `{key}`")))?;
        Ok(own.iter().chain(transitive).map(String::as_str).collect())
    }
}

fn locked_key(name: &str, version: &str) -> Option<String> {
    if version.starts_with("link:") {
        return None;
    }
    let before_at = version.split_once('@').map(|(before, _)| before);
    if before_at.is_some_and(|before| !before.contains([':', '('])) {
        return Some(version.to_owned());
    }
    Some(format!("{name}@{version}"))
}

const BUILD_KEYS: [&str; 2] = ["allowBuilds", "onlyBuiltDependencies"];

fn declares_builds(text: &str) -> Result<bool, Error> {
    let mut found = false;
    for document in Deserializer::from_str(text) {
        let value = Value::deserialize(document).map_err(|error| Error {
            line: error.location().map(|location| location.line()),
            message: error.to_string(),
        })?;
        if value.is_null() {
            continue;
        }
        let root = mapping(&value, "pnpm workspace")?;
        found |= BUILD_KEYS.iter().any(|key| root.contains_key(*key));
    }
    Ok(found)
}

#[inline]
pub fn with_build_settings(workspace: &str) -> Result<Option<String>, Error> {
    if declares_builds(checked(workspace)?)? {
        return Ok(None);
    }
    let separator = if workspace.is_empty() || workspace.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let edited = format!("{workspace}{separator}allowBuilds: {{}}\n");
    if declares_builds(&edited).unwrap_or(false) {
        Ok(Some(edited))
    } else {
        Err(Error::new("add `allowBuilds: {}` to it by hand"))
    }
}

#[inline]
pub fn lock(text: &str) -> Result<Option<Lock>, Error> {
    let mut lock = None;
    for value in documents(text)? {
        read_document(&value, lock.get_or_insert_default())?;
    }
    Ok(lock)
}

fn documents(text: &str) -> Result<Vec<Value>, Error> {
    let mut found = Vec::new();
    for document in Deserializer::from_str(checked(text)?) {
        let value = Value::deserialize(document).map_err(|error| Error {
            line: error.location().map(|location| location.line()),
            message: error.to_string(),
        })?;
        if !value.is_null() {
            found.push(value);
        }
    }
    Ok(found)
}

fn read_document(value: &Value, lock: &mut Lock) -> Result<(), Error> {
    let root = mapping(value, "pnpm lock")?;
    check_version(root)?;
    lock.omissions.read(root)?;
    if let Some(importers) = section(root, "importers", "importers")? {
        for (key, body) in importers {
            let importer = text_key(key, "importers")?;
            read_importer(importer, body, lock)?;
        }
    } else if DEPENDENCY_SECTIONS
        .iter()
        .any(|field| root.contains_key(*field))
    {
        read_importer(".", value, lock)?;
    }
    for (key, detail) in section(root, "packages", "packages")?.into_iter().flatten() {
        let package_key = text_key(key, "packages")?;
        let found = package(package_key, detail)?;
        let place = format!("package '{package_key}' peerDependencies");
        let mut peers = BTreeSet::new();
        if let Some(fields) = detail.as_mapping() {
            for (name, _) in section(fields, "peerDependencies", &place)?
                .into_iter()
                .flatten()
            {
                let _new = peers.insert(text_key(name, &place)?.to_owned());
            }
        }
        lock.peers
            .entry(format!("{}@{}", found.name, found.reference))
            .or_default()
            .append(&mut peers);
        lock.packages.push(found);
    }
    for (key, detail) in section(root, "snapshots", "snapshots")?
        .into_iter()
        .flatten()
    {
        let snapshot_key = text_key(key, "snapshots")?;
        let transitive = lock
            .transitive_peers
            .entry(snapshot_key.to_owned())
            .or_default();
        if detail.is_null() {
            continue;
        }
        let place = format!("snapshot '{snapshot_key}'");
        let snapshot = mapping(detail, &place)?;
        note_transitive_peers(snapshot, &place, transitive)?;
        for field in ["dependencies", "optionalDependencies"] {
            let field_place = format!("{place} {field}");
            for (name, locked) in section(snapshot, field, &field_place)?
                .into_iter()
                .flatten()
            {
                let version = text_key(locked, &field_place)?;
                note_link(".", text_key(name, &field_place)?, version, lock);
            }
        }
    }
    Ok(())
}

fn note_transitive_peers(
    snapshot: &Mapping,
    place: &str,
    peers: &mut BTreeSet<String>,
) -> Result<(), Error> {
    const FIELD: &str = "transitivePeerDependencies";
    let Some(value) = snapshot.get(FIELD).filter(|value| !value.is_null()) else {
        return Ok(());
    };
    let names = value
        .as_sequence()
        .ok_or_else(|| Error::new(format!("{place} {FIELD} must be a list")))?;
    for name in names {
        let text = name
            .as_str()
            .ok_or_else(|| Error::new(format!("{place} {FIELD} has a non-string name")))?;
        let _new = peers.insert(text.to_owned());
    }
    Ok(())
}

fn note_link(importer: &str, name: &str, version: &str, lock: &mut Lock) {
    if let Some(path) = version.strip_prefix("link:") {
        lock.links.push(Link {
            importer: importer.to_owned(),
            name: name.to_owned(),
            path: path.to_owned(),
        });
    }
}

fn check_version(root: &Mapping) -> Result<(), Error> {
    let version = match root.get("lockfileVersion") {
        Some(Value::String(version)) => version.clone(),
        Some(Value::Number(version)) => version.to_string(),
        _ => "(missing)".to_owned(),
    };
    if version.split('.').next() == Some("9") {
        return Ok(());
    }
    Err(Error::new(format!(
        "unsupported pnpm lockfileVersion {version}; dx reads lockfileVersion 9.0"
    )))
}

fn read_importer(key: &str, body: &Value, lock: &mut Lock) -> Result<(), Error> {
    let mut entries = Vec::new();
    let importer = if body.is_null() {
        &Mapping::new()
    } else {
        mapping(body, &format!("importer '{key}'"))?
    };
    for field in DEPENDENCY_SECTIONS {
        let place = format!("importer '{key}' {field}");
        for (name_key, value) in section(importer, field, &place)?.into_iter().flatten() {
            let name = text_key(name_key, &place)?;
            let context = format!("{place}.{name}");
            let entry = mapping(value, &context)?;
            let specifier = string_field(entry, "specifier", &context)?;
            let version = string_field(entry, "version", &context)?;
            if version.trim().is_empty() {
                return Err(Error::new(format!("{context} has an empty version")));
            }
            note_link(key, name, &version, lock);
            entries.push(Dependency {
                name: name.to_owned(),
                specifier,
                version,
            });
        }
    }
    lock.importers
        .entry(key.to_owned())
        .or_default()
        .append(&mut entries);
    Ok(())
}

fn package(key: &str, detail: &Value) -> Result<Package, Error> {
    let (name, reference) =
        split_key(key).ok_or_else(|| Error::new(format!("cannot resolve package key `{key}`")))?;
    let resolution = detail
        .get("resolution")
        .and_then(Value::as_mapping)
        .into_iter()
        .flatten()
        .filter_map(|(field, value)| Some((field.as_str()?.to_owned(), value.as_str()?.to_owned())))
        .collect();
    let version = detail
        .get("version")
        .and_then(Value::as_str)
        .or_else(|| is_registry_reference(reference).then_some(reference));
    Ok(Package {
        has_bin: detail.get("hasBin").and_then(Value::as_bool) == Some(true),
        name: name.to_owned(),
        reference: reference.to_owned(),
        resolution,
        version: version.map(str::to_owned),
    })
}

fn split_key(key: &str) -> Option<(&str, &str)> {
    let (at, _) = key.char_indices().skip(1).find(|&(_, ch)| ch == '@')?;
    let (name, rest) = key.split_at_checked(at)?;
    let reference = rest.strip_prefix('@')?.split('(').next()?;
    (!reference.is_empty()).then_some((name, reference))
}

fn mapping<'value>(value: &'value Value, place: &str) -> Result<&'value Mapping, Error> {
    value
        .as_mapping()
        .ok_or_else(|| Error::new(format!("{place} must be a mapping")))
}

fn section<'value>(
    parent: &'value Mapping,
    field: &str,
    place: &str,
) -> Result<Option<&'value Mapping>, Error> {
    parent
        .get(field)
        .filter(|value| !value.is_null())
        .map(|value| mapping(value, place))
        .transpose()
}

fn text_key<'value>(key: &'value Value, place: &str) -> Result<&'value str, Error> {
    key.as_str()
        .ok_or_else(|| Error::new(format!("{place} has a non-string key")))
}

fn string_field(entry: &Mapping, field: &str, place: &str) -> Result<String, Error> {
    entry
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::new(format!("{place} needs a string {field}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_document_adds_its_importers_and_packages() {
        let text = "---\nlockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      a: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  a@1.0.0:\n    resolution: {integrity: sha512-a}\n---\nlockfileVersion: 9.0\nimporters:\n  .:\n    devDependencies:\n      '@s/b':\n        specifier: ^2.0.0\n        version: 2.0.0(a@1.0.0)\n  web: null\npackages:\n  '@s/b@2.0.0': {hasBin: true}\n---\n";
        let dependency = |name: &str, specifier: &str, version: &str| Dependency {
            name: name.to_owned(),
            specifier: specifier.to_owned(),
            version: version.to_owned(),
        };
        let package = |name: &str, version: &str, resolution: &[(&str, &str)]| Package {
            has_bin: name == "@s/b",
            name: name.to_owned(),
            reference: version.to_owned(),
            resolution: resolution
                .iter()
                .map(|&(field, value)| (field.to_owned(), value.to_owned()))
                .collect(),
            version: Some(version.to_owned()),
        };
        assert_eq!(
            lock(text),
            Ok(Some(Lock {
                importers: BTreeMap::from([
                    (
                        ".".to_owned(),
                        vec![
                            dependency("a", "^1.0.0", "1.0.0"),
                            dependency("@s/b", "^2.0.0", "2.0.0(a@1.0.0)"),
                        ]
                    ),
                    ("web".to_owned(), Vec::new()),
                ]),
                links: Vec::new(),
                omissions: Omissions::default(),
                packages: vec![
                    package("a", "1.0.0", &[("integrity", "sha512-a")]),
                    package("@s/b", "2.0.0", &[]),
                ],
                peers: BTreeMap::from([
                    ("a@1.0.0".to_owned(), BTreeSet::new()),
                    ("@s/b@2.0.0".to_owned(), BTreeSet::new()),
                ]),
                transitive_peers: BTreeMap::new(),
            }))
        );
    }

    #[test]
    fn a_package_from_elsewhere_takes_the_version_the_lock_records() {
        for (entry, reference, version, from_registry) in [
            ("foo@1.2.0: {}", "1.2.0", Some("1.2.0"), true),
            (
                "foo@https://host/foo.tgz: {version: 1.2.0}",
                "https://host/foo.tgz",
                Some("1.2.0"),
                false,
            ),
            (
                "foo@file:foo.tgz: {version: 1.2.0}",
                "file:foo.tgz",
                Some("1.2.0"),
                false,
            ),
            (
                "foo@git+https://host/foo.git#abc: {}",
                "git+https://host/foo.git#abc",
                None,
                false,
            ),
        ] {
            let text = format!("lockfileVersion: '9.0'\npackages:\n  {entry}\n");
            let packages = lock(&text).expect(entry).expect(entry).packages;
            assert_eq!(packages.len(), 1, "{entry}");
            assert_eq!(packages[0].reference, reference, "{entry}");
            assert_eq!(packages[0].version.as_deref(), version, "{entry}");
            assert_eq!(packages[0].is_from_registry(), from_registry, "{entry}");
        }
    }

    #[test]
    fn an_empty_specifier_is_read() {
        let text = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      is-number:\n        specifier: ''\n        version: 7.0.0\n";
        assert_eq!(
            lock(text),
            Ok(Some(Lock {
                importers: BTreeMap::from([(
                    ".".to_owned(),
                    vec![Dependency {
                        name: "is-number".to_owned(),
                        specifier: String::new(),
                        version: "7.0.0".to_owned(),
                    }]
                )]),
                links: Vec::new(),
                omissions: Omissions::default(),
                packages: Vec::new(),
                peers: BTreeMap::new(),
                transitive_peers: BTreeMap::new(),
            }))
        );
    }

    #[test]
    fn a_link_keeps_the_folder_it_starts_from() {
        let text = "lockfileVersion: '9.0'\nimporters:\n  web:\n    dependencies:\n      a: {specifier: 'link:../a', version: 'link:../a'}\n      b: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  b@1.0.0: {}\nsnapshots:\n  b@1.0.0:\n    dependencies: {c: 'link:../c', d: 1.0.0}\n    optionalDependencies: {e: 'link:e'}\n  d@1.0.0: {}\n";
        let link = |importer: &str, name: &str, path: &str| Link {
            importer: importer.to_owned(),
            name: name.to_owned(),
            path: path.to_owned(),
        };
        assert_eq!(
            lock(text).expect(text).expect(text).links,
            [
                link("web", "a", "../a"),
                link(".", "c", "../c"),
                link(".", "e", "e"),
            ]
        );
    }

    #[test]
    fn a_used_package_needs_its_peers_and_those_its_dependencies_pass_on() {
        const TEXT: &str = "\
lockfileVersion: '9.0'
importers:
  web:
    dependencies:
      react: {specifier: ^18.0.0, version: 18.0.0}
      react-dom: {specifier: ^18.0.0, version: 18.0.0(react@18.0.0)}
      dom-alias: {specifier: 'npm:react-dom@^18.0.0', version: react-dom@18.0.0(react@18.0.0)}
      tool: {specifier: 'npm:@acme/tool@^1.0.0', version: '@acme/tool@1.0.0(typescript@5.0.0)'}
      typescript: {specifier: ^5.0.0, version: 5.0.0}
      ui: {specifier: ^1.0.0, version: 1.0.0(react-dom@18.0.0(react@18.0.0))(react@18.0.0)}
      wrapper: {specifier: ^1.0.0, version: 1.0.0(react@18.0.0)}
      local: {specifier: 'link:../local', version: 'link:../local'}
      archive: {specifier: 'file:a.tgz', version: 'file:a.tgz(react@18.0.0)'}
packages:
  react@18.0.0: {}
  react-dom@18.0.0:
    peerDependencies: {react: ^18.0.0}
  '@acme/tool@1.0.0':
    peerDependencies: {typescript: '*'}
    peerDependenciesMeta: {typescript: {optional: true}}
  typescript@5.0.0: {}
  ui@1.0.0:
    peerDependencies: {react-dom: '*'}
  wrapper@1.0.0: {}
  archive@file:a.tgz:
    peerDependencies: {react: '*'}
snapshots:
  react@18.0.0: {}
  react-dom@18.0.0(react@18.0.0): {}
  '@acme/tool@1.0.0(typescript@5.0.0)': {}
  typescript@5.0.0: {}
  ui@1.0.0(react-dom@18.0.0(react@18.0.0))(react@18.0.0): {}
  wrapper@1.0.0(react@18.0.0):
    transitivePeerDependencies: [react, supports-color]
  archive@file:a.tgz(react@18.0.0): {}
";
        let found = lock(TEXT).expect("lock").expect("content");
        let entries = &found.importers["web"];
        for (used, needed) in [
            ("react", &[][..]),
            ("react-dom", &["react"]),
            ("dom-alias", &["react"]),
            ("tool", &["typescript"]),
            ("ui", &["react", "react-dom"]),
            ("wrapper", &["react", "supports-color"]),
            ("local", &[]),
            ("archive", &["react"]),
            ("undeclared", &[]),
        ] {
            let peers = found.needed_peers(entries, &|name| name == used);
            assert_eq!(peers, Ok(needed.iter().copied().collect()), "{used}");
        }
    }

    #[test]
    fn a_used_package_the_lock_does_not_describe_is_an_error() {
        const IMPORTER: &str = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      a: {specifier: ^1.0.0, version: 1.0.0(b@1.0.0)}\n";
        for (rest, message) in [
            ("", "no package `a@1.0.0(b@1.0.0)`"),
            (
                "snapshots:\n  a@1.0.0(b@1.0.0): {}\n",
                "no package `a@1.0.0(b@1.0.0)`",
            ),
            (
                "packages:\n  a@1.0.0: {}\n",
                "no snapshot `a@1.0.0(b@1.0.0)`",
            ),
            (
                "packages:\n  a@1.0.0: {}\nsnapshots:\n  a@1.0.0: {}\n",
                "no snapshot `a@1.0.0(b@1.0.0)`",
            ),
        ] {
            let found = lock(&format!("{IMPORTER}{rest}"))
                .expect(message)
                .expect(message);
            let entries = &found.importers["."];
            assert_eq!(
                found.needed_peers(entries, &|_| true),
                Err(Error::new(message)),
                "{rest}"
            );
            assert_eq!(
                found.needed_peers(entries, &|_| false),
                Ok(BTreeSet::new()),
                "{rest}"
            );
        }
    }

    #[test]
    fn a_text_without_content_holds_no_lock() {
        for text in ["", " \n", "null\n", "---\nnull\n...\n", "# note\n"] {
            assert_eq!(lock(text), Ok(None), "{text}");
        }
    }

    #[test]
    fn a_package_key_splits_after_its_name() {
        for (key, expected) in [
            (
                "@babel/core@7.29.7(@babel/types@7.0.0)",
                Some(("@babel/core", "7.29.7")),
            ),
            (
                "@scope/demo@1.0.0-beta",
                Some(("@scope/demo", "1.0.0-beta")),
            ),
            (
                "dep@git+ssh://git@github.com/o/r.git#abc",
                Some(("dep", "git+ssh://git@github.com/o/r.git#abc")),
            ),
            ("my-jest@30.2.0", Some(("my-jest", "30.2.0"))),
            (
                "some-pkg@link:../some-pkg",
                Some(("some-pkg", "link:../some-pkg")),
            ),
            ("", None),
            ("@", None),
            ("@scope/demo", None),
            ("@scope/demo@", None),
            ("demo", None),
            ("demo@", None),
        ] {
            assert_eq!(split_key(key), expected, "{key}");
        }
    }

    #[test]
    fn a_lock_that_cannot_be_read_is_an_error() {
        for (body, message, line) in [
            (
                "packages: [\n",
                "did not find expected node content",
                Some(3),
            ),
            ("importers: [1]\n", "importers must be a mapping", None),
            (
                "importers:\n  .: 3\n",
                "importer '.' must be a mapping",
                None,
            ),
            (
                "importers:\n  .:\n    dependencies: {a: {specifier: ^1.0.0}}\n",
                "importer '.' dependencies.a needs a string version",
                None,
            ),
            (
                "importers:\n  .:\n    dependencies: {a: {specifier: '', version: ''}}\n",
                "importer '.' dependencies.a has an empty version",
                None,
            ),
            ("packages: [a]\n", "packages must be a mapping", None),
            (
                "packages:\n  42: {}\n",
                "packages has a non-string key",
                None,
            ),
            (
                "packages:\n  react: {}\n",
                "cannot resolve package key `react`",
                None,
            ),
            (
                "packages:\n  a@1.0.0: {peerDependencies: [b]}\n",
                "package 'a@1.0.0' peerDependencies must be a mapping",
                None,
            ),
            (
                "snapshots:\n  a@1.0.0: {transitivePeerDependencies: {b: 1}}\n",
                "snapshot 'a@1.0.0' transitivePeerDependencies must be a list",
                None,
            ),
            (
                "snapshots:\n  a@1.0.0: {transitivePeerDependencies: [1]}\n",
                "snapshot 'a@1.0.0' transitivePeerDependencies has a non-string name",
                None,
            ),
            (
                "---\nlockfileVersion: 6.0\n",
                "unsupported pnpm lockfileVersion 6.0; dx reads lockfileVersion 9.0",
                None,
            ),
        ] {
            let error = lock(&format!("lockfileVersion: '9.0'\n{body}")).expect_err(body);
            assert!(error.to_string().contains(message), "{body}: {error}");
            assert_eq!(error.line(), line, "{body}");
        }
        for text in ["42\n", "[one, two]\n"] {
            assert_eq!(lock(text), Err(Error::new("pnpm lock must be a mapping")));
        }
        assert_eq!(
            lock("packages: {}\n"),
            Err(Error::new(
                "unsupported pnpm lockfileVersion (missing); dx reads lockfileVersion 9.0"
            ))
        );
    }

    #[test]
    fn build_settings_are_added_once_and_only_to_a_mapping() {
        for (workspace, edited) in [
            ("", Some("allowBuilds: {}\n")),
            (
                "packages:\n  - a\n",
                Some("packages:\n  - a\nallowBuilds: {}\n"),
            ),
            ("allowBuilds:\n  a: true\n", None),
            ("onlyBuiltDependencies: [a]\n", None),
        ] {
            assert_eq!(
                with_build_settings(workspace),
                Ok(edited.map(str::to_owned)),
                "{workspace}"
            );
        }
        for workspace in ["{packages: []}\n", "[a]\n", "a: [\n"] {
            assert!(with_build_settings(workspace).is_err(), "{workspace}");
        }
    }
}
