use serde_json::{Map, Value};

use crate::{Error, checked, json};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub integrity: Option<String>,
    pub name: String,
    pub tarball: Option<String>,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Lock {
    pub jsr: Vec<Package>,
    pub npm: Vec<Package>,
}

#[inline]
pub fn lock(text: &str) -> Result<Lock, Error> {
    let root = json(checked(text)?)?;
    match root.get("version").and_then(Value::as_str) {
        Some("4" | "5") => Ok(Lock {
            jsr: section(&root, "jsr")?,
            npm: section(&root, "npm")?,
        }),
        Some(version) => Err(Error::new(format!(
            "deno.lock version {version} is not read; write it again with a current `deno install`"
        ))),
        None => Err(Error::new("missing version")),
    }
}

fn section(root: &Value, key: &str) -> Result<Vec<Package>, Error> {
    let Some(entries) = root.get(key) else {
        return Ok(Vec::new());
    };
    entries
        .as_object()
        .ok_or_else(|| Error::new(format!("{key} is not a table")))?
        .iter()
        .map(|(id, entry)| package(key, id, entry))
        .collect()
}

fn package(key: &str, id: &str, entry: &Value) -> Result<Package, Error> {
    let fields: &Map<String, Value> = entry
        .as_object()
        .ok_or_else(|| Error::new(format!("{key} entry {id} is not a table")))?;
    let field = |name: &str| fields.get(name).and_then(Value::as_str).map(str::to_owned);
    let (name, resolved) = id
        .char_indices()
        .skip(1)
        .find(|&(_, found)| found == '@')
        .and_then(|(at, _)| Some((id.get(..at)?, id.get(at.saturating_add(1)..)?)))
        .ok_or_else(|| Error::new(format!("{key} entry {id} has no version")))?;
    let version = resolved.split('_').next().unwrap_or(resolved);
    if version.is_empty() {
        return Err(Error::new(format!("{key} entry {id} has no version")));
    }
    Ok(Package {
        integrity: field("integrity"),
        name: name.to_owned(),
        tarball: field("tarball"),
        version: version.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, version: &str, integrity: &str, tarball: Option<&str>) -> Package {
        Package {
            integrity: Some(integrity.to_owned()),
            name: name.to_owned(),
            tarball: tarball.map(str::to_owned),
            version: version.to_owned(),
        }
    }

    #[test]
    fn npm_and_jsr_entries_give_their_names_and_versions() {
        let text = r#"{"version":"5",
            "jsr":{"@std/assert@1.0.19":{"integrity":"aa"}},
            "npm":{"@own/a@1.0.0_react@18.2.0":{"integrity":"sha512-a"},
                   "b@2.0.0-rc.1":{"integrity":"sha512-b","tarball":"https://own.example.com/b.tgz"}}}"#;
        assert_eq!(
            lock(text),
            Ok(Lock {
                jsr: vec![package("@std/assert", "1.0.19", "aa", None)],
                npm: vec![
                    package("@own/a", "1.0.0", "sha512-a", None),
                    package(
                        "b",
                        "2.0.0-rc.1",
                        "sha512-b",
                        Some("https://own.example.com/b.tgz")
                    ),
                ],
            })
        );
    }

    #[test]
    fn a_lock_dx_cannot_read_is_an_error() {
        for (text, message) in [
            ("{}", "missing version"),
            (r#"{"version":"3"}"#, "deno.lock version 3 is not read"),
            (r#"{"version":"5","npm":[]}"#, "npm is not a table"),
            (r#"{"version":"5","npm":{"a@1.0.0":1}}"#, "is not a table"),
            (r#"{"version":"5","npm":{"@own/a":{}}}"#, "has no version"),
            (r#"{"version":"5","jsr":{"a@":{}}}"#, "has no version"),
            ("not json", "expected"),
        ] {
            let error = lock(text).expect_err(text).to_string();
            assert!(error.contains(message), "{text}: {error}");
        }
    }
}
