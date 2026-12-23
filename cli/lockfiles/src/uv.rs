use alloc::collections::{BTreeMap, BTreeSet};
use core::str::FromStr as _;
use dx_ecosystems::pep503_name;
use pep440_rs::Version;
use serde::Deserialize;
use toml::{Spanned, Value};

use crate::{Error, checked, read_toml, spanned_error};

const LOCK_KEYS: [(&str, &str); 13] = [
    ("conflicts", "array"),
    ("distribution", "array"),
    ("environment-markers", "array"),
    ("manifest", "table"),
    ("options", "table"),
    ("package", "array"),
    ("required-markers", "array"),
    ("requires-preview-features", "array"),
    ("requires-python", "string"),
    ("resolution-markers", "array"),
    ("revision", "integer"),
    ("supported-markers", "array"),
    ("version", "integer"),
];
const LOCK_VERSION: i64 = 1;
const SUBDIRECTORY: &str = "subdirectory";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Source {
    Directory(String),
    Editable(String),
    Git(String),
    Path(String),
    Registry(String),
    Url(String),
    Virtual(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub name: String,
    pub source: Source,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lock {
    pub members: Vec<String>,
    pub packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Document {
    #[serde(default)]
    manifest: Manifest,
    #[serde(alias = "distribution", default)]
    package: Vec<Entry>,
    version: Spanned<i64>,
}

#[derive(Default, Deserialize)]
struct Manifest {
    #[serde(default)]
    members: Vec<Spanned<String>>,
}

#[derive(Deserialize)]
struct Entry {
    name: Spanned<String>,
    source: Spanned<BTreeMap<String, String>>,
    version: Option<Spanned<String>>,
}

impl Source {
    #[inline]
    #[must_use]
    pub fn source_tree(&self) -> Option<&str> {
        match *self {
            Self::Directory(ref path) | Self::Editable(ref path) | Self::Virtual(ref path) => {
                Some(path)
            }
            Self::Git(_) | Self::Path(_) | Self::Registry(_) | Self::Url(_) => None,
        }
    }
}

#[inline]
pub fn lock(input: &str) -> Result<Lock, Error> {
    let text = checked(input)?;
    let document: Document = read_toml(text)?;
    if *document.version.get_ref() != LOCK_VERSION {
        let problem = format!(
            "unsupported uv.lock version {}; dx reads version {LOCK_VERSION}",
            document.version.get_ref()
        );
        return Err(spanned_error(text, &document.version, &problem));
    }
    check_keys(text)?;
    let members = document
        .manifest
        .members
        .iter()
        .map(|member| normalized(text, member))
        .collect::<Result<_, _>>()?;
    let mut seen = BTreeSet::new();
    let mut packages = Vec::new();
    for entry in &document.package {
        let package = package(text, entry)?;
        let key = (
            package.name.clone(),
            package.version.clone(),
            package.source.clone(),
        );
        if !seen.insert(key) {
            let problem = format!("package `{}` is listed twice", package.name);
            return Err(spanned_error(text, &entry.name, &problem));
        }
        packages.push(package);
    }
    Ok(Lock { members, packages })
}

fn check_keys(text: &str) -> Result<(), Error> {
    let root: BTreeMap<String, Spanned<Value>> = read_toml(text)?;
    for (key, value) in &root {
        let found = value.get_ref().type_str();
        let problem = match LOCK_KEYS.iter().find(|(known, _)| known == key) {
            Some(&(_, wanted)) if wanted == found => continue,
            Some(&(_, wanted)) => format!("`{key}` must be a TOML {wanted}, not {found}"),
            None => format!("unknown key `{key}`"),
        };
        return Err(spanned_error(text, value, &problem));
    }
    Ok(())
}

fn package(text: &str, entry: &Entry) -> Result<Package, Error> {
    let name = normalized(text, &entry.name)?;
    let source = source(entry.source.get_ref()).ok_or_else(|| {
        let problem = format!("package `{name}` has an unknown source");
        spanned_error(text, &entry.source, &problem)
    })?;
    if entry.version.is_none() && source.source_tree().is_none() {
        let problem = format!("package `{name}` has no version");
        return Err(spanned_error(text, &entry.name, &problem));
    }
    let version = entry
        .version
        .as_ref()
        .map(|version| {
            Version::from_str(version.get_ref())
                .map(|_valid| version.get_ref().clone())
                .map_err(|_error| {
                    let problem = format!(
                        "package `{name}` has an invalid version `{}`",
                        version.get_ref()
                    );
                    spanned_error(text, version, &problem)
                })
        })
        .transpose()?;
    Ok(Package {
        name,
        source,
        version,
    })
}

fn normalized(text: &str, name: &Spanned<String>) -> Result<String, Error> {
    let given = name.get_ref();
    let edge = |ch: Option<char>| ch.is_some_and(|found| found.is_ascii_alphanumeric());
    let valid = edge(given.chars().next())
        && edge(given.chars().next_back())
        && given
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
    if valid {
        return Ok(pep503_name(given));
    }
    let problem = format!("invalid package name `{given}`");
    Err(spanned_error(text, name, &problem))
}

fn source(table: &BTreeMap<String, String>) -> Option<Source> {
    let mut kinds = table.iter().filter(|(key, _)| *key != SUBDIRECTORY);
    let (kind, value) = kinds.next()?;
    if kinds.next().is_some()
        || value.is_empty()
        || (table.contains_key(SUBDIRECTORY) && kind != "url")
    {
        return None;
    }
    let build = match kind.as_str() {
        "directory" => Source::Directory,
        "editable" => Source::Editable,
        "git" => Source::Git,
        "path" => Source::Path,
        "registry" => Source::Registry,
        "url" => Source::Url,
        "virtual" => Source::Virtual,
        _ => return None,
    };
    Some(build(value.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const PYPI: &str = "{ registry = \"https://pypi.org/simple\" }";

    fn entry(name: &str, version: &str, source: &str) -> String {
        format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nsource = {source}\n")
    }

    fn found(name: &str, version: Option<&str>, source: Source) -> Package {
        Package {
            name: name.to_owned(),
            source,
            version: version.map(str::to_owned),
        }
    }

    #[test]
    fn packages_keep_their_versions_and_sources() {
        let text = [
            "version = 1\nrevision = 3\nrequires-python = \">=3.9\"\nresolution-markers = [\"python_full_version < '3.12'\"]\nconflicts = [[{ package = \"app\", extra = \"a\" }]]\n\n[options]\nexclude-newer = \"2026-01-01T00:00:00Z\"\n\n[manifest]\nmembers = [\"app\", \"My_Lib\"]\n\n".to_owned(),
            entry("app", "0.1.0", "{ virtual = \".\" }"),
            "dependencies = [{ name = \"idna\" }]\n\n[package.metadata]\nrequires-dist = [{ name = \"idna\" }]\n\n".to_owned(),
            "[[package]]\nname = \"My_Lib\"\nsource = { editable = \"libs/lib\" }\n".to_owned(),
            entry("tree", "1.0", "{ directory = \"tree\" }"),
            entry("idna", "3.7", PYPI),
            entry("idna", "3.10", PYPI),
            entry("forked", "1!2.0rc1", "{ git = \"https://example.com/forked?rev=1#1\" }"),
            entry("wheel", "1.0", "{ path = \"wheel-1.0-py3-none-any.whl\" }"),
            entry(
                "direct",
                "1.0+local",
                "{ url = \"https://example.com/direct.zip\", subdirectory = \"sub\" }",
            ),
        ]
        .concat();
        let pypi = || Source::Registry("https://pypi.org/simple".to_owned());
        let wanted = Lock {
            members: vec!["app".to_owned(), "my-lib".to_owned()],
            packages: vec![
                found("app", Some("0.1.0"), Source::Virtual(".".to_owned())),
                found("my-lib", None, Source::Editable("libs/lib".to_owned())),
                found("tree", Some("1.0"), Source::Directory("tree".to_owned())),
                found("idna", Some("3.7"), pypi()),
                found("idna", Some("3.10"), pypi()),
                found(
                    "forked",
                    Some("1!2.0rc1"),
                    Source::Git("https://example.com/forked?rev=1#1".to_owned()),
                ),
                found(
                    "wheel",
                    Some("1.0"),
                    Source::Path("wheel-1.0-py3-none-any.whl".to_owned()),
                ),
                found(
                    "direct",
                    Some("1.0+local"),
                    Source::Url("https://example.com/direct.zip".to_owned()),
                ),
            ],
        };
        for form in [
            text.clone(),
            format!("\u{feff}{text}"),
            text.replace('\n', "\r\n"),
            text.replace("[[package]]", "[[distribution]]")
                .replace("[package.metadata]", "[distribution.metadata]"),
        ] {
            assert_eq!(lock(&form), Ok(wanted.clone()), "{form:?}");
        }
        assert_eq!(lock("version = 1\n"), Ok(Lock::default()));
    }

    #[test]
    fn only_source_trees_have_a_path_in_the_workspace() {
        let path = || "x".to_owned();
        for (source, wanted) in [
            (Source::Directory(path()), Some("x")),
            (Source::Editable(path()), Some("x")),
            (Source::Virtual(path()), Some("x")),
            (Source::Git(path()), None),
            (Source::Path(path()), None),
            (Source::Registry(path()), None),
            (Source::Url(path()), None),
        ] {
            assert_eq!(source.source_tree(), wanted, "{source:?}");
        }
    }

    #[test]
    fn a_lock_it_does_not_understand_is_an_error_with_its_line() {
        let good = entry("a", "1.0", PYPI);
        let sourced = |source: &str| entry("a", "1.0", source);
        let packages = [
            (
                format!("[[package]]\nversion = \"1.0\"\nsource = {PYPI}\n"),
                "missing field `name`",
                2,
            ),
            (
                format!("[[package]]\nname = \"a\"\nsource = {PYPI}\n"),
                "`a` has no version",
                3,
            ),
            (
                "[[package]]\nname = \"a\"\nversion = \"1.0\"\n".to_owned(),
                "missing field `source`",
                2,
            ),
            (
                format!("[[package]]\nname = 1\nversion = \"1.0\"\nsource = {PYPI}\n"),
                "invalid type",
                3,
            ),
            (
                format!("[[package]]\nname = \"a\"\nversion = 1.0\nsource = {PYPI}\n"),
                "invalid type",
                4,
            ),
            (entry("", "1.0", PYPI), "invalid package name ``", 3),
            (entry("a b", "1.0", PYPI), "invalid package name `a b`", 3),
            (entry("-a", "1.0", PYPI), "invalid package name `-a`", 3),
            (entry("a", "", PYPI), "`a` has an invalid version ``", 4),
            (
                entry("a", "banana", PYPI),
                "`a` has an invalid version `banana`",
                4,
            ),
            (sourced("\"https://pypi.org/simple\""), "invalid type", 5),
            (sourced("{}"), "`a` has an unknown source", 5),
            (
                sourced("{ mystery = \"x\" }"),
                "`a` has an unknown source",
                5,
            ),
            (sourced("{ registry = 1 }"), "invalid type", 5),
            (
                sourced("{ registry = \"\" }"),
                "`a` has an unknown source",
                5,
            ),
            (
                sourced("{ git = \"https://x\", url = \"https://x\" }"),
                "`a` has an unknown source",
                5,
            ),
            (
                sourced("{ git = \"https://x\", subdirectory = \"y\" }"),
                "`a` has an unknown source",
                5,
            ),
            (
                sourced("{ subdirectory = \"y\" }"),
                "`a` has an unknown source",
                5,
            ),
            (format!("{good}{good}"), "`a` is listed twice", 7),
            (
                format!("{good}{}", entry("A", "1.0", PYPI)),
                "`a` is listed twice",
                7,
            ),
        ];
        let tops = [
            ("", "missing field `version`", Some(1)),
            ("not toml [[[", "expected", Some(1)),
            ("version = 1\n>>>>>>> theirs\n", "conflict", None),
            ("version = \"1\"\n", "invalid type", Some(1)),
            ("version = 0\n", "unsupported uv.lock version 0", Some(1)),
            ("\nversion = 2\n", "unsupported uv.lock version 2", Some(2)),
            (
                "\r\nversion = 2\r\n",
                "unsupported uv.lock version 2",
                Some(2),
            ),
            ("version = 1\nversion = 1\n", "duplicate key", Some(2)),
            ("version = 1\nextra = 1\n", "unknown key `extra`", Some(2)),
            (
                "version = 1\nrevision = \"3\"\n",
                "`revision` must be a TOML integer, not string",
                Some(2),
            ),
            ("version = 1\npackage = \"a\"\n", "invalid type", Some(2)),
            ("version = 1\npackage = [\"a\"]\n", "invalid type", Some(2)),
            ("version = 1\nmanifest = 1\n", "invalid type", Some(2)),
            (
                "version = 1\n[manifest]\nmembers = [\n \"a\",\n 1,\n]\n",
                "invalid type",
                Some(5),
            ),
            (
                "version = 1\n[manifest]\nmembers = [\"a b\"]\n",
                "invalid package name `a b`",
                Some(3),
            ),
        ];
        let cases = tops
            .into_iter()
            .map(|(text, message, line)| (text.to_owned(), message, line))
            .chain(packages.into_iter().map(|(text, message, line)| {
                (format!("version = 1\n{text}"), message, Some(line))
            }));
        for (text, message, line) in cases {
            let error = lock(&text).expect_err(&text);
            assert!(error.to_string().contains(message), "{text}\n{error}");
            assert_eq!(error.line(), line, "{text}\n{error}");
        }
    }

    #[test]
    fn a_lock_from_uv_is_read() {
        let text = fs::read_to_string(env::var("UV_LOCKED").expect("fixture")).expect("text");
        let found = lock(&text).expect("parses");
        assert_eq!(found.packages.len(), text.matches("[[package]]").count());
        assert!(
            found
                .packages
                .iter()
                .any(|package| package.source.source_tree().is_some())
        );
        assert!(
            found
                .packages
                .iter()
                .any(|package| matches!(package.source, Source::Registry(_)))
        );
    }
}
