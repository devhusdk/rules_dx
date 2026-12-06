//! Parser for roslyn output.

use crate::ColumnEncoding;
use serde_json::Value;

use super::common::{FileFinding, ParseError};
use super::rust_unused_deps::UnusedDependency;
use super::sarif::{file_url_path, parse_sarif, percent_decoded, suppressed};

const TOOL: &str = "roslyn";

/// The unused reference rule.
pub const UNUSED_REFERENCE_RULE: &str = "RT0001";

const REFERENCE_TRIMMER_RULES: [&str; 3] = ["RT0001", "RT0002", "RT0003"];

const EXEC_ROOT: &str = "/execroot/_main/";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    All,
    Compiler,
}

#[derive(Debug, serde::Deserialize)]
struct DepsMap {
    deps: Vec<MappedDep>,
    package: String,
    target: String,
}

#[derive(Debug, serde::Deserialize)]
struct MappedDep {
    label: String,
    refs: Vec<String>,
}

fn exec_relative(spelled: &str) -> Option<&str> {
    let at = spelled.rfind(EXEC_ROOT)?;
    spelled.get(at + EXEC_ROOT.len()..)
}

fn outside_the_main_repository(prefix: &str) -> bool {
    prefix
        .split('/')
        .any(|segment| matches!(segment, "bazel-out" | "external" | "execroot"))
}

fn owned_file<'input>(uri: &str, files: &[&'input str]) -> Option<&'input str> {
    let spelled = file_url_path(&url::Url::parse(uri).ok()?).ok()?;
    let owned = files
        .iter()
        .map(|file| (*file, file.replace('\\', "/")))
        .collect::<Vec<_>>();
    if let Some(entry) = owned.iter().find(|entry| entry.1 == spelled) {
        return Some(entry.0);
    }
    if let Some(relative) = exec_relative(&spelled) {
        return owned
            .iter()
            .find(|entry| entry.1.trim_start_matches('/') == relative)
            .map(|entry| entry.0);
    }
    owned
        .iter()
        .filter(|entry| {
            spelled
                .strip_suffix(entry.1.trim_start_matches('/'))
                .and_then(|prefix| prefix.strip_suffix('/'))
                .is_some_and(|prefix| !outside_the_main_repository(prefix))
        })
        .max_by_key(|entry| entry.0.len())
        .map(|entry| entry.0)
}

fn keep_locations(result: &mut Value, files: &[&str]) -> bool {
    let Some(locations) = result.get_mut("locations").and_then(Value::as_array_mut) else {
        return false;
    };
    locations.retain_mut(|location| {
        let Some(artifact) = location.pointer_mut("/physicalLocation/artifactLocation") else {
            return true;
        };
        let uri = artifact
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if artifact.get("uriBaseId").is_some() {
            return true;
        }
        if !uri.starts_with("file:") {
            // The worker writes execroot-relative, percent-encoded URIs.
            let decoded = percent_decoded(uri).replace('\\', "/");
            let spelled = |file: &&str| file.replace('\\', "/");
            let exact = files.iter().find(|file| spelled(file) == decoded);
            // An absolute owned file may be named by its tail, but only when that is unambiguous.
            let tail = format!("/{decoded}");
            let mut tails = files
                .iter()
                .filter(|file| file.starts_with('/') && spelled(file).ends_with(&tail));
            let owned = exact.or_else(|| match (tails.next(), tails.next()) {
                (Some(only), None) => Some(only),
                _ => None,
            });
            return match owned {
                Some(file) => {
                    artifact["uri"] = Value::String((*file).to_owned());
                    true
                }
                None => false,
            };
        }
        match owned_file(uri, files) {
            Some(file) => {
                artifact["uri"] = Value::String(file.to_owned());
                true
            }
            None => false,
        }
    });
    !locations.is_empty()
}

fn map_related_locations(result: &mut Value, files: &[&str]) {
    let Some(related) = result
        .get_mut("relatedLocations")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for location in related {
        let Some(artifact) = location.pointer_mut("/physicalLocation/artifactLocation") else {
            continue;
        };
        let uri = artifact
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !uri.starts_with("file:") || artifact.get("uriBaseId").is_some() {
            continue;
        }
        if let Some(file) = owned_file(uri, files) {
            artifact["uri"] = Value::String(file.to_owned());
        }
    }
}

