use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, DeserializeSeed, Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use yaml_serde::Value;

use crate::{Error, is_version, yaml};

const SHA256_DIGITS: usize = 64;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Git,
    Hosted,
    Path,
    Sdk,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub direct: bool,
    pub name: String,
    pub source: Source,
    pub version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    packages: Packages,
    #[serde(default, rename = "sdks")]
    _sdks: Sdks,
}

struct Packages(Vec<Package>);

#[derive(Default)]
struct Sdks;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    dependency: Dependency,
    description: Value,
    source: Source,
    version: String,
}

#[derive(Deserialize)]
enum Dependency {
    #[serde(rename = "direct dev")]
    Dev,
    #[serde(rename = "direct main")]
    Main,
    #[serde(rename = "direct overridden")]
    Overridden,
    #[serde(rename = "transitive")]
    Transitive,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hosted {
    name: String,
    sha256: Option<String>,
    #[serde(rename = "url")]
    _url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Git {
    #[serde(rename = "path")]
    _path: Option<String>,
    #[serde(rename = "ref")]
    _reference: Option<String>,
    #[serde(rename = "resolved-ref")]
    _resolved: String,
    #[serde(rename = "tag-pattern")]
    _tag_pattern: Option<String>,
    #[serde(rename = "url")]
    _url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Directory {
    #[serde(rename = "path")]
    _path: String,
    #[serde(rename = "relative")]
    _relative: bool,
}

struct EntryOf<'name> {
    name: &'name str,
    repeated: bool,
}

struct PackagesVisitor;

struct SdksVisitor;

impl<'de> Deserialize<'de> for Sdks {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(SdksVisitor)
    }
}

impl<'de> Visitor<'de> for SdksVisitor {
    type Value = Sdks;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a map of SDK constraints")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        let value = Value::deserialize(MapAccessDeserializer::new(map))?;
        yaml_serde::from_value::<BTreeMap<String, String>>(value)
            .map(|_constraints| Sdks)
            .map_err(A::Error::custom)
    }
}

impl<'de> Deserialize<'de> for Packages {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(PackagesVisitor)
    }
}

impl<'de> Visitor<'de> for PackagesVisitor {
    type Value = Packages;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a map of packages")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut seen = BTreeSet::new();
        let mut packages = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let repeated = !seen.insert(name.clone());
            packages.push(map.next_value_seed(EntryOf {
                name: &name,
                repeated,
            })?);
        }
        Ok(Packages(packages))
    }
}

impl<'de> DeserializeSeed<'de> for EntryOf<'_> {
    type Value = Package;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Package, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for EntryOf<'_> {
    type Value = Package;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "a map for package `{}`", self.name)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Package, A::Error> {
        let value = Value::deserialize(MapAccessDeserializer::new(map))?;
        self.package(value)
            .map_err(|problem| A::Error::custom(format!("package `{}`: {problem}", self.name)))
    }
}

impl EntryOf<'_> {
    fn package(&self, value: Value) -> Result<Package, String> {
        if !is_package_name(self.name) {
            return Err("invalid name".to_owned());
        }
        if self.repeated {
            return Err("listed twice".to_owned());
        }
        let entry: Entry = yaml_serde::from_value(value).map_err(|error| error.to_string())?;
        if !is_package_version(&entry.version) {
            return Err(format!("invalid version {:?}", entry.version));
        }
        match entry.source {
            Source::Git => drop(described::<Git>(entry.description)?),
            Source::Hosted => {
                let hosted: Hosted = described(entry.description)?;
                if hosted.name != self.name {
                    return Err(format!("the description names {:?}", hosted.name));
                }
                if hosted.sha256.is_some_and(|sha256| !is_sha256(&sha256)) {
                    return Err("invalid sha256".to_owned());
                }
            }
            Source::Path => drop(described::<Directory>(entry.description)?),
            Source::Sdk => drop(described::<String>(entry.description)?),
        }
        Ok(Package {
            direct: !matches!(entry.dependency, Dependency::Transitive),
            name: self.name.to_owned(),
            source: entry.source,
            version: entry.version,
        })
    }
}

#[inline]
pub fn packages(text: &str) -> Result<Vec<Package>, Error> {
    Ok(yaml::<Document>(text)?.packages.0)
}

fn described<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    yaml_serde::from_value(value).map_err(|error| format!("description: {error}"))
}

fn is_package_name(name: &str) -> bool {
    name.split('.').all(|part| {
        part.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    })
}

fn is_package_version(version: &str) -> bool {
    let (release, build) = version
        .split_once('+')
        .map_or((version, None), |(left, right)| (left, Some(right)));
    let (core, prerelease) = release
        .split_once('-')
        .map_or((release, None), |(left, right)| (left, Some(right)));
    core.split('.').count() == 3
        && is_version(core)
        && [prerelease, build].into_iter().flatten().all(is_suffix)
}

