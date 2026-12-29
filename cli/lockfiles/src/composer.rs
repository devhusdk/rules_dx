use serde_json::{Map, Value};

use crate::{Error, checked, json};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub branch: bool,
    pub directory: Option<String>,
    pub download: Option<String>,
    pub license: Option<String>,
    pub name: String,
    pub notification_url: Option<String>,
    pub repository: Option<String>,
    pub revision: Option<String>,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Requirement {
    pub constraint: String,
    pub dev: bool,
    pub name: String,
}

#[inline]
pub fn packages(text: &str) -> Result<Vec<Package>, Error> {
    let root = json(checked(text)?)?;
    let main = root
        .get("packages")
        .ok_or_else(|| Error::new("missing packages"))?;
    let mut found = section(main, "packages")?;
    if let Some(dev) = root.get("packages-dev").filter(|value| !value.is_null()) {
        found.extend(section(dev, "packages-dev")?);
    }
    Ok(found)
}

fn section(entries: &Value, key: &str) -> Result<Vec<Package>, Error> {
    entries
        .as_array()
        .ok_or_else(|| Error::new(format!("{key} is not a list")))?
        .iter()
        .map(|entry| package(entry, key))
        .collect()
}

fn package(entry: &Value, key: &str) -> Result<Package, Error> {
    let field = |name: &str| entry.get(name).and_then(Value::as_str);
    let name = field("name").ok_or_else(|| Error::new(format!("{key} entry has no name")))?;
    let version = field("version").ok_or_else(|| Error::new(format!("{name} has no version")))?;
    let origin = |from: &str, part: &str| entry.get(from)?.get(part)?.as_str();
    let locked = |part: &str| {
        origin("source", part)
            .or_else(|| origin("dist", part))
            .map(str::to_owned)
    };
    let is_directory = entry
        .get("dist")
        .and_then(|dist| dist.get("type"))
        .is_some_and(|kind| kind == "path");
    Ok(Package {
        branch: version.starts_with("dev-") || version.ends_with("-dev"),
        directory: origin("dist", "url")
            .filter(|_| is_directory)
            .map(str::to_owned),
        download: origin("dist", "url")
            .filter(|_| !is_directory)
            .map(str::to_owned),
        license: entry.get("license").and_then(license),
        name: name.to_owned(),
        notification_url: field("notification-url").map(str::to_owned),
        repository: locked("url"),
        revision: locked("reference"),
        version: version.strip_prefix('v').unwrap_or(version).to_owned(),
    })
}

fn license(declared: &Value) -> Option<String> {
    let choices: Vec<&str> = match declared {
        Value::Array(choices) => choices.iter().filter_map(Value::as_str).collect(),
        single => single.as_str().into_iter().collect(),
    };
    match choices.as_slice() {
        [] => None,
        [only] => Some((*only).to_owned()),
        several => Some(format!("({})", several.join(") OR ("))),
    }
}

#[inline]
pub fn requirements(text: &str) -> Result<Vec<Requirement>, Error> {
    let root = json(checked(text)?)?;
    let manifest = object(&root, "the manifest")?;
    let mut found = Vec::new();
    for (key, dev) in [("require", false), ("require-dev", true)] {
        let Some(entries) = manifest.get(key) else {
            continue;
        };
        for (name, constraint) in object(entries, key)? {
            let text_constraint = constraint
                .as_str()
                .ok_or_else(|| Error::new(format!("{key}.{name} must be a string")))?;
            found.push(Requirement {
                constraint: text_constraint.to_owned(),
                dev,
                name: name.clone(),
            });
        }
    }
    Ok(found)
}

