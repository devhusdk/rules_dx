use alloc::collections::BTreeMap;
use serde_json::Value;

use crate::{Error, checked, json};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selection {
    Path(String),
    Repository { url: String, version: String },
    Version(String),
}

#[inline]
pub fn selections(text: &str) -> Result<BTreeMap<String, Selection>, Error> {
    let root = json(checked(text)?)?;
    root.get("versions")
        .and_then(Value::as_object)
        .ok_or_else(|| Error::new("missing versions"))?
        .iter()
        .map(|(name, entry)| Ok((name.clone(), selection(name, entry)?)))
        .collect()
}

fn selection(name: &str, entry: &Value) -> Result<Selection, Error> {
    if let Some(version) = entry.as_str() {
        return Ok(Selection::Version(version.to_owned()));
    }
    if let Some(path) = entry.get("path").and_then(Value::as_str) {
        return Ok(Selection::Path(path.to_owned()));
    }
    let version = entry
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new(format!("no version for {name}")))?
        .to_owned();
    Ok(match entry.get("repository") {
        Some(repository) => Selection::Repository {
            url: repository
                .as_str()
                .ok_or_else(|| Error::new(format!("no repository URL for {name}")))?
                .to_owned(),
            version,
        },
        None => Selection::Version(version),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_of_an_entry_is_read() {
        let text = r#"{"fileVersion": 1, "versions": {
            "branch": "~master",
            "forked": {"version": "0123abc", "repository": "git+https://example.com/forked.git"},
            "near": {"path": "../near"},
            "object": {"version": "1.0.0"},
            "plain": "2.0.0"
        }}"#;
        let version = |found: &str| Selection::Version(found.to_owned());
        assert_eq!(
            selections(text),
            Ok(BTreeMap::from([
                ("branch".to_owned(), version("~master")),
                (
                    "forked".to_owned(),
                    Selection::Repository {
                        url: "git+https://example.com/forked.git".to_owned(),
                        version: "0123abc".to_owned(),
                    }
                ),
                ("near".to_owned(), Selection::Path("../near".to_owned())),
                ("object".to_owned(), version("1.0.0")),
                ("plain".to_owned(), version("2.0.0")),
            ]))
        );
        assert_eq!(selections("{\"versions\": {}}"), Ok(BTreeMap::new()));
    }

    #[test]
    fn a_broken_file_is_an_error_with_its_line() {
        for (text, message, line) in [
            ("", "EOF while parsing", Some(1)),
            ("{\n  \"versions\": {", "EOF while parsing", Some(2)),
            ("{}", "missing versions", None),
            ("{\"versions\": []}", "missing versions", None),
            ("{\"versions\": {\"a\": 1}}", "no version for a", None),
            ("{\"versions\": {\"a\": {}}}", "no version for a", None),
            (
                "{\"versions\": {\"a\": {\"version\": \"1\", \"repository\": 1}}}",
                "no repository URL for a",
                None,
            ),
            ("{\n<<<<<<< HEAD\n", "merge conflict marker on line 2", None),
        ] {
            let error = selections(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }
}
