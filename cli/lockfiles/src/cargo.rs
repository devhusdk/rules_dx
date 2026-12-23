use alloc::collections::{BTreeMap, BTreeSet};
use cargo_lock::{SourceId, Version};
use serde::Deserialize;
use toml::Spanned;

use crate::{Error, checked, read_toml, spanned_error};

const CHECKSUM_DIGITS: usize = 64;
const CHECKSUM_KEY: &str = "checksum ";
const NEWEST_VERSION: i64 = 4;
const NO_CHECKSUM: &str = "<none>";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Git,
    Path,
    Registry,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub checksum: Option<String>,
    pub dependencies: Vec<String>,
    pub name: String,
    pub source: Option<Source>,
    pub version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    metadata: BTreeMap<String, Spanned<String>>,
    #[serde(default)]
    package: Vec<Entry>,
    #[serde(default)]
    patch: Patch,
    root: Option<Entry>,
    version: Option<Spanned<i64>>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    #[serde(default)]
    unused: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    checksum: Option<Spanned<String>>,
    #[serde(default)]
    dependencies: Vec<Spanned<String>>,
    name: Spanned<String>,
    replace: Option<Spanned<String>>,
    source: Option<Spanned<String>>,
    version: Spanned<String>,
}

struct Identity {
    name: String,
    source: Option<SourceId>,
    version: Version,
}

#[inline]
pub fn packages(input: &str) -> Result<Vec<Package>, Error> {
    let text = checked(input)?;
    let document: Document = read_toml(text)?;
    if let Some(ref version) = document.version
        && !(1..=NEWEST_VERSION).contains(version.get_ref())
    {
        let problem = format!(
            "unsupported Cargo.lock version {}; dx reads versions 1 to {NEWEST_VERSION}",
            version.get_ref()
        );
        return Err(spanned_error(text, version, &problem));
    }
    let entries: Vec<Entry> = document.root.into_iter().chain(document.package).collect();
    let known = identities(text, &entries)?;
    let _unused_patches = identities(text, &document.patch.unused)?;
    let mut packages = Vec::new();
    for (entry, identity) in entries.iter().zip(&known) {
        packages.push(package(text, entry, identity, &known)?);
    }
    for (key, value) in &document.metadata {
        let index = key
            .strip_prefix(CHECKSUM_KEY)
            .ok_or_else(|| format!("unknown metadata key `{key}`"))
            .and_then(|reference| find(&known, reference))
            .map_err(|problem| spanned_error(text, value, &problem))?;
        let checksum = if value.get_ref() == NO_CHECKSUM {
            None
        } else {
            Some(checked_checksum(text, value)?)
        };
        if let Some(package) = packages.get_mut(index) {
            if package.checksum.is_some() {
                let problem = format!("package `{}` has two checksums", package.name);
                return Err(spanned_error(text, value, &problem));
            }
            package.checksum = checksum;
        }
    }
    Ok(packages)
}

fn identities(text: &str, entries: &[Entry]) -> Result<Vec<Identity>, Error> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for entry in entries {
        let name = entry.name.get_ref();
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
        {
            let problem = format!("invalid package name `{name}`");
            return Err(spanned_error(text, &entry.name, &problem));
        }
        let version = Version::parse(entry.version.get_ref()).map_err(|error| {
            let problem = format!("package `{name}` has an invalid version: {error}");
            spanned_error(text, &entry.version, &problem)
        })?;
        let source = entry
            .source
            .as_ref()
            .map(|source| {
                SourceId::from_url(source.get_ref()).map_err(|error| {
                    let problem = format!("package `{name}` has an invalid source: {error}");
                    spanned_error(text, source, &problem)
                })
            })
            .transpose()?;
        let key = (
            name,
            version.clone(),
            entry.source.as_ref().map(Spanned::get_ref),
        );
        if !seen.insert(key) {
            let problem = format!("package `{name}` {version} is listed twice");
            return Err(spanned_error(text, &entry.name, &problem));
        }
        found.push(Identity {
            name: name.clone(),
            source,
            version,
        });
    }
    Ok(found)
}

