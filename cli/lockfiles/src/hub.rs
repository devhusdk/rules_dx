use alloc::collections::BTreeMap;

use serde_json::Value;

use crate::{Error, checked, json};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub name: String,
    pub urls: Vec<String>,
    pub version: String,
}

#[inline]
pub fn inputs(text: &str) -> Result<BTreeMap<String, String>, Error> {
    let lock = json(checked(text)?)?;
    let Some(recorded) = lock.get("inputs") else {
        return Ok(BTreeMap::new());
    };
    recorded
        .as_object()
        .ok_or_else(|| Error::new("inputs is not an object"))?
        .iter()
        .map(|(file, digest)| {
            let hex = digest
                .as_str()
                .ok_or_else(|| Error::new(format!("no digest for the input {file}")))?;
            Ok((file.clone(), hex.to_owned()))
        })
        .collect()
}

#[inline]
pub fn packages(text: &str) -> Result<Vec<Package>, Error> {
    json(checked(text)?)?
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new("missing packages"))?
        .iter()
        .map(|entry| {
            let field = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
            };
            let name = field("name").ok_or_else(|| Error::new("a package has no name"))?;
            let version =
                field("version").ok_or_else(|| Error::new(format!("no version for {name}")))?;
            let archives = entry.get("archives").and_then(Value::as_array);
            let urls = archives
                .into_iter()
                .flatten()
                .filter_map(|archive| archive.get("urls")?.as_array())
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            Ok(Package {
                name,
                urls,
                version,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_keep_their_order_and_repeats() {
        let text = "\u{feff}{\"schema\": 1, \"ecosystem\": \"hex\", \"packages\": [
            {\"name\": \"zeta\", \"version\": \"v1.2.0\", \"deps\": []},
            {\"name\": \"alpha\", \"version\": \" 0.1.0-1 \", \"archives\": [
                {\"urls\": [\"https://a.example/1\", \"https://b.example/1\"]}, {\"urls\": [\"https://a.example/2\"]}
            ]},
            {\"name\": \"zeta\", \"version\": \"v1.2.0\"}
        ]}";
        let found = packages(text).expect("parses");
        let pairs: Vec<_> = found
            .iter()
            .map(|package| (package.name.as_str(), package.version.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [("zeta", "v1.2.0"), ("alpha", "0.1.0-1"), ("zeta", "v1.2.0")]
        );
        let urls = found.iter().map(|package| package.urls.as_slice());
        let listed = [
            "https://a.example/1",
            "https://b.example/1",
            "https://a.example/2",
        ]
        .map(str::to_owned);
        assert_eq!(urls.collect::<Vec<_>>(), [&[], &listed[..], &[]]);
        assert_eq!(packages("{\"packages\": []}"), Ok(Vec::new()));
    }

    #[test]
    fn inputs_map_each_file_to_its_digest() {
        let text = r#"{"inputs": {"b.toml": "11", "a.toml": "00"}, "packages": []}"#;
        assert_eq!(
            inputs(text),
            Ok(BTreeMap::from([("a.toml", "00"), ("b.toml", "11")].map(
                |(file, digest)| (file.to_owned(), digest.to_owned())
            )))
        );
        assert_eq!(inputs("{\"packages\": []}"), Ok(BTreeMap::new()));
        for (broken, message) in [
            ("{", "EOF while parsing"),
            ("<<<<<<< HEAD\n", "merge conflict marker on line 1"),
            ("{\"inputs\": []}", "inputs is not an object"),
            (
                "{\"inputs\": {\"a.toml\": 1}}",
                "no digest for the input a.toml",
            ),
        ] {
            let error = inputs(broken).expect_err(broken);
            assert!(error.to_string().starts_with(message), "{broken}: {error}");
        }
    }

    #[test]
    fn a_broken_file_is_an_error_with_its_line() {
        for (text, message, line) in [
            ("", "EOF while parsing", Some(1)),
            ("%{}", "expected value", Some(1)),
            ("{\n  \"packages\": [", "EOF while parsing", Some(2)),
            ("[]", "missing packages", None),
            ("{\"schema\": 1}", "missing packages", None),
            ("{\"packages\": {}}", "missing packages", None),
            ("{\"packages\": [\"a\"]}", "a package has no name", None),
            (
                "{\"packages\": [{\"name\": \" \", \"version\": \"1\"}]}",
                "a package has no name",
                None,
            ),
            (
                "{\"packages\": [{\"name\": \"a\"}]}",
                "no version for a",
                None,
            ),
            (
                "{\"packages\": [{\"name\": \"a\", \"version\": \"\"}]}",
                "no version for a",
                None,
            ),
            (
                "{\"packages\": [{\"name\": \"a\", \"version\": 1}]}",
                "no version for a",
                None,
            ),
            ("{\n<<<<<<< HEAD\n", "merge conflict marker on line 2", None),
        ] {
            let error = packages(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }
}
