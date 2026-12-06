//! Parser for rust unused deps output.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::common::ParseError;

/// Rule id of rustc's unused crate dependency lint.
pub const RULE_ID: &str = "unused_crate_dependencies";

const DEPS_MESSAGE_TYPE: &str = "dx_crate_deps";

#[derive(Debug, Deserialize)]
struct CrateDeps {
    #[serde(rename = "crate")]
    crate_name: String,
    deps: BTreeMap<String, String>,
    package: String,
    target: String,
}

#[derive(Debug, Deserialize)]
struct Diagnostic {
    code: Option<Code>,
    message: String,
}

#[derive(Debug, Deserialize)]
struct Code {
    code: String,
}

/// A dependency that the build declares and no code uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedDependency {
    /// The external crate that no source uses.
    pub crate_name: String,
    /// The dependency entry recorded for the crate.
    pub dependency: String,
    /// The package that declares the dependency.
    pub package: String,
    /// The build target that declares the dependency.
    pub target: String,
}

impl UnusedDependency {
    /// Human-readable description of this unused dependency.
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "`{}` is in deps of `{}` but no source uses it",
            self.crate_name, self.target
        )
    }
}

/// Parses the unused-dependency diagnostics from rustc JSON output.
pub fn parse_unused_dependencies(stream: &[u8]) -> Result<Vec<UnusedDependency>, ParseError> {
    let tool = "rustc";
    let text = core::str::from_utf8(stream).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool,
    })?;
    let mut crates = Vec::new();
    let mut unused: Vec<(String, String)> = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|err| ParseError::Shape {
                detail: format!("unparsable line: {err}"),
                tool,
            })?;
        match value
            .get("$message_type")
            .and_then(serde_json::Value::as_str)
        {
            Some(DEPS_MESSAGE_TYPE) => {
                crates.push(serde_json::from_value::<CrateDeps>(value).map_err(|err| {
                    ParseError::Shape {
                        detail: format!("malformed {DEPS_MESSAGE_TYPE}: {err}"),
                        tool,
                    }
                })?);
            }
            Some("diagnostic") => {
                let diagnostic: Diagnostic =
                    serde_json::from_value(value).map_err(|err| ParseError::Shape {
                        detail: format!("malformed diagnostic: {err}"),
                        tool,
                    })?;
                if diagnostic.code.is_some_and(|code| code.code == RULE_ID)
                    && let Some(names) = unused_names(&diagnostic.message)
                {
                    unused.push(names);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for (extern_crate, in_crate) in unused {
        for entry in crates.iter().filter(|entry| entry.crate_name == in_crate) {
            if let Some(dependency) = entry.deps.get(&extern_crate) {
                let item = UnusedDependency {
                    crate_name: extern_crate.clone(),
                    dependency: dependency.clone(),
                    package: entry.package.clone(),
                    target: entry.target.clone(),
                };
                if !found.contains(&item) {
                    found.push(item);
                }
            }
        }
    }
    Ok(found)
}

fn unused_names(message: &str) -> Option<(String, String)> {
    let rest = message.strip_prefix("external crate `")?;
    let (extern_crate, after_name) = rest.split_once('`')?;
    let after_marker = after_name.strip_prefix(" unused in `")?;
    let (in_crate, _) = after_marker.split_once('`')?;
    Some((extern_crate.to_owned(), in_crate.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(extern_crate: &str) -> String {
        format!(
            concat!(
                r#"{{"$message_type":"dx_crate_deps","package":"p","target":"lib","crate":"lib","deps":{{"used":"used","serde":"serde"}}}}"#,
                "\n",
                r#"{{"$message_type":"diagnostic","message":"external crate `{}` unused in `lib`: remove the dependency or add `use {} as _;`","code":{{"code":"unused_crate_dependencies"}},"level":"warning","spans":[],"children":[]}}"#,
            ),
            extern_crate, extern_crate
        )
    }

    #[test]
    fn names_the_unused_dependency() {
        let found = parse_unused_dependencies(stream("serde").as_bytes()).expect("parsed");
        assert_eq!(
            found,
            vec![UnusedDependency {
                package: "p".into(),
                target: "lib".into(),
                dependency: "serde".into(),
                crate_name: "serde".into(),
            }]
        );
    }

    #[test]
    fn ignores_crates_without_a_dep_entry() {
        let found = parse_unused_dependencies(stream("other").as_bytes()).expect("parsed");
        assert!(found.is_empty(), "{found:?}");
    }
}