fn is_suffix(text: &str) -> bool {
    text.split('.').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    })
}

fn is_sha256(text: &str) -> bool {
    text.len() == SHA256_DIGITS && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const HOSTED: &str = "    dependency: \"direct main\"\n    description:\n      name: a\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"1.0.0\"\n";

    fn found(name: &str, version: &str, source: Source, direct: bool) -> Package {
        Package {
            direct,
            name: name.to_owned(),
            source,
            version: version.to_owned(),
        }
    }

    fn entry(dependency: &str, description: &str, source: &str, version: &str) -> String {
        format!(
            "    dependency: {dependency}\n    description: {description}\n    source: {source}\n    version: {version}\n"
        )
    }

    #[test]
    fn packages_keep_their_source_version_and_kind() {
        let text = [
            "# Generated by pub\npackages:\n  a:\n".to_owned(),
            HOSTED.replace(
                "      url",
                &format!("      sha256: {}\n      url", "0aF9".repeat(16)),
            ),
            "  b_2:\n".to_owned(),
            entry("\"direct dev\"", "{url: \"https://example.com/b\", ref: main, resolved-ref: \"0123\", path: \".\"}", "git", "\"0.1.0-dev.1+2\""),
            "  _c:\n".to_owned(),
            entry("transitive", "{url: \"../c\", tag-pattern: \"v{{version}}\", resolved-ref: \"0123\", path: \".\"}", "git", "\"1.0.0\""),
            "  d.e:\n".to_owned(),
            entry("\"direct overridden\"", "{path: \"../d\", relative: true}", "path", "\"0.0.1\""),
            "  flutter:\n".to_owned(),
            entry("\"direct main\"", "flutter", "sdk", "\"0.0.0\""),
            "sdks:\n  dart: \">=3.0.0 <4.0.0\"\n".to_owned(),
        ]
        .concat();
        let wanted = vec![
            found("a", "1.0.0", Source::Hosted, true),
            found("b_2", "0.1.0-dev.1+2", Source::Git, true),
            found("_c", "1.0.0", Source::Git, false),
            found("d.e", "0.0.1", Source::Path, true),
            found("flutter", "0.0.0", Source::Sdk, true),
        ];
        for form in [
            text.clone(),
            format!("\u{feff}{text}"),
            text.replace('\n', "\r\n"),
        ] {
            assert_eq!(packages(&form), Ok(wanted.clone()), "{form:?}");
        }
        for empty in ["packages: {}\n", "packages: {}\nsdks: {}\n"] {
            assert_eq!(packages(empty), Ok(Vec::new()), "{empty}");
        }
    }

    #[test]
    fn a_lock_it_does_not_understand_is_an_error_with_its_line() {
        let long = "0".repeat(SHA256_DIGITS);
        let tops = [
            ("", "missing field `packages`", Some(1)),
            ("sdks: {}\n", "missing field `packages`", Some(1)),
            ("[]\n", "invalid type", Some(1)),
            ("packages:\n", "invalid type", Some(1)),
            ("packages: []\n", "invalid type", Some(1)),
            ("packages: [\n", "invalid type", Some(1)),
            ("packages: {\n", "did not find expected", Some(2)),
            (
                "packages: {}\npackages: {}\n",
                "duplicate field `packages`",
                Some(1),
            ),
            ("packages: {}\nextra: 1\n", "unknown field `extra`", Some(2)),
            (
                "packages: {}\nsdks: 1\n",
                "a map of SDK constraints",
                Some(2),
            ),
            ("packages: {}\nsdks:\n", "a map of SDK constraints", Some(2)),
            (
                "packages: {}\nsdks:\n  dart: 3\n",
                "sdks: invalid type",
                Some(3),
            ),
            (
                "packages: {}\nsdks:\n  dart: a\n  dart: a\n",
                "duplicate",
                Some(3),
            ),
            ("packages: {}\n>>>>>>> theirs\n", "conflict", None),
            ("packages:\n  a: 1\n", "a map for package `a`", Some(2)),
            ("packages:\n  a:\n", "a map for package `a`", Some(2)),
        ];
        let changes = [
            (
                "    dependency: \"direct main\"\n",
                "",
                "missing field `dependency`",
            ),
            ("    source: hosted\n", "", "missing field `source`"),
            ("    version: \"1.0.0\"\n", "", "missing field `version`"),
            ("direct main", "direct", "unknown variant `direct`"),
            ("\"direct main\"", "1", "invalid type"),
            (
                "source: hosted",
                "source: mystery",
                "unknown variant `mystery`",
            ),
            ("source: hosted", "source: 1", "invalid type"),
            ("source: hosted", "source:", "invalid type"),
            (
                "source: hosted",
                "source: path",
                "description: unknown field `name`",
            ),
            (
                "source: hosted",
                "source: git",
                "description: unknown field `name`",
            ),
            ("source: hosted", "source: sdk", "description: invalid type"),
            (
                "source: hosted",
                "source: hosted\n    source: hosted",
                "duplicate",
            ),
            (
                "source: hosted",
                "source: hosted\n    extra: 1",
                "unknown field `extra`",
            ),
            ("\"1.0.0\"", "1.0", "invalid type"),
            ("\"1.0.0\"", "\"\"", "invalid version \"\""),
            ("\"1.0.0\"", "\"1.0\"", "invalid version \"1.0\""),
            ("\"1.0.0\"", "\"1.0.0-\"", "invalid version \"1.0.0-\""),
            (
                "\"1.0.0\"",
                "\"1.0.0+a_b\"",
                "invalid version \"1.0.0+a_b\"",
            ),
            ("\"1.0.0\"", "banana", "invalid version \"banana\""),
            ("      name: a\n", "", "description: missing field `name`"),
            ("name: a", "name: b", "the description names \"b\""),
            (
                "      url: \"https://pub.dev\"\n",
                "",
                "description: missing field `url`",
            ),
            (
                "url: ",
                "extra: 1\n      url: ",
                "description: unknown field `extra`",
            ),
            ("url: ", "sha256: \"00\"\n      url: ", "invalid sha256"),
            ("url: ", "sha256: 12\n      url: ", "description: "),
        ];
        let entries = [
            (
                entry("transitive", "a", "hosted", "\"1.0.0\""),
                "description: invalid type",
            ),
            (
                entry("transitive", "{url: x}", "git", "\"1.0.0\""),
                "description: missing field `resolved-ref`",
            ),
            (
                entry("transitive", "{path: x}", "path", "\"1.0.0\""),
                "description: missing field `relative`",
            ),
            (
                entry(
                    "transitive",
                    "{path: x, relative: \"yes\"}",
                    "path",
                    "\"1.0.0\"",
                ),
                "description: ",
            ),
            (
                entry("transitive", "1", "sdk", "\"1.0.0\""),
                "description: invalid type",
            ),
            (
                HOSTED.replace("url: ", &format!("sha256: \"{long}0\"\n      url: ")),
                "invalid sha256",
            ),
            (
                HOSTED.replace(
                    "url: ",
                    &format!("sha256: \"g{}\"\n      url: ", &long[1..]),
                ),
                "invalid sha256",
            ),
        ];
        let names = ["\"\"", "\"a b\"", "a-b", "2a", "a..b"].map(|name| {
            (
                format!("packages:\n  {name}:\n{HOSTED}"),
                format!("package `{}`: invalid name", name.trim_matches('"')),
                Some(3),
            )
        });
        let twice = [(
            format!("packages:\n  a:\n{HOSTED}  a:\n{HOSTED}"),
            "package `a`: listed twice".to_owned(),
            Some(10),
        )];
        let cases = tops
            .into_iter()
            .map(|(text, message, line)| (text.to_owned(), message.to_owned(), line))
            .chain(
                changes
                    .into_iter()
                    .map(|(from, to, message)| {
                        assert!(HOSTED.contains(from), "{from}");
                        (HOSTED.replacen(from, to, 1), message)
                    })
                    .chain(entries)
                    .map(|(text, message)| {
                        (
                            format!("packages:\n  a:\n{text}"),
                            message.to_owned(),
                            Some(3),
                        )
                    }),
            )
            .chain(names)
            .chain(twice);
        let repeated_field = [(
            format!(
                "packages:\n  a:\n{}",
                HOSTED.replace("name: a", "name: a\n      name: a")
            ),
            "duplicate entry with key \"name\"".to_owned(),
            Some(5),
        )];
        for (text, message, line) in cases.chain(repeated_field) {
            for form in [text.clone(), text.replace('\n', "\r\n")] {
                let error = packages(&form).expect_err(&form);
                assert!(error.to_string().contains(&message), "{form}\n{error}");
                assert_eq!(error.line(), line, "{form}\n{error}");
            }
        }
    }

    #[test]
    fn a_lock_from_pub_is_read() {
        let text = fs::read_to_string(env::var("PUB_LOCKED").expect("fixture")).expect("text");
        let found = packages(&text).expect("parses");
        assert_eq!(found.len(), text.matches("\n    source: ").count());
        assert!(found.iter().any(|package| package.direct));
        assert!(found.iter().any(|package| !package.direct));
    }
}
