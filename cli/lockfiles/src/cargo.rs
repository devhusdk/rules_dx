use std::collections::BTreeMap;

use cargo_lock::Lockfile;

use crate::{Error, checked, read_toml};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Source {
    Git(String),
    Path,
    Registry(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub checksum: Option<String>,
    pub dependencies: Vec<String>,
    pub name: String,
    pub revision: Option<String>,
    pub source: Option<Source>,
    pub version: String,
}

impl From<cargo_lock::Package> for Package {
    #[inline]
    fn from(package: cargo_lock::Package) -> Self {
        Self {
            checksum: package.checksum.map(|checksum| checksum.to_string()),
            dependencies: package
                .dependencies
                .into_iter()
                .map(|dependency| dependency.name.into())
                .collect(),
            name: package.name.into(),
            revision: package
                .source
                .as_ref()
                .filter(|source| source.is_git())
                .and_then(|source| source.precise())
                .map(str::to_owned),
            source: package.source.map(|source| match source {
                _ if source.is_git() => Source::Git(source.url().to_string()),
                _ if source.is_path() => Source::Path,
                _ => Source::Registry(source.url().to_string()),
            }),
            version: package.version.to_string(),
        }
    }
}

#[inline]
pub fn packages(text: &str) -> Result<Vec<Package>, Error> {
    let lock: Lockfile = read_toml(checked(text)?)?;
    let packages: Vec<Package> = lock
        .root
        .into_iter()
        .chain(lock.packages)
        .map(Package::from)
        .collect();
    if packages.iter().any(|package| package.name.is_empty()) {
        return Err(Error::new("a package has an empty name"));
    }
    Ok(packages)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Edge {
    pub name: String,
    pub version: String,
}

#[inline]
pub fn local_edges(text: &str) -> Result<BTreeMap<String, Vec<Vec<Edge>>>, Error> {
    let lock: Lockfile = read_toml(checked(text)?)?;
    let mut local: BTreeMap<String, Vec<Vec<Edge>>> = BTreeMap::new();
    for package in lock.root.into_iter().chain(lock.packages) {
        if package.source.is_some() {
            continue;
        }
        let edges = package
            .dependencies
            .into_iter()
            .map(|dependency| Edge {
                name: dependency.name.into(),
                version: dependency.version.to_string(),
            })
            .collect();
        local.entry(package.name.into()).or_default().push(edges);
    }
    Ok(local)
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
            revision: None,
            source,
            version: version.to_owned(),
        }
    }

    fn registry(source: &str) -> Source {
        let (_, url) = source.split_once('+').expect("kind");
        Source::Registry(url.to_owned())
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
            Package {
                revision: Some("abc123".to_owned()),
                ..found(
                    "forked",
                    "0.2.0",
                    Some(Source::Git("https://example.com/forked".to_owned())),
                    &[],
                )
            },
            found("lib", "0.1.0", None, &[]),
            Package {
                checksum: Some(sum.to_owned()),
                ..found("syn", "1.0.0", Some(registry(CRATES)), &[])
            },
            found(
                "syn",
                "2.0.0",
                Some(registry("sparse+https://index.example/")),
                &[],
            ),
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
                Package {
                    revision: Some("abc123".to_owned()),
                    ..found(
                        "forked",
                        "0.2.0",
                        Some(Source::Git("https://example.com/forked".to_owned())),
                        &[]
                    )
                },
                Package {
                    checksum: Some(sum.to_owned()),
                    ..found("libc", "0.2.1", Some(registry(CRATES)), &[])
                },
            ])
        );
    }

    #[test]
    fn a_table_cargo_keeps_is_accepted() {
        let text = format!("{}[metadata]\nnote = \"x\"\n", entry("a", "1.0.0", ""));
        assert_eq!(packages(&text), Ok(vec![found("a", "1.0.0", None, &[])]));
    }

    #[test]
    fn a_lock_that_would_lose_a_package_is_an_error() {
        for (text, message, line) in [
            ("not toml [[[".to_owned(), "expected", Some(1)),
            ("version = 4\n<<<<<<< HEAD\n".to_owned(), "conflict", None),
            ("version = 5\n".to_owned(), "version", None),
            ("package = [\"a\"]\n".to_owned(), "invalid type", Some(1)),
            (
                "version = 4\n[[package]]\nversion = \"1.0.0\"\n".to_owned(),
                "missing field `name`",
                Some(2),
            ),
            (
                "version = 4\n[[package]]\nname = \"a\"\n".to_owned(),
                "missing field `version`",
                Some(2),
            ),
            (entry("", "1.0.0", ""), "empty name", None),
            (entry("a", "one", ""), "", Some(3)),
            (entry("a", "1.0.0", "source = \"registry\""), "", Some(4)),
            (entry("a", "1.0.0", "checksum = \"abc\""), "", Some(4)),
        ] {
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
