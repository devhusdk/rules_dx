use serde_json::Value;

use crate::{Error, checked, json};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub name: String,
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
            Ok(Package { name, version })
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
            {\"name\": \"alpha\", \"version\": \" 0.1.0-1 \"},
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
