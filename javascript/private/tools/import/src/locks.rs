use alloc::collections::{BTreeMap, BTreeSet};
use dx_lock::Error;
use jsonc_parser::ParseOptions;
use yaml_serde::{Mapping, Value};

const COMMIT_LENGTH: usize = 40;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Locked {
    pub(crate) commit: Option<String>,
    pub(crate) has_install_script: bool,
    pub(crate) name: String,
    pub(crate) version: String,
}
pub(crate) fn read(file: &str, text: &str) -> Result<BTreeSet<Locked>, Error> {
    let found = if file.ends_with("bun.lock") {
        bun(text)
    } else if !file.ends_with("yarn.lock") {
        npm(text)
    } else if text.lines().any(|line| line == "__metadata:") {
        yarn_berry(text)
    } else {
        yarn_classic(text)
    };
    found.map_err(|error| Error::new(format!("{file}: {error}")))
}
pub(crate) fn hoisted_peers(file: &str, text: &str) -> Result<BTreeMap<String, String>, Error> {
    if file.ends_with("bun.lock") || file.ends_with("yarn.lock") {
        return Ok(BTreeMap::new());
    }
    let lock: Value =
        serde_json::from_str(text).map_err(|error| Error::new(format!("{file}: {error}")))?;
    let packages = lock.get("packages").and_then(Value::as_mapping);
    Ok(packages
        .into_iter()
        .flatten()
        .filter_map(|(key, entry)| {
            let name = key.as_str()?.strip_prefix("node_modules/")?;
            let is_hoisted_peer = !name.contains("node_modules/")
                && flag(entry, "peer")
                && !flag(entry, "link")
                && entry.get("name").is_none();
            let version = self::text(entry, "version")?;
            is_hoisted_peer.then(|| (name.to_owned(), version.to_owned()))
        })
        .collect())
}

#[must_use]
pub(crate) fn yarn_lock(packages: &BTreeSet<Locked>) -> String {
    let mut lines = vec!["# yarn lockfile v1\n".to_owned()];
    let listed: BTreeSet<(&str, &str)> = packages
        .iter()
        .filter(|package| package.commit.is_none())
        .map(|package| (package.name.as_str(), package.version.as_str()))
        .collect();
    for (name, version) in listed {
        lines.push(format!(
            "\n\"{name}@{version}\":\n  version \"{version}\"\n"
        ));
    }
    lines.concat()
}

fn commit(source: &str) -> Option<String> {
    let is_git = source.starts_with("git")
        || source.contains("codeload.github.com")
        || source.contains("#commit=");
    let tail = source.get(source.len().checked_sub(COMMIT_LENGTH)?..)?;
    (is_git && tail.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| tail.to_owned())
}

fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

fn flag(entry: &Value, key: &str) -> bool {
    entry.get(key).and_then(Value::as_bool) == Some(true)
}

fn npm(lock: &str) -> Result<BTreeSet<Locked>, Error> {
    let lock: Value = serde_json::from_str(lock).map_err(|error| Error::new(error.to_string()))?;
    let mut found = BTreeSet::new();
    if let Some(packages) = lock.get("packages").and_then(Value::as_mapping) {
        for (key, entry) in packages {
            let path = key.as_str().unwrap_or_default();
            let Some((_, folder)) = path.rsplit_once("node_modules/") else {
                continue;
            };
            if flag(entry, "link") || flag(entry, "inBundle") {
                continue;
            }
            let version = text(entry, "version")
                .ok_or_else(|| Error::new(format!("{path} has no version")))?;
            let _new = found.insert(Locked {
                commit: text(entry, "resolved").and_then(commit),
                has_install_script: flag(entry, "hasInstallScript"),
                name: text(entry, "name").unwrap_or(folder).to_owned(),
                version: version.to_owned(),
            });
        }
        return Ok(found);
    }
    if lock.get("lockfileVersion").is_none() {
        return Err(Error::new("it has no lockfileVersion"));
    }
    let mut open: Vec<&Value> = vec![&lock];
    while let Some(entry) = open.pop() {
        let Some(dependencies) = entry.get("dependencies").and_then(Value::as_mapping) else {
            continue;
        };
        for (key, dependency) in dependencies {
            open.push(dependency);
            let name = key.as_str().unwrap_or_default();
            let version = text(dependency, "version")
                .ok_or_else(|| Error::new(format!("{name} has no version")))?;
            if flag(dependency, "bundled") || version.starts_with("file:") {
                continue;
            }
            let (name, version) = version
                .strip_prefix("npm:")
                .and_then(|alias| alias.rsplit_once('@'))
                .unwrap_or((name, version));
            let _new = found.insert(Locked {
                commit: commit(version),
                has_install_script: false,
                name: name.to_owned(),
                version: version.to_owned(),
            });
        }
    }
    Ok(found)
}