fn analyzer_failure(result: &Value) -> Option<String> {
    let rule = result
        .get("ruleId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let level = result
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !rule.starts_with("AD") && level != "error" && level != "warning" {
        return None;
    }
    let message = result
        .pointer("/message/text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(format!("{rule}: {message}"))
}

fn is_compiler_rule(run: &Value, result: &Value) -> bool {
    let rule = result
        .get("ruleId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let descriptor = result
        .get("ruleIndex")
        .and_then(Value::as_u64)
        .and_then(|index| {
            run.pointer("/tool/driver/rules")
                .and_then(Value::as_array)
                .and_then(|rules| rules.get(usize::try_from(index).ok()?))
        });
    if let Some(descriptor) = descriptor {
        let category = descriptor
            .pointer("/properties/category")
            .and_then(Value::as_str)
            == Some("Compiler");
        let tagged = descriptor
            .pointer("/properties/tags")
            .and_then(Value::as_array)
            .is_some_and(|tags| tags.iter().any(|tag| tag.as_str() == Some("Compiler")));
        return category || tagged;
    }
    rule.strip_prefix("CS").is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Parses roslyn.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_roslyn(
    sarif: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_scoped(TOOL, Scope::All, sarif, code, files)
}

/// Parses csc.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_csc(
    sarif: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_scoped("csc", Scope::Compiler, sarif, code, files)
}

fn scope_result(
    tool: &'static str,
    scope: Scope,
    run: &Value,
    mut result: Value,
    files: &[&str],
    any_error: &mut bool,
) -> Result<Option<Value>, ParseError> {
    if result
        .get("ruleId")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        return Err(ParseError::Shape {
            detail: "result without a rule id".to_owned(),
            tool,
        });
    }
    if result.get("level").and_then(Value::as_str) == Some("error") {
        *any_error = true;
    }
    if scope == Scope::Compiler && !is_compiler_rule(run, &result) {
        return Ok(None);
    }
    let rule = result
        .get("ruleId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if REFERENCE_TRIMMER_RULES.contains(&rule) {
        return Ok(None);
    }
    if !rule.starts_with("AD")
        && suppressed(
            result
                .get("suppressions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|suppression| suppression.get("status")),
        )
    {
        return Ok(None);
    }
    let has_locations = result
        .get("locations")
        .and_then(Value::as_array)
        .is_some_and(|locations| !locations.is_empty());
    if !has_locations {
        if let Some(detail) = analyzer_failure(&result) {
            return Err(ParseError::Incomplete { detail, tool });
        }
        return Ok(None);
    }
    if keep_locations(&mut result, files) {
        map_related_locations(&mut result, files);
        return Ok(Some(result));
    } else if result.get("level").and_then(Value::as_str) == Some("error") {
        let failing_rule = result
            .get("ruleId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let message = result
            .pointer("/message/text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Err(ParseError::Incomplete {
            detail: format!("{failing_rule} outside the checked files: {message}"),
            tool,
        });
    }
    Ok(None)
}

fn parse_scoped(
    tool: &'static str,
    scope: Scope,
    sarif: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut log: Value = serde_json::from_slice(sarif).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool,
    })?;
    let mut any_error = false;
    for run in log
        .get_mut("runs")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let Some(all) = run
            .get_mut("results")
            .and_then(Value::as_array_mut)
            .map(core::mem::take)
        else {
            continue;
        };
        let mut kept = Vec::with_capacity(all.len());
        for entry in all {
            if let Some(result) = scope_result(tool, scope, run, entry, files, &mut any_error)? {
                kept.push(result);
            }
        }
        run["results"] = Value::Array(kept);
    }
    if code != Some(0i32) && !any_error {
        let exit = code.map_or_else(|| "signal".to_owned(), |code| code.to_string());
        return Err(ParseError::Incomplete {
            detail: format!("csc exit {exit} without error results"),
            tool,
        });
    }
    let bytes = serde_json::to_vec(&log).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool,
    })?;
    let exit_code = if scope == Scope::Compiler {
        Some(0i32)
    } else {
        code
    };
    parse_sarif(tool, &bytes, exit_code, files, ColumnEncoding::Utf16)
}