fn package(
    text: &str,
    entry: &Entry,
    identity: &Identity,
    known: &[Identity],
) -> Result<Package, Error> {
    let mut dependencies = Vec::new();
    for reference in entry.dependencies.iter().chain(&entry.replace) {
        let index = find(known, reference.get_ref())
            .map_err(|problem| spanned_error(text, reference, &problem))?;
        dependencies.extend(known.get(index).map(|found| found.name.clone()));
    }
    let checksum = entry
        .checksum
        .as_ref()
        .map(|checksum| checked_checksum(text, checksum))
        .transpose()?;
    let source = identity.source.as_ref().map(|source| {
        if source.is_git() {
            Source::Git
        } else if source.is_path() {
            Source::Path
        } else {
            Source::Registry
        }
    });
    Ok(Package {
        checksum,
        dependencies,
        name: identity.name.clone(),
        source,
        version: identity.version.to_string(),
    })
}

fn checked_checksum(text: &str, checksum: &Spanned<String>) -> Result<String, Error> {
    let digits = checksum.get_ref();
    if digits.len() == CHECKSUM_DIGITS && digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(digits.clone());
    }
    let problem = format!("invalid checksum `{digits}`");
    Err(spanned_error(text, checksum, &problem))
}

fn find(known: &[Identity], reference: &str) -> Result<usize, String> {
    let invalid = || format!("invalid package reference `{reference}`");
    let mut parts = reference.splitn(3, ' ');
    let name = parts.next().unwrap_or_default();
    let version = parts
        .next()
        .map(Version::parse)
        .transpose()
        .map_err(|_error| invalid())?;
    let source = parts
        .next()
        .map(|part| {
            part.strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
                .and_then(|url| SourceId::from_url(url).ok())
                .ok_or_else(invalid)
        })
        .transpose()?;
    let matches: Vec<(usize, &Identity)> = known
        .iter()
        .enumerate()
        .filter(|&(_, identity)| {
            identity.name == name
                && version
                    .as_ref()
                    .is_none_or(|want| *want == identity.version)
                && (source.is_none() || source == identity.source)
        })
        .collect();
    let Some(&(first, first_match)) = matches.first() else {
        return Err(format!("`{reference}` is not a package in the lock"));
    };
    if matches.len() == 1 || source.is_some() {
        return Ok(first);
    }
    let one_version = matches
        .iter()
        .all(|(_, identity)| identity.version == first_match.version);
    matches
        .iter()
        .find(|(_, identity)| one_version && identity.source.is_none())
        .map(|&(index, _)| index)
        .ok_or_else(|| format!("`{reference}` matches several packages"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const CHECKSUM: &str = "9a86ed3f5f244b372d6b1a00b72ef7f8876d0bc6a78a4c9985c5361404151206";
    const CRATES: &str = "registry+https://github.com/rust-lang/crates.io-index";

    fn entry(name: &str, version: &str, rest: &str) -> String {
        format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n{rest}\n")
    }

    fn found(name: &str, version: &str, source: Option<Source>, dependencies: &[&str]) -> Package {
        Package {
            checksum: None,
            dependencies: dependencies.iter().map(|&item| item.to_owned()).collect(),
            name: name.to_owned(),
            source,
            version: version.to_owned(),
        }
    }

    #[test]
    fn packages_keep_their_sources_checksums_and_dependencies() {
        let sum = CHECKSUM;
        let text = [
            "version = 4\n\n".to_owned(),
            entry(
                "app",
                "0.1.0",
                "dependencies = [\"forked\", \"lib\", \"syn 1.0.0\", \"syn 2.0.0\"]",
            ),
            entry(
                "forked",
                "0.2.0",
                "source = \"git+https://example.com/forked?branch=main#abc123\"",
            ),
            entry("lib", "0.1.0", ""),
            entry(
                "syn",
                "1.0.0",
                &format!("source = \"{CRATES}\"\nchecksum = \"{sum}\""),
            ),
            entry("syn", "2.0.0", "source = \"sparse+https://index.example/\""),
            entry(
                "vendored",
                "1.0.0+build.1",
                "source = \"path+file:///vendored\"",
            ),
            "[[patch.unused]]\nname = \"spare\"\nversion = \"3.0.0\"\n".to_owned(),
        ]
        .concat();
        let wanted = vec![
            found("app", "0.1.0", None, &["forked", "lib", "syn", "syn"]),
            found("forked", "0.2.0", Some(Source::Git), &[]),
            found("lib", "0.1.0", None, &[]),
            Package {
                checksum: Some(sum.to_owned()),
                ..found("syn", "1.0.0", Some(Source::Registry), &[])
            },
            found("syn", "2.0.0", Some(Source::Registry), &[]),
            found("vendored", "1.0.0+build.1", Some(Source::Path), &[]),
        ];
        for form in [
            text.clone(),
            format!("\u{feff}{text}"),
            text.replace('\n', "\r\n"),
        ] {
            assert_eq!(packages(&form), Ok(wanted.clone()), "{form:?}");
        }
        for empty in ["", "version = 3\n", "version = 4\r\n"] {
            assert_eq!(packages(empty), Ok(Vec::new()), "{empty:?}");
        }
    }

    #[test]
    fn a_first_version_lock_keeps_its_root_and_its_metadata_checksums() {
        let sum = CHECKSUM;
        let text = format!(
            "[root]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\n \"forked 0.2.0 (git+https://example.com/forked)\",\n \"libc 0.2.1 ({CRATES})\",\n]\n\n{}{}[metadata]\n\"checksum forked 0.2.0 (git+https://example.com/forked)\" = \"<none>\"\n\"checksum libc 0.2.1 ({CRATES})\" = \"{sum}\"\n",
            entry(
                "forked",
                "0.2.0",
                "source = \"git+https://example.com/forked#abc123\""
            ),
            entry("libc", "0.2.1", &format!("source = \"{CRATES}\"")),
        );
        assert_eq!(
            packages(&text),
            Ok(vec![
                found("app", "0.1.0", None, &["forked", "libc"]),
                found("forked", "0.2.0", Some(Source::Git), &[]),
                Package {
                    checksum: Some(sum.to_owned()),
                    ..found("libc", "0.2.1", Some(Source::Registry), &[])
                },
            ])
        );
    }

    #[test]
    fn a_reference_prefers_the_local_package_of_one_version() {
        let registry = format!("source = \"{CRATES}\"");
        let text = [
            entry("app", "0.1.0", "dependencies = [\"a 1.0.0\"]"),
            entry("a", "1.0.0", &format!("{registry}\nreplace = \"a 1.0.0\"")),
            entry("a", "1.0.0", "dependencies = [\"app\"]"),
        ]
        .concat();
        let graph: Vec<Vec<String>> = packages(&text)
            .expect("parses")
            .into_iter()
            .map(|package| package.dependencies)
            .collect();
        assert_eq!(graph, [["a"], ["a"], ["app"]]);
    }

    #[test]
    fn a_lock_it_does_not_understand_is_an_error_with_its_line() {
        let sum = CHECKSUM;
        let registry = format!("source = \"{CRATES}\"");
        let good = entry("a", "1.0.0", &registry);
        let with = |rest: &str| entry("a", "1.0.0", rest);
        let metadata = |key: &str, value: &str| {
            format!("{good}[metadata]\n\"checksum {key}\" = \"{value}\"\n")
        };
        let cases: Vec<(String, &str, Option<usize>)> = vec![
            ("not toml [[[".to_owned(), "expected", Some(1)),
            ("version = 4\n<<<<<<< HEAD\n".to_owned(), "conflict", None),
            (
                "version = 0\n".to_owned(),
                "unsupported Cargo.lock version 0",
                Some(1),
            ),
            (
                "\nversion = 5\n".to_owned(),
                "unsupported Cargo.lock version 5",
                Some(2),
            ),
            (
                "\r\nversion = 5\r\n".to_owned(),
                "unsupported Cargo.lock version 5",
                Some(2),
            ),
            ("version = \"4\"\n".to_owned(), "invalid type", Some(1)),
            (
                "version = 4\nextra = 1\n".to_owned(),
                "unknown field `extra`",
                Some(2),
            ),
            ("package = \"a\"\n".to_owned(), "invalid type", Some(1)),
            ("package = [\"a\"]\n".to_owned(), "invalid type", Some(1)),
            (
                "[[package]]\nversion = \"1.0.0\"\n".to_owned(),
                "missing field `name`",
                Some(1),
            ),
            (
                "[[package]]\nname = \"a\"\n".to_owned(),
                "missing field `version`",
                Some(1),
            ),
            (
                "[[package]]\nname = 1\nversion = \"1.0.0\"\n".to_owned(),
                "invalid type",
                Some(2),
            ),
            (entry("", "1.0.0", ""), "invalid package name ``", Some(2)),
            (
                entry("a b", "1.0.0", ""),
                "invalid package name `a b`",
                Some(2),
            ),
            (entry("a", "one", ""), "`a` has an invalid version", Some(3)),
            (entry("a", "", ""), "`a` has an invalid version", Some(3)),
            (
                with("source = \"registry\""),
                "`a` has an invalid source",
                Some(4),
            ),
            (
                with("source = \"ftp+https://x\""),
                "`a` has an invalid source",
                Some(4),
            ),
            (with("source = 1"), "invalid type", Some(4)),
            (
                with("checksum = \"abc\""),
                "invalid checksum `abc`",
                Some(4),
            ),
            (
                with(&format!("checksum = \"{}\"", sum.replacen("9a", "+f", 1))),
                "invalid checksum",
                Some(4),
            ),
            (with("name = \"b\""), "duplicate key", Some(4)),
            (
                with("licence = \"MIT\""),
                "unknown field `licence`",
                Some(4),
            ),
            (with("dependencies = \"b\""), "invalid type", Some(4)),
            (with("dependencies = [1]"), "invalid type", Some(4)),
            (
                with("dependencies = [\n \"b\",\n]"),
                "`b` is not a package in the lock",
                Some(5),
            ),
            (
                with("dependencies = [\"a 2.0.0\"]"),
                "`a 2.0.0` is not a package in the lock",
                Some(4),
            ),
            (
                with("dependencies = [\"a 1.0.0 (registry+https://other.example/)\"]"),
                "is not a package in the lock",
                Some(4),
            ),
            (
                with("dependencies = [\"\"]"),
                "`` is not a package",
                Some(4),
            ),
            (
                with("dependencies = [\"a one\"]"),
                "invalid package reference `a one`",
                Some(4),
            ),
            (
                with("dependencies = [\"a 1.0.0 path\"]"),
                "invalid package reference `a 1.0.0 path`",
                Some(4),
            ),
            (
                with("replace = \"b\""),
                "`b` is not a package in the lock",
                Some(4),
            ),
            (
                format!(
                    "{good}{}{}",
                    entry("a", "2.0.0", ""),
                    entry("b", "1.0.0", "dependencies = [\"a\"]")
                ),
                "`a` matches several packages",
                Some(12),
            ),
            (
                format!(
                    "{good}{}{}",
                    entry("a", "1.0.0", "source = \"git+https://x.example/a#1\""),
                    entry("b", "1.0.0", "dependencies = [\"a 1.0.0\"]")
                ),
                "`a 1.0.0` matches several packages",
                Some(12),
            ),
            (
                format!("{good}{good}"),
                "`a` 1.0.0 is listed twice",
                Some(6),
            ),
            (
                format!(
                    "[root]\nname = \"b\"\nversion = \"1.0.0\"\n{}",
                    entry("b", "1.0.0", "")
                ),
                "`b` 1.0.0 is listed twice",
                Some(5),
            ),
            (
                "[[patch.unused]]\nname = \"a\"\nversion = \"one\"\n".to_owned(),
                "`a` has an invalid version",
                Some(3),
            ),
            (
                "[patch.crates-io]\na = 1\n".to_owned(),
                "unknown field `crates-io`",
                Some(1),
            ),
            (
                metadata("a 1.0.0", "abc"),
                "invalid checksum `abc`",
                Some(6),
            ),
            (
                metadata("b 1.0.0", sum),
                "`b 1.0.0` is not a package",
                Some(6),
            ),
            (
                format!(
                    "{}[metadata]\n\"checksum a 1.0.0\" = \"{sum}\"\n",
                    with(&format!("checksum = \"{sum}\""))
                ),
                "`a` has two checksums",
                Some(6),
            ),
            (
                "[metadata]\nnote = \"x\"\n".to_owned(),
                "unknown metadata key `note`",
                Some(2),
            ),
        ];
        for (text, message, line) in cases {
            let error = packages(&text).expect_err(&text);
            assert!(error.to_string().contains(message), "{text}\n{error}");
            assert_eq!(error.line(), line, "{text}\n{error}");
        }
    }

    #[test]
    fn a_lock_from_cargo_is_read() {
        let text = fs::read_to_string(env::var("CARGO_LOCKED").expect("fixture")).expect("text");
        let found = packages(&text).expect("parses");
        assert_eq!(found.len(), text.matches("[[package]]").count());
        assert_eq!(
            found
                .iter()
                .filter(|package| package.checksum.is_some())
                .count(),
            text.matches("\nchecksum = ").count()
        );
        assert!(found.iter().any(|package| !package.dependencies.is_empty()));
    }
}
