use alloc::collections::BTreeMap;
use dx_plan::resolve::{QueryFailure, QueryRunner, ResolveError};
use dx_process::SettinglessVerb;
use serde_json::Value;
use std::path::Path;

const VERB: &str = "show_repo";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RepoDefinition(BTreeMap<String, Value>);

fn unreadable(detail: String) -> ResolveError {
    ResolveError::query(VERB, QueryFailure::Output { detail })
}

impl RepoDefinition {
    fn parse(line: &str) -> Result<(String, Self), ResolveError> {
        let record: Value =
            serde_json::from_str(line).map_err(|error| unreadable(error.to_string()))?;
        let text = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| unreadable(format!("a record has no {key}")))
        };
        let attributes = record
            .get("attribute")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|attribute| Ok((text(attribute, "name")?, attribute.clone())))
            .collect::<Result<_, ResolveError>>()?;
        Ok((text(&record, "canonicalName")?, Self(attributes)))
    }

    #[inline]
    #[must_use]
    pub fn text(&self, attribute: &str) -> Option<&str> {
        self.0
            .get(attribute)?
            .get("stringValue")?
            .as_str()
            .filter(|text| !text.is_empty())
    }

    #[inline]
    pub fn texts(&self, attribute: &str) -> impl Iterator<Item = &str> {
        self.items(attribute, "stringListValue")
            .filter_map(Value::as_str)
    }

    #[inline]
    pub fn entries(&self, attribute: &str) -> impl Iterator<Item = (&str, &str)> {
        self.items(attribute, "stringDictValue")
            .filter_map(|entry| Some((entry.get("key")?.as_str()?, entry.get("value")?.as_str()?)))
    }

    fn items(&self, attribute: &str, kind: &str) -> impl Iterator<Item = &Value> {
        self.0
            .get(attribute)
            .and_then(|found| found.get(kind))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    }
}

#[inline]
pub fn show_repos(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    canonical_names: &[String],
) -> Result<Vec<RepoDefinition>, ResolveError> {
    if canonical_names.is_empty() {
        return Ok(Vec::new());
    }
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Mod, startup_options);
    argv.extend([VERB, "--output=streamed_jsonproto"].map(str::to_owned));
    argv.extend(canonical_names.iter().map(|name| format!("@@{name}")));
    let result = ResolveError::run(runner, &argv, workspace, VERB)?;
    let mut shown = String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(RepoDefinition::parse)
        .collect::<Result<BTreeMap<String, RepoDefinition>, ResolveError>>()?;
    canonical_names
        .iter()
        .map(|name| {
            shown
                .remove(name)
                .ok_or_else(|| unreadable(format!("no record for @@{name}")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::show_repos;
    use dx_plan::resolve::{QueryResult, QueryRunner};
    use std::io;
    use std::path::Path;

    struct Answer(&'static str);

    impl QueryRunner for Answer {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: self.0.as_bytes().to_vec(),
            })
        }
    }

    #[test]
    fn an_answer_that_leaves_a_repository_unknown_fails() {
        for (stdout, want) in [
            ("", "no record for @@go+lib"),
            (r#"{"canonicalName": "go+other"}"#, "no record for @@go+lib"),
            (r#"{"attribute": []}"#, "a record has no canonicalName"),
            (
                r#"{"canonicalName": "go+lib", "attribute": [{}]}"#,
                "a record has no name",
            ),
        ] {
            let error = show_repos(
                Path::new("/workspace"),
                &Answer(stdout),
                &[],
                &["go+lib".to_owned()],
            )
            .expect_err(want)
            .to_string();
            assert!(error.contains(want), "{error}");
        }
    }
}
