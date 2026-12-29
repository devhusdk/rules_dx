use alloc::collections::BTreeMap;
use dx_ecosystems::pep503_name;
use serde::Deserialize;
use toml::Spanned;

use crate::{Error, checked, read_toml, spanned_error};

const LOCK_VERSION: i64 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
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
    pub revision: Option<String>,
    pub source: Source,
    pub version: Option<String>,
    pub wheels: Vec<String>,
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
    members: Vec<String>,
}

#[derive(Deserialize)]
struct Entry {
    name: Spanned<String>,
    sdist: Option<Artifact>,
    source: Spanned<BTreeMap<String, String>>,
    version: Option<String>,
    #[serde(default)]
    wheels: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    hash: Option<String>,
    url: Option<String>,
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Requirement {
    pub group: String,
    pub name: String,
    pub specifier: String,
    pub sourced: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    pub dir: String,
    pub requirements: Vec<Requirement>,
}

#[derive(Deserialize)]
struct Projects {
    #[serde(alias = "distribution", default)]
    package: Vec<ProjectEntry>,
}

#[derive(Deserialize)]
struct ProjectEntry {
    #[serde(default)]
    metadata: Metadata,
    #[serde(default)]
    source: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
struct Metadata {
    #[serde(rename = "requires-dev", default)]
    requires_dev: BTreeMap<String, Vec<Required>>,
    #[serde(rename = "requires-dist", default)]
    requires_dist: Vec<Required>,
}

#[derive(Deserialize)]
struct Required {
    directory: Option<String>,
    editable: Option<String>,
    git: Option<String>,
    name: String,
    path: Option<String>,
    specifier: Option<String>,
    url: Option<String>,
    r#virtual: Option<String>,
}

#[inline]
pub fn projects(input: &str) -> Result<Vec<Project>, Error> {
    let document: Projects = read_toml(checked(input)?)?;
    Ok(document.package.into_iter().filter_map(project).collect())
}

fn project(entry: ProjectEntry) -> Option<Project> {
    let dir = entry
        .source
        .iter()
        .find_map(source)?
        .source_tree()?
        .to_owned();
    let dist = entry
        .metadata
        .requires_dist
        .into_iter()
        .map(|required| requirement("", required));
    let dev = entry
        .metadata
        .requires_dev
        .into_iter()
        .flat_map(|(group, required)| {
            let group = pep503_name(&group);
            required
                .into_iter()
                .map(move |required| requirement(&group, required))
        });
    Some(Project {
        dir,
        requirements: dist.chain(dev).collect(),
    })
}

fn requirement(group: &str, required: Required) -> Requirement {
    let sources = [
        required.directory,
        required.editable,
        required.git,
        required.path,
        required.url,
        required.r#virtual,
    ];
    Requirement {
        group: group.to_owned(),
        name: pep503_name(&required.name),
        specifier: required.specifier.unwrap_or_default(),
        sourced: sources.iter().any(Option::is_some),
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
    let members = document.manifest.members.iter();
    Ok(Lock {
        members: members.map(|member| pep503_name(member)).collect(),
        packages: document
            .package
            .into_iter()
            .map(|entry| package(text, entry))
            .collect::<Result<_, _>>()?,
    })
}

fn package(text: &str, entry: Entry) -> Result<Package, Error> {
    let name = pep503_name(entry.name.get_ref());
    if name.is_empty() {
        return Err(spanned_error(text, &entry.name, "a package has no name"));
    }
    let source = entry
        .source
        .get_ref()
        .iter()
        .find_map(source)
        .ok_or_else(|| {
            let problem = format!("package `{name}` has an unknown source");
            spanned_error(text, &entry.source, &problem)
        })?;
    let wheels = entry
        .wheels
        .iter()
        .filter_map(|wheel| wheel.url.clone())
        .collect();
    let revision = match source {
        Source::Git(ref url) => url.split_once('#').map(|(_, commit)| commit.to_owned()),
        Source::Path(_) | Source::Url(_) => entry
            .sdist
            .into_iter()
            .chain(entry.wheels)
            .find_map(|artifact| artifact.hash),
        Source::Directory(_) | Source::Editable(_) | Source::Registry(_) | Source::Virtual(_) => {
            None
        }
    };
    Ok(Package {
        name,
        revision,
        source,
        version: entry.version,
        wheels,
    })
}

fn source((kind, value): (&String, &String)) -> Option<Source> {
    match kind.as_str() {
        "directory" => Some(Source::Directory(value.clone())),
        "editable" => Some(Source::Editable(value.clone())),
        "git" => Some(Source::Git(value.clone())),
        "path" => Some(Source::Path(value.clone())),
        "registry" => Some(Source::Registry(value.clone())),
        "url" => Some(Source::Url(value.clone())),
        "virtual" => Some(Source::Virtual(value.clone())),
        _ => None,
    }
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
            revision: None,
            source,
            version: version.map(str::to_owned),
            wheels: Vec::new(),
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
            "sdist = { url = \"https://example.com/idna.tar.gz\" }\nwheels = [{ url = \"https://example.com/idna-1.whl\", hash = \"sha256:cc\" }, { path = \"idna-2.whl\" }]\n\n".to_owned(),
            entry("forked", "1!2.0rc1", "{ git = \"https://example.com/forked?rev=1#1\" }"),
            entry("wheel", "1.0", "{ path = \"wheel-1.0-py3-none-any.whl\" }"),
            "wheels = [{ filename = \"wheel-1.0-py3-none-any.whl\", hash = \"sha256:aa\" }]\n\n".to_owned(),
            entry(
                "direct",
                "1.0+local",
                "{ url = \"https://example.com/direct.zip\", subdirectory = \"sub\" }",
            ),
            "sdist = { hash = \"sha256:bb\" }\n".to_owned(),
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
                Package {
                    wheels: vec!["https://example.com/idna-1.whl".to_owned()],
                    ..found("idna", Some("3.10"), pypi())
                },
                Package {
                    revision: Some("1".to_owned()),
                    ..found(
                        "forked",
                        Some("1!2.0rc1"),
                        Source::Git("https://example.com/forked?rev=1#1".to_owned()),
                    )
                },
                Package {
                    revision: Some("sha256:aa".to_owned()),
                    ..found(
                        "wheel",
                        Some("1.0"),
                        Source::Path("wheel-1.0-py3-none-any.whl".to_owned()),
                    )
                },
                Package {
                    revision: Some("sha256:bb".to_owned()),
                    ..found(
                        "direct",
                        Some("1.0+local"),
                        Source::Url("https://example.com/direct.zip".to_owned()),
                    )
                },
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
    fn what_uv_may_add_or_repeat_is_accepted() {
        let part = |dir: &str| {
            entry(
                "a",
                "1.0",
                &format!("{{ url = \"https://x/a.zip\", subdirectory = \"{dir}\" }}"),
            )
        };
        let text = format!("version = 1\nnew-key = 1\n{}{}", part("one"), part("two"));
        let package = found("a", Some("1.0"), Source::Url("https://x/a.zip".to_owned()));
        assert_eq!(
            lock(&text).map(|read| read.packages),
            Ok(vec![package.clone(), package])
        );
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
    fn a_lock_that_would_lose_a_package_is_an_error() {
        for (text, message, line) in [
            (String::new(), "missing field `version`", Some(1)),
            ("not toml [[[".to_owned(), "expected", Some(1)),
            ("version = 1\n>>>>>>> theirs\n".to_owned(), "conflict", None),
            (
                "\r\nversion = 2\r\n".to_owned(),
                "unsupported uv.lock version 2",
                Some(2),
            ),
            (
                "version = 1\npackage = [\"a\"]\n".to_owned(),
                "invalid type",
                Some(2),
            ),
            (
                format!("version = 1\n[[package]]\nsource = {PYPI}\n"),
                "missing field `name`",
                Some(2),
            ),
            (
                "version = 1\n[[package]]\nname = \"a\"\n".to_owned(),
                "missing field `source`",
                Some(2),
            ),
            (
                format!("version = 1\n{}", entry("", "1.0", PYPI)),
                "a package has no name",
                Some(3),
            ),
            (
                format!("version = 1\n{}", entry("a", "1.0", "{ mystery = \"x\" }")),
                "`a` has an unknown source",
                Some(5),
            ),
        ] {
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