fn bun(lock: &str) -> Result<BTreeSet<Locked>, Error> {
    let lock: Value = jsonc_parser::parse_to_serde_value(lock, &ParseOptions::default())
        .map_err(|error| Error::new(error.to_string()))?;
    if lock.get("lockfileVersion").is_none() {
        return Err(Error::new("it has no lockfileVersion"));
    }
    let mut found = BTreeSet::new();
    let packages = lock.get("packages").and_then(Value::as_mapping);
    for (key, entry) in packages.into_iter().flatten() {
        let path = key.as_str().unwrap_or_default();
        let fields = entry.as_sequence().map_or(&[][..], Vec::as_slice);
        let (name, source) = fields
            .first()
            .and_then(Value::as_str)
            .and_then(descriptor)
            .ok_or_else(|| Error::new(format!("{path} has no version")))?;
        let is_git = source.starts_with("git");
        let is_bundled = fields.iter().any(|field| flag(field, "bundled"));
        if is_bundled || (!is_git && source.contains([':', '/'])) {
            continue;
        }
        let commit = source.rsplit_once('#').filter(|_| is_git);
        let _new = found.insert(Locked {
            commit: commit.map(|(_, commit)| commit.to_owned()),
            has_install_script: false,
            name: name.to_owned(),
            version: source.to_owned(),
        });
    }
    Ok(found)
}

fn descriptor(text: &str) -> Option<(&str, &str)> {
    let at = text.get(1..)?.find('@')? + 1;
    let (name, range) = (text.get(..at)?, text.get(at + 1..)?);
    let alias = range
        .strip_prefix("npm:")
        .and_then(|real| Some((real, real.get(1..)?.find('@')? + 1)))
        .and_then(|(real, cut)| Some((real.get(..cut)?, real.get(cut + 1..)?)));
    Some(alias.unwrap_or((name, range)))
}

fn yarn_classic(lock: &str) -> Result<BTreeSet<Locked>, Error> {
    let mut found = BTreeSet::new();
    let mut open: Option<(&str, Option<&str>, Option<&str>)> = None;
    let mut close = |entry: Option<(&str, Option<&str>, Option<&str>)>| {
        let Some((name, version, resolved)) = entry else {
            return Ok(());
        };
        let version = version.ok_or_else(|| Error::new(format!("{name} has no version")))?;
        let _new = found.insert(Locked {
            commit: resolved.and_then(commit),
            has_install_script: false,
            name: name.to_owned(),
            version: version.to_owned(),
        });
        Ok(())
    };
    for (index, line) in lock.lines().enumerate() {
        let broken = || Error::new(format!("line {} is not a lock entry: {line}", index + 1));
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            close(open.take())?;
            let first = line
                .strip_suffix(':')
                .and_then(|keys| keys.split(", ").next())
                .ok_or_else(broken)?;
            let (name, _) = descriptor(first.trim_matches('"')).ok_or_else(broken)?;
            open = Some((name, None, None));
            continue;
        }
        let entry = open.as_mut().ok_or_else(broken)?;
        let field = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' '))
            .and_then(|rest| rest.split_once(' '));
        match field {
            Some(("version", value)) => entry.1 = Some(value.trim_matches('"')),
            Some(("resolved", value)) => entry.2 = Some(value.trim_matches('"')),
            _ => {}
        }
    }
    close(open)?;
    Ok(found)
}

