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

#[inline]
pub fn provides(text: &str) -> Result<BTreeMap<String, Vec<String>>, Error> {
    json(checked(text)?)?
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new("missing packages"))?
        .iter()
        .map(|entry| {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::new("a package has no name"))?;
            let provided = entry
                .get("provides")
                .and_then(Value::as_array)
                .and_then(|names| {
                    names
                        .iter()
                        .map(|provided| provided.as_str().map(str::to_owned))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| Error::new(format!("no readable \"provides\" for {name}")))?;
            Ok((name.to_owned(), provided))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provides_lists_the_names_of_each_package_or_fails() {
        let text = r#"{"packages": [{"name": "swift-nio", "provides": ["NIO", "NIOCore"]}, {"name": "plugin", "provides": []}]}"#;
        let found = provides(text).expect("parses");
        assert_eq!(found["swift-nio"], ["NIO", "NIOCore"]);
        assert_eq!(found["plugin"], [""; 0]);
        for (broken, message) in [
            ("{}", "missing packages"),
            (
                r#"{"packages": [{"provides": []}]}"#,
                "a package has no name",
            ),
            (
                r#"{"packages": [{"name": "a"}]}"#,
                "no readable \"provides\" for a",
            ),
            (
                r#"{"packages": [{"name": "a", "provides": ["A", 1]}]}"#,
                "no readable \"provides\" for a",
            ),
        ] {
            let error = provides(broken).expect_err(broken);
            assert_eq!(error.to_string(), message);
        }
    }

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