fn object<'value>(value: &'value Value, place: &str) -> Result<&'value Map<String, Value>, Error> {
    value
        .as_object()
        .ok_or_else(|| Error::new(format!("{place} must be an object")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_package_lists_are_read() {
        let package = |name: &str, version: &str, branch: bool| Package {
            branch,
            directory: None,
            download: None,
            license: None,
            name: name.to_owned(),
            notification_url: None,
            repository: None,
            revision: None,
            version: version.to_owned(),
        };
        for (text, expected) in [
            (
                "\u{feff}{\"packages\": [{\"name\": \"a/a\", \"version\": \"v1.2.0\"}, {\"name\": \"b/b\", \"version\": \"dev-main\"}], \"packages-dev\": [{\"name\": \"c/c\", \"version\": \"1.x-dev\"}]}",
                vec![
                    package("a/a", "1.2.0", false),
                    package("b/b", "dev-main", true),
                    package("c/c", "1.x-dev", true),
                ],
            ),
            (
                r#"{"packages": [
                    {"name": "a/a", "version": "dev-main", "dist": {"type": "path", "url": "../a"}},
                    {"name": "b/b", "version": "dev-main", "source": {"url": "https://example.com/b.git", "reference": "abc123"}, "dist": {"type": "zip", "url": "https://example.com/b.zip"}},
                    {"name": "c/c", "version": "1.0", "notification-url": "https://packagist.org/downloads/", "source": null, "dist": {"type": "zip", "url": "https://example.com/c.zip", "reference": "def456"}}
                ]}"#,
                vec![
                    Package {
                        directory: Some("../a".to_owned()),
                        repository: Some("../a".to_owned()),
                        ..package("a/a", "dev-main", true)
                    },
                    Package {
                        download: Some("https://example.com/b.zip".to_owned()),
                        repository: Some("https://example.com/b.git".to_owned()),
                        revision: Some("abc123".to_owned()),
                        ..package("b/b", "dev-main", true)
                    },
                    Package {
                        download: Some("https://example.com/c.zip".to_owned()),
                        notification_url: Some("https://packagist.org/downloads/".to_owned()),
                        repository: Some("https://example.com/c.zip".to_owned()),
                        revision: Some("def456".to_owned()),
                        ..package("c/c", "1.0", false)
                    },
                ],
            ),
            (
                r#"{"packages": [
                    {"name": "a/a", "version": "1.0", "license": ["MIT"]},
                    {"name": "b/b", "version": "1.0", "license": ["GPL-2.0-only", "GPL-3.0-only"]},
                    {"name": "c/c", "version": "1.0", "license": "(LGPL-2.1-only or GPL-3.0-or-later)"},
                    {"name": "d/d", "version": "1.0", "license": []}
                ]}"#,
                vec![
                    Package {
                        license: Some("MIT".to_owned()),
                        ..package("a/a", "1.0", false)
                    },
                    Package {
                        license: Some("(GPL-2.0-only) OR (GPL-3.0-only)".to_owned()),
                        ..package("b/b", "1.0", false)
                    },
                    Package {
                        license: Some("(LGPL-2.1-only or GPL-3.0-or-later)".to_owned()),
                        ..package("c/c", "1.0", false)
                    },
                    package("d/d", "1.0", false),
                ],
            ),
            ("{\"packages\": [], \"packages-dev\": null}", Vec::new()),
            ("{\"packages\": []}", Vec::new()),
        ] {
            assert_eq!(packages(text), Ok(expected), "{text}");
        }
    }

    #[test]
    fn a_lock_that_cannot_be_read_is_an_error() {
        for (text, message, line) in [
            ("{\n\"packages\": [\n", "EOF while parsing a list", Some(3)),
            ("[]", "missing packages", None),
            ("{}", "missing packages", None),
            ("{\"packages\": {}}", "packages is not a list", None),
            (
                "{\"packages\": [], \"packages-dev\": 1}",
                "packages-dev is not a list",
                None,
            ),
            ("{\"packages\": [{}]}", "packages entry has no name", None),
            (
                "{\"packages\": [{\"name\": \"a/a\"}]}",
                "a/a has no version",
                None,
            ),
            ("<<<<<<< HEAD\n", "merge conflict marker on line 1", None),
        ] {
            let error = packages(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }

    #[test]
    fn a_manifest_lists_its_requirements() {
        let requirement = |name: &str, constraint: &str, dev: bool| Requirement {
            constraint: constraint.to_owned(),
            dev,
            name: name.to_owned(),
        };
        assert_eq!(
            requirements(
                "{\"require\": {\"php\": \"^8\", \"a/a\": \"^1\"}, \"require-dev\": {\"b/b\": \"*\"}}"
            ),
            Ok(vec![
                requirement("a/a", "^1", false),
                requirement("php", "^8", false),
                requirement("b/b", "*", true),
            ])
        );
        assert_eq!(requirements("{}"), Ok(Vec::new()));
        for (text, message) in [
            ("[]", "the manifest must be an object"),
            ("{\"require\": 1}", "require must be an object"),
            (
                "{\"require-dev\": {\"a/a\": 1}}",
                "require-dev.a/a must be a string",
            ),
        ] {
            assert_eq!(requirements(text), Err(Error::new(message)), "{text}");
        }
    }
}