fn yarn_berry(lock: &str) -> Result<BTreeSet<Locked>, Error> {
    let lock: Mapping =
        yaml_serde::from_str(lock).map_err(|error| Error::new(error.to_string()))?;
    let mut found = BTreeSet::new();
    for (key, entry) in &lock {
        let key = key.as_str().unwrap_or_default();
        if key == "__metadata" {
            continue;
        }
        let (Some(resolution), Some(version)) = (text(entry, "resolution"), text(entry, "version"))
        else {
            return Err(Error::new(format!("{key} has no resolution or no version")));
        };
        let (name, source) = descriptor(resolution)
            .ok_or_else(|| Error::new(format!("{key} has the resolution {resolution}")))?;
        if text(entry, "linkType") == Some("soft") || source.starts_with("workspace:") {
            continue;
        }
        let _new = found.insert(Locked {
            commit: commit(source),
            has_install_script: false,
            name: name.to_owned(),
            version: version.to_owned(),
        });
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::{Locked, read, yarn_lock};

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn listed(file: &str, text: &str) -> Vec<String> {
        read(file, text)
            .unwrap()
            .into_iter()
            .map(|package| {
                let commit = package
                    .commit
                    .map_or(String::new(), |commit| format!(" {commit}"));
                let script = if package.has_install_script {
                    " script"
                } else {
                    ""
                };
                format!("{}@{}{commit}{script}", package.name, package.version)
            })
            .collect()
    }

    #[test]
    fn every_lock_form_lists_its_registry_and_git_packages() {
        let npm_3 = format!(
            r#"{{"lockfileVersion": 3, "packages": {{
              "": {{"name": "app"}},
              "packages/b": {{"version": "1.0.0"}},
              "node_modules/b": {{"resolved": "packages/b", "link": true}},
              "node_modules/@s/a": {{"version": "1.0.0", "hasInstallScript": true}},
              "node_modules/@s/a/node_modules/ms": {{"version": "2.0.0"}},
              "node_modules/@s/a/node_modules/in": {{"version": "2.0.0", "inBundle": true}},
              "node_modules/alias": {{"version": "3.0.0", "name": "real"}},
              "node_modules/g": {{"version": "1.0.0", "resolved": "git+ssh://git@github.com/o/g.git#{SHA}"}}
            }}}}"#
        );
        let npm_1 = r#"{"lockfileVersion": 1, "dependencies": {
          "a": {"version": "1.0.0", "dependencies": {"ms": {"version": "2.0.0"}}},
          "alias": {"version": "npm:@s/real@3.0.0"},
          "in": {"version": "1.0.0", "bundled": true},
          "local": {"version": "file:local"}
        }}"#;
        let classic = format!(
            "# yarn lockfile v1\n\n\n\"@s/a@^1.0.0\", \"@s/a@^1.1.0\":\n  version \"1.1.0\"\n  resolved \"https://registry.yarnpkg.com/@s/a/-/a-1.1.0.tgz#{SHA}\"\n  dependencies:\n    version \"^9\"\n\nalias@npm:real@^3:\n  version \"3.0.0\"\n\n\"g@git+https://github.com/o/g.git\":\n  version \"1.0.0\"\n  resolved \"git+https://github.com/o/g.git#{SHA}\"\n"
        );
        let berry = format!(
            "__metadata:\n  version: 8\n\n\"@s/a@npm:^1.0.0\":\n  version: 1.1.0\n  resolution: \"@s/a@npm:1.1.0\"\n  linkType: hard\n\n\"alias@npm:real@^3\":\n  version: 3.0.0\n  resolution: \"real@npm:3.0.0\"\n  linkType: hard\n\n\"app@workspace:.\":\n  version: 0.0.0-use.local\n  resolution: \"app@workspace:.\"\n  linkType: soft\n\n\"g@https://github.com/o/g.git\":\n  version: 1.0.0\n  resolution: \"g@https://github.com/o/g.git#commit={SHA}\"\n  linkType: hard\n"
        );
        let git = format!("g@1.0.0 {SHA}");
        let bun = r#"{
          "lockfileVersion": 1,
          "workspaces": {"": {"name": "app"}},
          "packages": {
            "@s/a": ["@s/a@1.1.0", "", {"dependencies": {"ms": "2"}}, "sha512-x"],
            "@s/a/ms": ["ms@2.0.0", "", {}, "sha512-x"],
            "@s/a/in": ["in@2.0.0", "", {"bundled": true}, "sha512-x"],
            "alias": ["real@3.0.0", "", {}, "sha512-x"],
            "app": ["app@workspace:packages/app"],
            "h": ["h@github:o/h#0123456", {}, "o-h-0123456"],
            "local": ["local@file:local", {}],
            "tar": ["tar@https://example.com/tar.tgz", {}],
          },
        }"#;
        for (file, text, want) in [
            (
                "package-lock.json",
                npm_3.as_str(),
                &[&git, "ms@2.0.0", "real@3.0.0", "@s/a@1.0.0 script"][..],
            ),
            (
                "npm-shrinkwrap.json",
                npm_1,
                &["@s/real@3.0.0", "a@1.0.0", "ms@2.0.0"],
            ),
            (
                "web/bun.lock",
                bun,
                &[
                    "@s/a@1.1.0",
                    "h@github:o/h#0123456 0123456",
                    "ms@2.0.0",
                    "real@3.0.0",
                ],
            ),
            ("yarn.lock", &classic, &["@s/a@1.1.0", &git, "real@3.0.0"]),
            ("web/yarn.lock", &berry, &["@s/a@1.1.0", &git, "real@3.0.0"]),
        ] {
            let (mut got, mut want) = (listed(file, text), want.to_vec());
            got.sort();
            want.sort_unstable();
            assert_eq!(got, want, "{file}");
        }
    }

    #[test]
    fn a_broken_lock_is_an_error_that_names_the_file() {
        for (file, text, reason) in [
            ("package-lock.json", "{", "EOF"),
            ("package-lock.json", "{}", "no lockfileVersion"),
            (
                "package-lock.json",
                r#"{"packages": {"node_modules/a": {}}}"#,
                "node_modules/a has no version",
            ),
            (
                "package-lock.json",
                r#"{"lockfileVersion": 1, "dependencies": {"a": {}}}"#,
                "a has no version",
            ),
            ("bun.lock", "{", "Unterminated object"),
            ("bun.lock", "{}", "no lockfileVersion"),
            (
                "bun.lock",
                r#"{"lockfileVersion": 1, "packages": {"a": []}}"#,
                "a has no version",
            ),
            ("yarn.lock", "<<<<<<< HEAD\n", "line 1 is not a lock entry"),
            (
                "yarn.lock",
                "  version \"1\"\n",
                "line 1 is not a lock entry",
            ),
            ("yarn.lock", "a@1:\n  resolved \"x\"\n", "a has no version"),
            (
                "yarn.lock",
                "__metadata:\n  version: 8\na: {}\n",
                "a has no resolution",
            ),
            ("yarn.lock", "__metadata:\n  version: [\n", "line"),
        ] {
            let error = read(file, text).unwrap_err().to_string();
            assert!(error.starts_with(&format!("{file}: ")), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn the_lock_for_pnpm_reads_back_without_the_git_packages() {
        let package = |name: &str, commit: Option<&str>| Locked {
            commit: commit.map(str::to_owned),
            has_install_script: false,
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
        };
        let packages = [package("@s/a", None), package("g", Some(SHA))].into();
        assert_eq!(listed("yarn.lock", &yarn_lock(&packages)), ["@s/a@1.0.0"]);
    }
}