/// Parses unused references.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_unused_references(
    sarif: &[u8],
    map: &[u8],
) -> Result<Vec<UnusedDependency>, ParseError> {
    let log: Value = serde_json::from_slice(sarif).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let deps_map: DepsMap = serde_json::from_slice(map).map_err(|err| ParseError::Json {
        detail: format!("dependency map: {err}"),
        tool: TOOL,
    })?;
    let mut reported: Vec<&str> = Vec::new();
    for run in log
        .get("runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for result in run
            .get("results")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if result.get("ruleId").and_then(Value::as_str) != Some(UNUSED_REFERENCE_RULE) {
                continue;
            }
            let text = result
                .pointer("/message/text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if let Some(label) = text
                .strip_prefix("Reference ")
                .and_then(|rest| rest.strip_suffix(" can be removed"))
            {
                reported.push(label);
            }
        }
    }
    Ok(deps_map
        .deps
        .iter()
        .filter(|dep| {
            reported.iter().filter(|label| **label == dep.label).count() >= dep.refs.len()
        })
        .map(|dep| UnusedDependency {
            crate_name: dep.label.clone(),
            dependency: dep
                .label
                .rsplit(':')
                .next()
                .unwrap_or(&dep.label)
                .to_owned(),
            package: deps_map.package.clone(),
            target: deps_map.target.clone(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TextPosition, ToolSeverity};

    const SINGLE: &str = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "csc"}}, "results": [{"ruleId": "CA1822", "level": "warning", "message": {"text": "Member 'Greet' does not access instance data"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "csharp/tests/fixtures/roslyn/Sample.cs"}, "region": {"startLine": 7, "startColumn": 19, "endLine": 7, "endColumn": 24}}}]}]}]}"#;

    const EXECROOT: &str = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CA1016","level":"note","message":{"text":"Mark assemblies"}},{"ruleId":"CA1822","level":"note","message":{"text":"static"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///work/sandbox/1/execroot/_main/core/Greeter.cs"},"region":{"startLine":6,"startColumn":19}}}]},{"ruleId":"CS8019","level":"warning","message":{"text":"generated"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///work/sandbox/1/execroot/_main/bazel-out/gen/Other.cs"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#;

    const SAMPLE: &str = "csharp/tests/fixtures/roslyn/Sample.cs";

    const DEPS: &str = r#"{"package":"app","target":"lib","deps":[{"label":"@@//app:used","refs":["a.dll"]},{"label":"@@//app:unused","refs":["b.dll"]},{"label":"@@//app:pair","refs":["c.dll","d.dll"]}]}"#;

    fn parse_exit_zero(sarif: &[u8], files: &[&str]) -> Result<Vec<FileFinding>, ParseError> {
        parse_roslyn(sarif, Some(0), files)
    }

    #[test]
    fn roslyn_reports_sarif_results() {
        let findings = parse_exit_zero(
            SINGLE.as_bytes(),
            &["csharp/tests/fixtures/roslyn/Sample.cs"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "CA1822");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            findings[0].finding.start,
            TextPosition {
                line: 7,
                column: 19
            }
        );
        let end = findings[0].finding.end.expect("extent");
        assert_eq!((end.line, end.column), (7, 24));
        let clean = parse_exit_zero(
            br#"{"version": "2.1.0", "runs": []}"#,
            &["csharp/tests/fixtures/roslyn/Sample.cs"],
        )
        .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        let elsewhere = parse_exit_zero(SINGLE.as_bytes(), &["other.cs"]).expect("parsed");
        assert!(elsewhere.is_empty(), "{elsewhere:?}");
        assert!(parse_exit_zero(b"not json", &["x"]).err().is_some());
        assert!(parse_exit_zero(&[0xff], &["x"]).err().is_some());
        let no_rule = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"","locations":[]}]}]}"#;
        assert!(parse_exit_zero(no_rule.as_bytes(), &["x"]).err().is_some());
    }

    #[test]
    fn roslyn_resolves_base_ids_and_every_location() {
        let log = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"originalUriBaseIds":{"%SRCROOT%":{"uri":"file:///src/"}},"results":[{"ruleId":"CA1822","level":"warning","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"Sample.cs","uriBaseId":"%SRCROOT%"},"region":{"startLine":7,"startColumn":19}}},{"physicalLocation":{"artifactLocation":{"uri":"Other.cs"},"region":{"startLine":9,"startColumn":1}}}]}]}]}"#;
        let findings =
            parse_exit_zero(log.as_bytes(), &["/src/Sample.cs", "/src/Other.cs"]).expect("parsed");
        let files: Vec<&str> = findings.iter().map(|found| found.file.as_str()).collect();
        assert_eq!(files, vec!["/src/Sample.cs", "/src/Other.cs"]);
        assert_eq!(
            findings[1].finding.start,
            TextPosition { line: 9, column: 1 }
        );
    }

    #[test]
    fn roslyn_reports_unused_members_as_warnings() {
        let log = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"IDE0051","level":"warning","message":{"text":"Private member 'Unused' is unused"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"csharp/tests/fixtures/roslyn/Sample.cs"},"region":{"startLine":5,"startColumn":24,"endLine":5,"endColumn":30}}}]}]}]}"#;
        let findings = parse_exit_zero(log.as_bytes(), &["csharp/tests/fixtures/roslyn/Sample.cs"])
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "IDE0051");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn roslyn_maps_execroot_paths_to_owned_files_and_skips_the_rest() {
        let findings = parse_exit_zero(EXECROOT.as_bytes(), &["core/Greeter.cs"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "core/Greeter.cs");
        assert_eq!(findings[0].finding.rule_id, "CA1822");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Info);
    }

    #[test]
    fn roslyn_keeps_execroot_relative_paths_and_skips_generated_and_external_ones() {
        let log = warnings_at(&[
            "core/Greeter.cs",
            "bazel-out/k8-fastbuild/bin/core/Greeter.cs",
            "external/foo/Greeter.cs",
        ]);
        let findings = parse_exit_zero(log.as_bytes(), &["core/Greeter.cs"]).expect("parsed");
        assert_eq!(files_of(&findings), vec!["core/Greeter.cs"]);
        let broken = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CS0103","level":"error","message":{"text":"no name"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"bazel-out/k8/bin/gen/Other.cs"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#;
        let error =
            parse_exit_zero(broken.as_bytes(), &["core/Greeter.cs"]).expect_err("incomplete");
        assert!(error.to_string().contains("CS0103"), "{error}");
    }

    #[test]
    fn roslyn_decodes_relative_paths_and_keeps_owned_generated_sources() {
        let log = warnings_at(&[
            "core/My%20File.cs",
            "bazel-out/k8-fastbuild/bin/gen/Made.cs",
            "bazel-out/k8-fastbuild/bin/gen/Other.cs",
        ]);
        let files = ["core/My File.cs", "bazel-out/k8-fastbuild/bin/gen/Made.cs"];
        let findings = parse_exit_zero(log.as_bytes(), &files).expect("parsed");
        assert_eq!(files_of(&findings), files.to_vec());
    }

    #[test]
    fn roslyn_does_not_claim_a_relative_file_by_its_tail() {
        let log = warnings_at(&["Foo.cs"]);
        let findings = parse_exit_zero(log.as_bytes(), &["app/Foo.cs"]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn roslyn_does_not_pick_between_two_owned_files_with_the_same_tail() {
        let log = warnings_at(&["Other.cs"]);
        let findings =
            parse_exit_zero(log.as_bytes(), &["/a/Other.cs", "/b/Other.cs"]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn roslyn_maps_execroot_related_locations_to_owned_files() {
        let log = csc(
            r#"{"ruleId":"CA1822","level":"warning","message":{"text":"static"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///w/execroot/_main/core/Greeter.cs"},"region":{"startLine":6,"startColumn":19}}}],"relatedLocations":[{"message":{"text":"declared here"},"physicalLocation":{"artifactLocation":{"uri":"file:///w/execroot/_main/core/Greeter.cs"},"region":{"startLine":2,"startColumn":3}}},{"message":{"text":"generated"},"physicalLocation":{"artifactLocation":{"uri":"file:///w/execroot/_main/bazel-out/gen/Other.cs"},"region":{"startLine":1,"startColumn":1}}}]}"#,
        );
        let findings = parse_exit_zero(log.as_bytes(), &["core/Greeter.cs"]).expect("parsed");
        let related = &findings[0].finding.related;
        assert_eq!(related.len(), 2);
        let location = related[0].location.as_ref().expect("owned related file");
        assert_eq!(location.file, "core/Greeter.cs");
        assert!(related[1].location.is_none());
    }

    #[test]
    fn roslyn_fails_when_an_analyzer_did_not_run() {
        let crashed = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"AD0001","level":"warning","message":{"text":"Analyzer 'X' threw an exception"}}]}]}"#;
        let error = parse_exit_zero(crashed.as_bytes(), &["a.cs"]).expect_err("incomplete");
        assert!(error.to_string().contains("AD0001"), "{error}");
        let broken = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CS5001","level":"error","message":{"text":"no entry point"}}]}]}"#;
        assert!(
            parse_exit_zero(broken.as_bytes(), &["a.cs"])
                .err()
                .is_some()
        );
        let load = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CS8034","level":"warning","message":{"text":"Unable to load analyzer"}}]}]}"#;
        let error = parse_exit_zero(load.as_bytes(), &["a.cs"]).expect_err("incomplete");
        assert!(error.to_string().contains("CS8034"), "{error}");
        let raised = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CA1016","level":"warning","message":{"text":"Mark assemblies"}}]}]}"#;
        assert!(
            parse_exit_zero(raised.as_bytes(), &["a.cs"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn roslyn_fails_on_compile_errors_in_unowned_files() {
        let generated = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CS0103","level":"error","message":{"text":"name does not exist"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///work/execroot/_main/bazel-out/gen/Other.cs"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#;
        let error = parse_exit_zero(generated.as_bytes(), &["a.cs"]).expect_err("incomplete");
        assert!(error.to_string().contains("CS0103"), "{error}");
    }

    fn warnings_at(uris: &[&str]) -> String {
        let results = uris
            .iter()
            .enumerate()
            .map(|(line, uri)| {
                let line = line + 1;
                format!(
                    r#"{{"ruleId":"CA1822","level":"warning","message":{{"text":"static"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"{uri}"}},"region":{{"startLine":{line},"startColumn":1}}}}}}]}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"csc"}}}},"results":[{results}]}}]}}"#
        )
    }

    fn files_of(findings: &[FileFinding]) -> Vec<&str> {
        findings.iter().map(|found| found.file.as_str()).collect()
    }

    #[test]
    fn roslyn_ignores_generated_and_external_suffix_collisions() {
        let log = warnings_at(&[
            "file:///w/sandbox/3/execroot/_main/bazel-out/k8-fastbuild/bin/gen/Program.cs",
            "file:///w/execroot/_main/external/foo/Program.cs",
            "file:///w/execroot/_main/external/foo/app/Program.cs",
            "file:///w/execroot/foo/Program.cs",
            "file:///w/execroot/_main/app/Program.cs",
        ]);
        let findings =
            parse_exit_zero(log.as_bytes(), &["Program.cs", "app/Program.cs"]).expect("parsed");
        assert_eq!(files_of(&findings), vec!["app/Program.cs"]);
    }

    #[test]
    fn roslyn_maps_remote_and_windows_paths_to_owned_files() {
        let remote = warnings_at(&[
            "file:///b/f/w/core/Greeter.cs",
            "file:///b/f/w/bazel-out/k8/bin/core/Greeter.cs",
            "file:///b/f/my_external/core/Greeter.cs",
        ]);
        let findings = parse_exit_zero(remote.as_bytes(), &["core/Greeter.cs"]).expect("parsed");
        assert_eq!(
            files_of(&findings),
            vec!["core/Greeter.cs", "core/Greeter.cs"]
        );
        let windows = warnings_at(&["file:///C:/b/execroot/_main/core/Greeter.cs"]);
        let findings = parse_exit_zero(windows.as_bytes(), &["core/Greeter.cs"]).expect("parsed");
        assert_eq!(files_of(&findings), vec!["core/Greeter.cs"]);
        let nested =
            warnings_at(&["file:///home/execroot/_main/cache/execroot/_main/core/Greeter.cs"]);
        let findings = parse_exit_zero(nested.as_bytes(), &["core/Greeter.cs"]).expect("parsed");
        assert_eq!(files_of(&findings), vec!["core/Greeter.cs"]);
        let absolute = warnings_at(&["file:///src/execroot/_main/core/Greeter.cs"]);
        let findings = parse_exit_zero(
            absolute.as_bytes(),
            &["/src/execroot/_main/core/Greeter.cs"],
        )
        .expect("parsed");
        assert_eq!(
            files_of(&findings),
            vec!["/src/execroot/_main/core/Greeter.cs"]
        );
    }

    #[test]
    fn roslyn_fails_on_compile_errors_in_generated_files_named_like_owned_ones() {
        let generated = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CS0103","level":"error","message":{"text":"name does not exist"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///w/execroot/_main/bazel-out/k8-fastbuild/bin/gen/Program.cs"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#;
        let error = parse_exit_zero(generated.as_bytes(), &["Program.cs"]).expect_err("incomplete");
        assert!(error.to_string().contains("CS0103"), "{error}");
    }

    fn csc(results: &str) -> String {
        format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"csc"}}}},"results":[{results}]}}]}}"#
        )
    }

    fn located(suppressions: &str) -> String {
        csc(&format!(
            r#"{{"ruleId":"CA1822","level":"warning","message":{{"text":"static"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"{SAMPLE}"}},"region":{{"startLine":7,"startColumn":19}}}}}}],"suppressions":{suppressions}}}"#
        ))
    }

    fn assembly(suppressions: &str) -> String {
        csc(&format!(
            r#"{{"ruleId":"CA1016","level":"warning","message":{{"text":"Mark assemblies"}},"suppressions":{suppressions}}}"#
        ))
    }

    #[test]
    fn roslyn_drops_suppressed_results() {
        let in_source = r#"[{"kind":"inSource"}]"#;
        let findings = parse_exit_zero(located(in_source).as_bytes(), &[SAMPLE]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");

        let findings = parse_exit_zero(assembly(in_source).as_bytes(), &["a.cs"]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");

        let unowned = csc(
            r#"{"ruleId":"CS0103","level":"error","message":{"text":"name does not exist"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///work/execroot/_main/bazel-out/gen/Other.cs"},"region":{"startLine":1,"startColumn":1}}}],"suppressions":[{"kind":"inSource","status":"accepted"}]}"#,
        );
        let findings = parse_exit_zero(unowned.as_bytes(), &["a.cs"]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");

        let crashed = csc(
            r#"{"ruleId":"AD0001","level":"warning","message":{"text":"Analyzer 'X' threw an exception"},"suppressions":[{"kind":"inSource"}]}"#,
        );
        let error = parse_exit_zero(crashed.as_bytes(), &["a.cs"]).expect_err("incomplete");
        assert!(
            matches!(error, ParseError::Incomplete { tool: _, detail: _ }),
            "{error}"
        );
        assert!(error.to_string().contains("AD0001"), "{error}");

        for open in [
            r#"[{"kind":"inSource","status":"rejected"}]"#,
            r#"[{"kind":"inSource","status":"underReview"}]"#,
            r#"[{"kind":"inSource"},{"kind":"external","status":"underReview"}]"#,
            "[]",
        ] {
            let findings = parse_exit_zero(located(open).as_bytes(), &[SAMPLE]).expect("parsed");
            assert_eq!(findings.len(), 1, "{open}");
            assert_eq!(findings[0].finding.rule_id, "CA1822");
            let error = parse_exit_zero(assembly(open).as_bytes(), &["a.cs"]).expect_err(open);
            assert!(
                matches!(error, ParseError::Incomplete { tool: _, detail: _ }),
                "{error}"
            );
            assert!(error.to_string().contains("CA1016"), "{error}");
        }
    }

    #[test]
    fn roslyn_fails_when_csc_exits_nonzero_without_error_results() {
        let empty = csc("");
        let error = parse_roslyn(empty.as_bytes(), Some(1i32), &["a.cs"]).expect_err("incomplete");
        assert!(
            matches!(error, ParseError::Incomplete { tool: _, detail: _ }),
            "{error}"
        );
        assert!(
            parse_roslyn(empty.as_bytes(), None, &["a.cs"])
                .err()
                .is_some()
        );
        let warning = located("[]");
        assert!(
            parse_roslyn(warning.as_bytes(), Some(1i32), &[SAMPLE])
                .err()
                .is_some()
        );
        let compile_error = csc(
            r#"{"ruleId":"CS0103","level":"error","message":{"text":"The name 'x' does not exist"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.cs"},"region":{"startLine":3,"startColumn":5}}}]}"#,
        );
        let findings =
            parse_roslyn(compile_error.as_bytes(), Some(1i32), &["a.cs"]).expect("compile error");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "CS0103");
    }

    fn mixed(exit_level: &str) -> String {
        format!(
            r#"{{"version": "2.1.0", "runs": [{{"tool": {{"driver": {{"name": "csc", "rules": [
            {{"id": "CS0029", "properties": {{"category": "Compiler", "tags": ["Compiler"]}}}},
            {{"id": "CA1822", "properties": {{"category": "Performance"}}}}]}}}},
            "results": [
            {{"ruleId": "CS0029", "ruleIndex": 0, "level": "{exit_level}", "message": {{"text": "cannot convert"}}, "locations": [{{"physicalLocation": {{"artifactLocation": {{"uri": "a.cs"}}, "region": {{"startLine": 3, "startColumn": 5}}}}}}]}},
            {{"ruleId": "CA1822", "ruleIndex": 1, "level": "warning", "message": {{"text": "static"}}, "locations": [{{"physicalLocation": {{"artifactLocation": {{"uri": "a.cs"}}, "region": {{"startLine": 4, "startColumn": 1}}}}}}]}}]}}]}}"#
        )
    }

    #[test]
    fn csc_keeps_only_compiler_diagnostics() {
        let log = mixed("error");
        let found = parse_csc(log.as_bytes(), Some(1i32), &["a.cs"]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "CS0029");
        let all = parse_roslyn(log.as_bytes(), Some(1i32), &["a.cs"]).expect("parsed");
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn csc_ignores_analyzer_only_failures() {
        let log = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "csc"}}, "results": [{"ruleId": "CA2000", "level": "error", "message": {"text": "x"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "a.cs"}, "region": {"startLine": 1, "startColumn": 1}}}]}]}]}"#;
        let found = parse_csc(log.as_bytes(), Some(1i32), &["a.cs"]).expect("clean");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn csc_silent_failure_is_incomplete() {
        let log = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "csc"}}, "results": []}]}"#;
        let err = parse_csc(log.as_bytes(), Some(1i32), &["a.cs"]).expect_err("incomplete");
        assert!(matches!(
            err,
            ParseError::Incomplete {
                detail: _,
                tool: "csc",
            }
        ));
    }

    #[test]
    fn csc_falls_back_to_the_rule_id_without_a_descriptor() {
        let log = r#"{"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "csc"}}, "results": [{"ruleId": "CS0168", "level": "warning", "message": {"text": "x"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "a.cs"}, "region": {"startLine": 1, "startColumn": 1}}}]}, {"ruleId": "CA1822", "level": "warning", "message": {"text": "x"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "a.cs"}, "region": {"startLine": 2, "startColumn": 1}}}]}]}]}"#;
        let found = parse_csc(log.as_bytes(), Some(0i32), &["a.cs"]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "CS0168");
    }

    fn trimmer(messages: &[&str]) -> String {
        let results = messages
            .iter()
            .map(|text| {
                format!(r#"{{"ruleId":"RT0001","level":"warning","message":{{"text":"{text}"}}}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"csc"}}}},"results":[{results}]}}]}}"#
        )
    }

    #[test]
    fn reference_trimmer_findings_name_the_unused_dependency() {
        let log = trimmer(&["Reference @@//app:unused can be removed"]);
        let found = parse_unused_references(log.as_bytes(), DEPS.as_bytes()).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].package, "app");
        assert_eq!(found[0].target, "lib");
        assert_eq!(found[0].dependency, "unused");
        assert_eq!(found[0].crate_name, "@@//app:unused");
    }

    #[test]
    fn reference_trimmer_keeps_a_dependency_with_one_used_assembly() {
        let log = trimmer(&["Reference @@//app:pair can be removed"]);
        let found = parse_unused_references(log.as_bytes(), DEPS.as_bytes()).expect("parsed");
        assert!(found.is_empty(), "{found:?}");
        let both = trimmer(&[
            "Reference @@//app:pair can be removed",
            "Reference @@//app:pair can be removed",
        ]);
        let found = parse_unused_references(both.as_bytes(), DEPS.as_bytes()).expect("parsed");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn reference_trimmer_results_are_not_roslyn_failures() {
        let log = trimmer(&["Reference @@//app:unused can be removed"]);
        let findings = parse_exit_zero(log.as_bytes(), &["a.cs"]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn reference_trimmer_rejects_a_malformed_dependency_map() {
        let log = trimmer(&[]);
        assert!(
            parse_unused_references(log.as_bytes(), b"{")
                .err()
                .is_some()
        );
        assert!(
            parse_unused_references(b"not json", DEPS.as_bytes())
                .err()
                .is_some()
        );
    }
}
