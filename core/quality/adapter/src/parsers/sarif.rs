//! Parser for sarif output.

use std::collections::HashMap;
use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path};

use url::Url;

use serde_sarif::sarif::{ArtifactLocation, Invocation, Notification, Region, ResultLevel, Sarif};

use super::common::{FileFinding, ParseError, code_name};
use crate::{
    ColumnEncoding, Finding, LINE_END, Related, RelatedLocation, TextPosition, ToolSeverity,
};

const MAX_RELATED: usize = 32;

struct FileIndex<'input> {
    exact: HashMap<String, &'input str>,
    spelled: Vec<(String, &'input str)>,
}

impl<'input> FileIndex<'input> {
    fn exact(&self, spelling: &str) -> Option<&'input str> {
        self.exact.get(spelling).copied()
    }

    fn matching(&self, path: &str) -> Option<&'input str> {
        self.exact(path)
            .or_else(|| self.unique_suffix(&suffix_for(path)))
    }

    fn new(files: &[&'input str]) -> Self {
        let spelled: Vec<(String, &'input str)> = files
            .iter()
            .map(|file| (host_spelling(file), *file))
            .collect();
        let mut exact = HashMap::with_capacity(spelled.len());
        for entry in &spelled {
            let _: &mut &str = exact.entry(entry.0.clone()).or_insert(entry.1);
        }
        Self { exact, spelled }
    }

    fn unique_suffix(&self, suffix: &str) -> Option<&'input str> {
        let mut hits = self
            .spelled
            .iter()
            .filter(|entry| entry.0.ends_with(suffix));
        let &(_, hit) = hits.next()?;
        hits.next().is_none().then_some(hit)
    }
}

fn sarif_severity(level: Option<ResultLevel>) -> ToolSeverity {
    match level {
        None | Some(ResultLevel::Warning) => ToolSeverity::Warning,
        Some(ResultLevel::Error) => ToolSeverity::Error,
        Some(ResultLevel::Note | ResultLevel::None) => ToolSeverity::Info,
    }
}

fn drive_rooted(path: &str) -> bool {
    dx_path::drive_rooted(path.trim_start_matches('/'))
}

fn rooted(path: &str) -> bool {
    path.starts_with(['/', MAIN_SEPARATOR]) || drive_rooted(path)
}

fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                let _: Option<&str> = parts.pop();
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join(MAIN_SEPARATOR_STR);
    if drive_rooted(path) {
        joined
    } else if path.starts_with('/') {
        format!("{MAIN_SEPARATOR_STR}{joined}")
    } else {
        joined
    }
}

fn suffix_for(path: &str) -> String {
    let spelled = host_spelling(path);
    if rooted(path) {
        spelled
    } else {
        format!("{MAIN_SEPARATOR_STR}{spelled}")
    }
}

fn host_spelling(file: &str) -> String {
    dx_path::native(Path::new(file)).replace('/', MAIN_SEPARATOR_STR)
}

fn parse_reference(tool: &'static str, base: &Url, text: &str) -> Result<Url, ParseError> {
    let mut chars = text.chars();
    let drive_like = matches!((chars.next(), chars.next()), (Some(letter), Some(':')) if letter.is_ascii_alphabetic());
    let reference = if drive_like {
        format!("./{text}")
    } else {
        text.to_owned()
    };
    let url = Url::options()
        .base_url(Some(base))
        .parse(&reference)
        .map_err(|err| ParseError::Shape {
            detail: format!("malformed URI {reference:?}: {err}"),
            tool,
        })?;
    if url.scheme() != "file" {
        return Err(ParseError::Shape {
            detail: format!("unsupported URI scheme in {reference:?}"),
            tool,
        });
    }
    Ok(url)
}

pub(super) fn percent_decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&current) = bytes.get(at) {
        let escaped = (current == b'%')
            .then(|| path.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = escaped {
            out.push(byte);
            at += 3;
        } else {
            out.push(current);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn file_url_path(url: &Url) -> Result<String, dx_path::UriError> {
    match url.host_str() {
        None | Some("") if url.query().is_none() && url.fragment().is_none() => {
            let path = percent_decoded(url.path());
            match path.strip_prefix('/') {
                Some(rest) if dx_path::drive_rooted(rest) => Ok(rest.to_owned()),
                _ => Ok(path),
            }
        }
        _ => dx_path::uri_to_path(url.as_str())
            .map(|path| path.to_string_lossy().replace(MAIN_SEPARATOR, "/")),
    }
}

fn resolve_file<'input>(
    tool: &'static str,
    files: &FileIndex<'input>,
    uri: &str,
    base_id: Option<&str>,
    bases: &alloc::collections::BTreeMap<String, ArtifactLocation>,
) -> Result<&'input str, ParseError> {
    let root = Url::parse("file:///").map_err(|err| ParseError::Shape {
        detail: format!("no root URL: {err}"),
        tool,
    })?;
    let base = match base_id {
        Some(id) => {
            let location = bases.get(id).ok_or_else(|| ParseError::Shape {
                detail: format!("unknown uriBaseId: {id}"),
                tool,
            })?;
            let text = location.uri.as_deref().unwrap_or_default();
            let base_text = if text.ends_with('/') {
                text.to_owned()
            } else {
                format!("{text}/")
            };
            parse_reference(tool, &root, &base_text)?
        }
        None => root,
    };
    let target = parse_reference(tool, &base, uri)?;
    let spelled = file_url_path(&target).map_err(|err| ParseError::Shape {
        detail: format!("unsupported file URI {uri:?}: {err}"),
        tool,
    })?;
    let normalized = normalize_path(&spelled);
    if base_id.is_none() && !uri.starts_with('/') && !uri.starts_with("file:") {
        let relative = normalized.trim_start_matches(MAIN_SEPARATOR);
        if let Some(hit) = files.exact(relative) {
            return Ok(hit);
        }
    }
    if let Some(hit) = files.matching(&normalized) {
        return Ok(hit);
    }
    Err(ParseError::UnknownFile {
        path: uri.to_owned(),
        tool,
    })
}

fn start_position(tool: &'static str, region: &Region) -> Result<TextPosition, ParseError> {
    let line = region.start_line.ok_or_else(|| ParseError::Shape {
        detail: "location without start line".to_owned(),
        tool,
    })?;
    let column = region.start_column.unwrap_or(1);
    if line < 1 || column < 1 {
        return Err(ParseError::Shape {
            detail: format!("bad start position {line}:{column}"),
            tool,
        });
    }
    Ok(TextPosition {
        line: line.unsigned_abs(),
        column: column.unsigned_abs(),
    })
}

fn end_position(
    tool: &'static str,
    region: &Region,
    start: TextPosition,
) -> Result<Option<TextPosition>, ParseError> {
    if region.end_line.is_none() && region.end_column.is_none() {
        return Ok(None);
    }
    let line = region
        .end_line
        .unwrap_or_else(|| i64::try_from(start.line).unwrap_or(i64::MAX));
    if let Some(column) = region.end_column
        && (line < 1 || column < 1)
    {
        return Err(ParseError::Shape {
            detail: format!("bad end position {line}:{column}"),
            tool,
        });
    }
    if line < 1 || line.unsigned_abs() < start.line {
        return Err(ParseError::Shape {
            detail: format!("end line {line} precedes start line {}", start.line),
            tool,
        });
    }
    Ok(Some(TextPosition {
        line: line.unsigned_abs(),
        column: region.end_column.map_or(LINE_END, i64::unsigned_abs),
    }))
}

fn column_encoding(
    tool: &'static str,
    kind: Option<&impl serde::Serialize>,
    absent: ColumnEncoding,
) -> Result<ColumnEncoding, ParseError> {
    let value = kind
        .map(serde_json::to_value)
        .transpose()
        .map_err(|err| ParseError::Shape {
            detail: err.to_string(),
            tool,
        })?;
    match value.as_ref().and_then(|value| value.as_str()) {
        None => Ok(absent),
        Some("utf16CodeUnits") => Ok(ColumnEncoding::Utf16),
        Some("unicodeCodePoints") => Ok(ColumnEncoding::Scalars),
        Some(other) => Err(ParseError::Shape {
            detail: format!("unknown columnKind: {other}"),
            tool,
        }),
    }
}

fn error_notifications(invocation: &Invocation) -> Vec<String> {
    let groups = [
        &invocation.tool_configuration_notifications,
        &invocation.tool_execution_notifications,
    ];
    groups
        .into_iter()
        .flatten()
        .flatten()
        .filter(|note: &&Notification| {
            note.level.as_ref().and_then(|value| value.as_str()) == Some("error")
        })
        .map(|note| note.message.text.clone().unwrap_or_default())
        .collect()
}

fn check_invocations(tool: &'static str, invocations: &[Invocation]) -> Result<(), ParseError> {
    for invocation in invocations {
        let errors = error_notifications(invocation);
        if invocation.execution_successful && errors.is_empty() {
            continue;
        }
        let mut detail = if invocation.execution_successful {
            "error notifications".to_owned()
        } else {
            "invocation was not successful".to_owned()
        };
        if let Some(ref message) = invocation.process_start_failure_message {
            detail.push_str(": ");
            detail.push_str(message);
        }
        if !errors.is_empty() {
            detail.push_str(": ");
            detail.push_str(&errors.join("; "));
        }
        return Err(ParseError::Incomplete { detail, tool });
    }
    Ok(())
}

/// Parses a SARIF log from a tool's stdout into findings.
pub fn parse_sarif(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    absent: ColumnEncoding,
) -> Result<Vec<FileFinding>, ParseError> {
    let log = read_sarif(tool, stdout)?;
    sarif_findings(tool, &log, code, files, absent)
}

pub(super) fn read_sarif(tool: &'static str, stdout: &[u8]) -> Result<Sarif, ParseError> {
    serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool,
    })
}

pub(super) fn suppressed<'input>(
    statuses: impl IntoIterator<Item = Option<&'input serde_json::Value>>,
) -> bool {
    let mut any = false;
    for status in statuses {
        any = true;
        if status.is_some_and(|status| status.as_str() != Some("accepted")) {
            return false;
        }
    }
    any
}

fn related_locations(
    tool: &'static str,
    result: &serde_sarif::sarif::Result,
    files: &FileIndex<'_>,
    bases: &alloc::collections::BTreeMap<String, ArtifactLocation>,
) -> Vec<Related> {
    let mut out = Vec::new();
    for location in result.related_locations.iter().flatten() {
        let message = location
            .message
            .as_ref()
            .and_then(|message| message.text.as_deref())
            .unwrap_or_default();
        let mut item = Related::new("related", message);
        item.location = location.physical_location.as_ref().and_then(|physical| {
            let artifact = physical.artifact_location.as_ref()?;
            let uri = artifact.uri.as_deref().filter(|uri| !uri.is_empty())?;
            let region = physical.region.as_ref()?;
            let start = start_position(tool, region).ok()?;
            let end = end_position(tool, region, start).ok()?;
            let file =
                resolve_file(tool, files, uri, artifact.uri_base_id.as_deref(), bases).ok()?;
            Some(RelatedLocation {
                file: file.to_owned(),
                start,
                end,
            })
        });
        if item.message.is_empty() && item.location.is_none() {
            continue;
        }
        out.push(item);
    }
    out.truncate(MAX_RELATED);
    out
}

pub(super) fn sarif_findings(
    tool: &'static str,
    log: &Sarif,
    code: Option<i32>,
    files: &[&str],
    absent: ColumnEncoding,
) -> Result<Vec<FileFinding>, ParseError> {
    let index = FileIndex::new(files);
    let mut findings = Vec::new();
    for run in &log.runs {
        check_invocations(tool, run.invocations.as_deref().unwrap_or_default())?;
        let encoding = column_encoding(tool, run.column_kind.as_ref(), absent)?;
        let base_ids = run.original_uri_base_ids.as_ref();
        let empty = alloc::collections::BTreeMap::new();
        let bases = base_ids.unwrap_or(&empty);
        for result in run.results.iter().flatten() {
            let text = result.message.text.as_deref().unwrap_or_default();
            if text.is_empty() {
                return Err(ParseError::Shape {
                    detail: "result with empty message".to_owned(),
                    tool,
                });
            }
            if suppressed(
                result
                    .suppressions
                    .iter()
                    .flatten()
                    .map(|suppression| suppression.status.as_ref()),
            ) {
                continue;
            }
            let severity = sarif_severity(result.level);
            let rule_id = result.rule_id.clone().unwrap_or_default();
            let locations = result.locations.as_deref().unwrap_or_default();
            if locations.is_empty() {
                return Err(ParseError::Shape {
                    detail: "result with no locations".to_owned(),
                    tool,
                });
            }
            let related = related_locations(tool, result, &index, bases);
            for location in locations {
                let physical =
                    location
                        .physical_location
                        .as_ref()
                        .ok_or_else(|| ParseError::Shape {
                            detail: "location without physicalLocation".to_owned(),
                            tool,
                        })?;
                let artifact = physical.artifact_location.as_ref();
                let uri = artifact
                    .and_then(|artifact| artifact.uri.as_deref())
                    .unwrap_or_default();
                if uri.is_empty() {
                    return Err(ParseError::Shape {
                        detail: "location without artifact uri".to_owned(),
                        tool,
                    });
                }
                let region = physical.region.as_ref().ok_or_else(|| ParseError::Shape {
                    detail: "location without region".to_owned(),
                    tool,
                })?;
                let start = start_position(tool, region)?;
                let end = end_position(tool, region, start)?;
                let checked = resolve_file(
                    tool,
                    &index,
                    uri,
                    artifact.and_then(|artifact| artifact.uri_base_id.as_deref()),
                    bases,
                )?;
                findings.push(FileFinding {
                    file: checked.to_owned(),
                    finding: Finding {
                        tool_id: tool.to_owned(),
                        rule_id: rule_id.clone(),
                        message: text.to_owned(),
                        severity,
                        start,
                        end,
                        suggestions: Vec::new(),
                        encoding,
                        related: related.clone(),
                    },
                });
            }
        }
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with no results", code_name(code)),
            tool,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOOL: &str = "sarif-test";

    const FINDING: &str = r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1}}}]}"#;

    fn log(results: &str) -> Vec<u8> {
        format!("{{\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"t\"}}}},\"results\":[{results}]}}]}}").into_bytes()
    }

    #[test]
    fn sarif_reports_point_and_range() {
        let stdout = log(
            r#"{"ruleId":"R1","level":"error","message":{"text":"boom"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:/s/a.java"},"region":{"startLine":2,"startColumn":8}}}]},{"ruleId":"R2","level":"warning","message":{"text":"warn"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":3,"startColumn":1,"endLine":3,"endColumn":5}}}]}"#,
        );
        let findings = parse_sarif(
            TOOL,
            &stdout,
            Some(1i32),
            &["/s/a.java"],
            ColumnEncoding::Utf16,
        )
        .expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].finding.rule_id, "R1");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert!(findings[0].finding.end.is_none());
        let end = findings[1].finding.end.expect("extent");
        assert_eq!((end.line, end.column), (3, 5));
        let clean_json = log("");
        let clean = parse_sarif(
            TOOL,
            &clean_json,
            Some(0i32),
            &["/s/a.java"],
            ColumnEncoding::Utf16,
        )
        .expect("clean");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_sarif(
                TOOL,
                &clean_json,
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
        assert!(
            parse_sarif(
                TOOL,
                b"not json",
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
    }

    fn suppressed_result(rule: &str, suppressions: &str) -> String {
        format!(
            r#"{{"ruleId":"{rule}","message":{{"text":"m"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"/s/a.java"}},"region":{{"startLine":1}}}}}}],"suppressions":{suppressions}}}"#
        )
    }

    #[test]
    fn sarif_skips_suppressed_results() {
        let files = ["/s/a.java"];
        let accepted = log(&suppressed_result("R", r#"[{"kind":"inSource"}]"#));
        let findings = parse_sarif(TOOL, &accepted, Some(0i32), &files, ColumnEncoding::Utf16)
            .expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");

        let nowhere = log(
            r#"{"ruleId":"R","message":{"text":"m"},"suppressions":[{"kind":"external","status":"accepted"}]}"#,
        );
        let nowhere_findings =
            parse_sarif(TOOL, &nowhere, Some(0i32), &files, ColumnEncoding::Utf16).expect("parsed");
        assert!(nowhere_findings.is_empty(), "{nowhere_findings:?}");

        for open in [
            r#"[{"kind":"inSource","status":"rejected"}]"#,
            r#"[{"kind":"inSource","status":"underReview"}]"#,
            "[]",
        ] {
            let kept = log(&suppressed_result("R", open));
            let kept_findings =
                parse_sarif(TOOL, &kept, Some(1i32), &files, ColumnEncoding::Utf16).expect(open);
            assert_eq!(kept_findings.len(), 1, "{open}");
        }

        let mixed = log(&format!(
            "{},{FINDING}",
            suppressed_result("S", r#"[{"kind":"inSource"}]"#)
        ));
        let mixed_findings =
            parse_sarif(TOOL, &mixed, Some(1i32), &files, ColumnEncoding::Utf16).expect("parsed");
        let rules: Vec<&str> = mixed_findings
            .iter()
            .map(|found| found.finding.rule_id.as_str())
            .collect();
        assert_eq!(rules, vec!["R"]);
    }

    #[test]
    fn file_index_resolves_exact_ambiguous_and_unique_suffix() {
        let files = ["/s/a/X.java", "/s/b/X.java", "/s/b/Y.java"];
        let index = FileIndex::new(&files);
        let host = |path: &str| path.replace('/', MAIN_SEPARATOR_STR);
        assert_eq!(index.matching(&host("/s/a/X.java")), Some("/s/a/X.java"));
        assert_eq!(index.matching(&host("X.java")), None);
        assert_eq!(index.matching(&host("b/Y.java")), Some("/s/b/Y.java"));
        assert_eq!(index.matching(&host("c/Z.java")), None);
    }

    #[test]
    fn sarif_resolves_many_files_and_results() {
        let names: Vec<String> = (0u32..2000u32)
            .map(|n| format!("/s/d{n}/F{n}.java"))
            .collect();
        let files: Vec<&str> = names.iter().map(String::as_str).collect();
        let results: Vec<String> = (0u32..2000u32)
            .map(|n| {
                let uri = if n % 2u32 == 0u32 {
                    format!("/s/d{n}/F{n}.java")
                } else {
                    format!("d{n}/F{n}.java")
                };
                format!(
                    r#"{{"ruleId":"R{n}","message":{{"text":"m"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"{uri}"}},"region":{{"startLine":1}}}}}}]}}"#
                )
            })
            .collect();
        let out = log(&results.join(","));
        let findings =
            parse_sarif(TOOL, &out, Some(1i32), &files, ColumnEncoding::Utf16).expect("parsed");
        assert_eq!(findings.len(), 2000);
        for (n, found) in findings.iter().enumerate() {
            assert_eq!(found.file, names[n]);
        }
    }

    fn with_invocation(invocation: &str, results: &str) -> Vec<u8> {
        format!("{{\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"t\"}}}},\"results\":[{results}],\"invocations\":[{invocation}]}}]}}").into_bytes()
    }

    #[test]
    fn a_failed_invocation_is_incomplete_analysis() {
        let files = ["/s/a.java"];
        let missing = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[],"invocations":[{"executionSuccessful":false,"toolConfigurationNotifications":[{"level":"error","message":{"text":"Classes needed for analysis were missing: [example.Dependency]"}}]}]}]}"#;
        let err = parse_sarif(TOOL, missing, Some(0i32), &files, ColumnEncoding::Utf16)
            .expect_err("incomplete");
        assert!(matches!(err, ParseError::Incomplete { .. }));
        assert!(err.to_string().contains("example.Dependency"), "{err}");

        let bare = with_invocation(r#"{"executionSuccessful":false}"#, "");
        assert!(
            parse_sarif(TOOL, &bare, Some(0i32), &files, ColumnEncoding::Utf16)
                .err()
                .is_some()
        );

        let mixed = with_invocation(r#"{"executionSuccessful":false}"#, FINDING);
        assert!(matches!(
            parse_sarif(TOOL, &mixed, Some(1i32), &files, ColumnEncoding::Utf16),
            Err(ParseError::Incomplete { .. })
        ));

        let execution = with_invocation(
            r#"{"executionSuccessful":true,"toolExecutionNotifications":[{"level":"error","message":{"text":"boom"}}]}"#,
            "",
        );
        let note_err = parse_sarif(TOOL, &execution, Some(0i32), &files, ColumnEncoding::Utf16)
            .expect_err("error note");
        assert!(note_err.to_string().contains("boom"), "{note_err}");

        let second = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"t"}},"results":[]},{"tool":{"driver":{"name":"t"}},"results":[],"invocations":[{"executionSuccessful":true},{"executionSuccessful":false}]}]}"#;
        assert!(
            parse_sarif(TOOL, second, Some(0i32), &files, ColumnEncoding::Utf16)
                .err()
                .is_some()
        );
    }

    #[test]
    fn a_successful_invocation_keeps_its_findings() {
        let files = ["/s/a.java"];
        let ok = with_invocation(
            r#"{"executionSuccessful":true,"toolExecutionNotifications":[{"level":"warning","message":{"text":"w"}},{"level":"note","message":{"text":"n"}}]}"#,
            "",
        );
        let actual =
            parse_sarif(TOOL, &ok, Some(0i32), &files, ColumnEncoding::Utf16).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        let found = with_invocation(r#"{"executionSuccessful":true}"#, FINDING);
        assert_eq!(
            parse_sarif(TOOL, &found, Some(1i32), &files, ColumnEncoding::Utf16)
                .expect("found")
                .len(),
            1
        );
    }

    #[test]
    fn a_windows_uri_resolves_to_the_native_file_name() {
        let sep = MAIN_SEPARATOR;
        let drive = format!("C:{sep}src{sep}a.cs");
        let rooted = format!("{sep}src{sep}a.cs");
        let relative = format!("src{sep}a.cs");
        assert!(drive_rooted("C:/src/a.cs"));
        assert!(drive_rooted("/C:/src/a.cs"));
        assert!(!drive_rooted("/src/a.cs"));
        assert_eq!(normalize_path("C:/src/a.cs"), drive);
        assert_eq!(normalize_path("/C:/src/a.cs"), drive);
        assert_eq!(normalize_path("/src/a.cs"), rooted);
        assert_eq!(suffix_for("C:/src/a.cs"), host_spelling("C:/src/a.cs"));
        assert_eq!(
            suffix_for("src/a.cs"),
            format!("{MAIN_SEPARATOR_STR}{relative}")
        );
        let stdout = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///C:/src/a.cs"},"region":{"startLine":3}}}]}"#,
        );
        let findings = parse_sarif(TOOL, &stdout, Some(1i32), &[&drive], ColumnEncoding::Utf16)
            .expect("drive uri");
        assert_eq!(findings[0].file, drive);
        let relative_uri = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/a.cs"},"region":{"startLine":3}}}]}"#,
        );
        let relative_findings = parse_sarif(
            TOOL,
            &relative_uri,
            Some(1i32),
            &[&drive],
            ColumnEncoding::Utf16,
        )
        .expect("relative uri");
        assert_eq!(relative_findings[0].file, drive);
        let based = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"k"}},"originalUriBaseIds":{"%SRCROOT%":{"uri":"file:///C:/src/"}},"results":[{"ruleId":"R","level":"error","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"../other/a.cs","uriBaseId":"%SRCROOT%"},"region":{"startLine":1}}}]}]}]}"#;
        let other = format!("C:{sep}other{sep}a.cs");
        let joined = parse_sarif(TOOL, based, Some(1i32), &[&other], ColumnEncoding::Utf16)
            .expect("drive base join");
        assert_eq!(joined[0].file, other);
    }

    #[test]
    fn a_percent_encoded_uri_resolves_to_the_native_file_name() {
        let sep = MAIN_SEPARATOR;
        let drive = format!("C:{sep}src{sep}my file.cs");
        let stdout = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///C:/src/my%20file.cs"},"region":{"startLine":3}}}]}"#,
        );
        let findings = parse_sarif(TOOL, &stdout, Some(1i32), &[&drive], ColumnEncoding::Utf16)
            .expect("encoded drive uri");
        assert_eq!(findings[0].file, drive);
        let relative = format!("/scratch{sep}src{sep}my file.cs");
        let relative_uri = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/my%20file.cs"},"region":{"startLine":3}}}]}"#,
        );
        let relative_found = parse_sarif(
            TOOL,
            &relative_uri,
            Some(1i32),
            &[&relative],
            ColumnEncoding::Utf16,
        )
        .expect("encoded relative uri");
        assert_eq!(relative_found[0].file, relative);
        let literal = format!("/scratch{sep}src{sep}my%20file.cs");
        let both = [literal.as_str(), relative.as_str()];
        let both_found = parse_sarif(
            TOOL,
            &relative_uri,
            Some(1i32),
            &both,
            ColumnEncoding::Utf16,
        )
        .expect("both spellings");
        assert_eq!(
            both_found[0].file, relative,
            "the encoded URI names the decoded file, not the literal-percent one"
        );
        let double = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///scratch/src/my%2520file.cs"},"region":{"startLine":3}}}]}"#,
        );
        let double_found = parse_sarif(TOOL, &double, Some(1i32), &both, ColumnEncoding::Utf16)
            .expect("double encoded");
        assert_eq!(double_found[0].file, literal);
        let single = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///scratch/src/my%20file.cs"},"region":{"startLine":3}}}]}"#,
        );
        let single_found = parse_sarif(TOOL, &single, Some(1i32), &both, ColumnEncoding::Utf16)
            .expect("single encoded");
        assert_eq!(single_found[0].file, relative);
        let only_literal = [literal.as_str()];
        assert!(
            parse_sarif(
                TOOL,
                &single,
                Some(1i32),
                &only_literal,
                ColumnEncoding::Utf16
            )
            .err()
            .is_some(),
            "a literal-percent file is not the decoded name"
        );
        let local = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file://localhost/scratch/src/my%20file.cs"},"region":{"startLine":3}}}]}"#,
        );
        let local_found =
            parse_sarif(TOOL, &local, Some(1i32), &both, ColumnEncoding::Utf16).expect("localhost");
        assert_eq!(local_found[0].file, relative);
        let foreign = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"https://x/a.cs"},"region":{"startLine":3}}}]}"#,
        );
        assert!(
            parse_sarif(TOOL, &foreign, Some(1i32), &both, ColumnEncoding::Utf16)
                .err()
                .is_some()
        );
        let ambiguous = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"my%20file.cs"},"region":{"startLine":3}}}]}"#,
        );
        let other = format!("/other{sep}src{sep}my file.cs");
        let checked = [relative.as_str(), other.as_str()];
        assert!(
            parse_sarif(
                TOOL,
                &ambiguous,
                Some(1i32),
                &checked,
                ColumnEncoding::Utf16
            )
            .err()
            .is_some(),
            "an ambiguous suffix names no one file"
        );
    }

    #[test]
    fn a_drive_relative_uri_names_no_other_file() {
        let sep = MAIN_SEPARATOR;
        assert!(!drive_rooted("a:b/c.cs"));
        assert!(!drive_rooted("C:notes/notes.md"));
        assert_eq!(
            suffix_for("a:b/c.cs"),
            format!("{MAIN_SEPARATOR_STR}a:b{sep}c.cs")
        );
        assert_eq!(
            suffix_for("C:notes"),
            format!("{MAIN_SEPARATOR_STR}C:notes")
        );
        let stdout = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"a:b/c.cs"},"region":{"startLine":3}}}]}"#,
        );
        let sibling = format!("/proj{sep}za:b{sep}c.cs");
        assert!(
            parse_sarif(
                TOOL,
                &stdout,
                Some(1i32),
                &[&sibling],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some(),
            "the colon belongs to the name, so za:b/c.cs is a different file"
        );
        let checked = format!("/proj{sep}a:b{sep}c.cs");
        let findings = parse_sarif(
            TOOL,
            &stdout,
            Some(1i32),
            &[&checked],
            ColumnEncoding::Utf16,
        )
        .expect("drive relative uri");
        assert_eq!(findings[0].file, checked);
        let notes = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"C:notes/notes.md"},"region":{"startLine":1}}}]}"#,
        );
        let notes_file = format!("/proj{sep}C:notes{sep}notes.md");
        let notes_found = parse_sarif(
            TOOL,
            &notes,
            Some(1i32),
            &[&notes_file],
            ColumnEncoding::Utf16,
        )
        .expect("drive relative");
        assert_eq!(notes_found[0].file, notes_file);
    }

    #[test]
    fn sarif_resolves_base_id_joins() {
        let stdout = br#"{"version":"2.1.0","runs":[{"originalUriBaseIds":{"%SRCROOT%":{"uri":"file:///home/u/"}},"tool":{"driver":{"name":"k"}},"results":[{"ruleId":"R","level":"error","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"../../tmp/x/Dirty.kt","uriBaseId":"%SRCROOT%"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#;
        let findings = parse_sarif(
            TOOL,
            stdout,
            Some(1i32),
            &["/tmp/x/Dirty.kt"],
            ColumnEncoding::Utf16,
        )
        .expect("base join");
        assert_eq!(findings[0].file, "/tmp/x/Dirty.kt");
        let unknown_base = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"k"}},"results":[{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.java","uriBaseId":"%MISSING%"},"region":{"startLine":1}}}]}]}]}"#;
        assert!(
            parse_sarif(
                TOOL,
                unknown_base,
                Some(1i32),
                &["/tmp/x/Dirty.kt"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn sarif_resolves_relative_and_level_defaults() {
        let stdout = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/a.java"},"region":{"startLine":1}}}]}"#,
        );
        let findings = parse_sarif(
            TOOL,
            &stdout,
            Some(1i32),
            &["/scratch/src/a.java"],
            ColumnEncoding::Utf16,
        )
        .expect("relative resolves");
        assert_eq!(findings[0].file, "/scratch/src/a.java");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            (
                findings[0].finding.start.line,
                findings[0].finding.start.column
            ),
            (1, 1)
        );
        let note = log(
            r#"{"ruleId":"R","level":"note","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":1}}}]}"#,
        );
        let note_found = parse_sarif(
            TOOL,
            &note,
            Some(1i32),
            &["/s/a.java"],
            ColumnEncoding::Utf16,
        )
        .expect("note");
        assert_eq!(note_found[0].finding.severity, ToolSeverity::Info);
        let bad_level = log(
            r#"{"ruleId":"R","level":"fatal","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":1}}}]}"#,
        );
        assert!(
            parse_sarif(
                TOOL,
                &bad_level,
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
        let unknown = log(
            r#"{"ruleId":"R","level":"warning","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/other.java"},"region":{"startLine":1,"startColumn":1}}}]}"#,
        );
        assert!(
            parse_sarif(
                TOOL,
                &unknown,
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn sarif_resolves_relative_and_level_defaults_part2() {
        let empty_msg = log(
            r#"{"ruleId":"R","level":"warning","message":{"text":""},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":1}}}]}"#,
        );
        assert!(
            parse_sarif(
                TOOL,
                &empty_msg,
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
        let no_loc = log(r#"{"ruleId":"R","message":{"text":"m"},"locations":[]}"#);
        assert!(
            parse_sarif(
                TOOL,
                &no_loc,
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
        let bad_line = log(
            r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":0,"startColumn":1}}}]}"#,
        );
        assert!(
            parse_sarif(
                TOOL,
                &bad_line,
                Some(1i32),
                &["/s/a.java"],
                ColumnEncoding::Utf16
            )
            .err()
            .is_some()
        );
        for region in [
            r#"{"startLine":3,"endLine":2}"#,
            r#"{"startLine":3,"endLine":0}"#,
            r#"{"startLine":3,"endLine":4,"endColumn":0}"#,
            r#"{"startLine":3,"endColumn":-1}"#,
        ] {
            let bad = log(&format!(
                r#"{{"ruleId":"R","message":{{"text":"m"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"/s/a.java"}},"region":{region}}}}}]}}"#
            ));
            assert!(
                parse_sarif(
                    TOOL,
                    &bad,
                    Some(1i32),
                    &["/s/a.java"],
                    ColumnEncoding::Utf16
                )
                .err()
                .is_some(),
                "{region}"
            );
        }
    }

    fn one_region(region: &str) -> Finding {
        let stdout = log(&format!(
            r#"{{"ruleId":"R","message":{{"text":"m"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"/s/a.java"}},"region":{region}}}}}]}}"#
        ));
        let mut found = parse_sarif(
            TOOL,
            &stdout,
            Some(1i32),
            &["/s/a.java"],
            ColumnEncoding::Utf16,
        )
        .expect("parsed");
        found.remove(0).finding
    }

    #[test]
    fn line_only_and_defaulted_ends_are_valid_regions() {
        const TEXT: &str = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let multiline = one_region(r#"{"startLine":3,"endLine":8}"#);
        assert_eq!(multiline.end.map(|end| end.line), Some(8));
        let placed = crate::place_finding(&multiline, "a.java", TEXT).expect("placed");
        assert_eq!((placed.start_byte, placed.end_byte), (Some(4), Some(15)));
        let same_line = one_region(r#"{"startLine":3,"startColumn":1,"endColumn":2}"#);
        assert_eq!(same_line.end, Some(TextPosition { line: 3, column: 2 }));
        let placed_line =
            crate::place_finding(&same_line, "a.java", "ab\ncd\nef\n").expect("placed");
        assert_eq!(
            (placed_line.start_byte, placed_line.end_byte),
            (Some(6), Some(7))
        );
        let explicit = one_region(r#"{"startLine":3,"startColumn":1,"endLine":4,"endColumn":2}"#);
        assert_eq!(explicit.end, Some(TextPosition { line: 4, column: 2 }));
        let crlf =
            crate::place_finding(&multiline, "a.java", &TEXT.replace('\n', "\r\n")).expect("crlf");
        assert_eq!((crlf.start_byte, crlf.end_byte), (Some(6), Some(22)));
        let last = one_region(r#"{"startLine":2,"endLine":3}"#);
        let last_placed =
            crate::place_finding(&last, "a.java", "a\nb\nc").expect("no final newline");
        assert_eq!(
            (last_placed.start_byte, last_placed.end_byte),
            (Some(2), Some(5))
        );
        assert!(
            crate::place_finding(&multiline, "a.java", "a\nb\nc\n")
                .err()
                .is_some()
        );
        let inverted = one_region(r#"{"startLine":3,"startColumn":5,"endColumn":2}"#);
        assert!(
            crate::place_finding(&inverted, "a.java", "ab\ncd\nefghij\n")
                .err()
                .is_some()
        );
    }

    #[test]
    fn column_kind_selects_the_encoding() {
        let result = r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":5}}}]}"#;
        let with = |kind: &str| {
            format!("{{\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"t\"}}}},{kind}\"results\":[{result}]}}]}}").into_bytes()
        };
        let encoding = |kind: &str, absent: ColumnEncoding| {
            let found = parse_sarif(TOOL, &with(kind), Some(1i32), &["/s/a.java"], absent);
            found.map(|found| found[0].finding.encoding)
        };
        for absent in [ColumnEncoding::Utf16, ColumnEncoding::Scalars] {
            assert_eq!(encoding("", absent), Ok(absent));
            assert_eq!(
                encoding("\"columnKind\":\"utf16CodeUnits\",", absent),
                Ok(ColumnEncoding::Utf16)
            );
            assert_eq!(
                encoding("\"columnKind\":\"unicodeCodePoints\",", absent),
                Ok(ColumnEncoding::Scalars)
            );
            assert!(
                encoding("\"columnKind\":\"bytes\",", absent)
                    .err()
                    .is_some()
            );
        }
    }

    #[test]
    fn sarif_columns_place_after_astral_characters() {
        let source = "a\u{1f600}b\n";
        let result = |kind: &str, column: u64| {
            format!("{{\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"t\"}}}},{kind}\"results\":[{{\"ruleId\":\"R\",\"message\":{{\"text\":\"m\"}},\"locations\":[{{\"physicalLocation\":{{\"artifactLocation\":{{\"uri\":\"/s/a.java\"}},\"region\":{{\"startLine\":1,\"startColumn\":{column}}}}}}}]}}]}}]}}").into_bytes()
        };
        let place = |kind: &str, column: u64, absent: ColumnEncoding| {
            let found = parse_sarif(
                TOOL,
                &result(kind, column),
                Some(1i32),
                &["/s/a.java"],
                absent,
            )
            .ok()?;
            let placed = crate::place_finding(&found[0].finding, "a.java", source).ok()?;
            placed.start_byte
        };
        let utf16 = "\"columnKind\":\"utf16CodeUnits\",";
        let scalars = "\"columnKind\":\"unicodeCodePoints\",";
        for absent in [ColumnEncoding::Utf16, ColumnEncoding::Scalars] {
            assert_eq!(place(utf16, 4, absent), Some(5));
            assert_eq!(place(scalars, 3, absent), Some(5));
        }
        assert_eq!(place("", 4, ColumnEncoding::Utf16), Some(5));
        assert_eq!(place("", 3, ColumnEncoding::Utf16), None);
        assert_eq!(place("", 3, ColumnEncoding::Scalars), Some(5));
        assert_eq!(place("", 4, ColumnEncoding::Scalars), Some(6));
    }

    #[test]
    fn sarif_related_locations_become_related_items() {
        let result = r#"{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":5}}}],"relatedLocations":[{"id":1,"message":{"text":"declared here"},"physicalLocation":{"artifactLocation":{"uri":"/s/b.java"},"region":{"startLine":3,"startColumn":2}}},{"message":{"text":"outside"},"physicalLocation":{"artifactLocation":{"uri":"/elsewhere/c.java"},"region":{"startLine":1,"startColumn":1}}},{"physicalLocation":{"artifactLocation":{"uri":"/s/b.java"}}}]}"#;
        let log = format!(
            "{{\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"t\"}}}},\"results\":[{result}]}}]}}"
        );
        let found = parse_sarif(
            TOOL,
            log.as_bytes(),
            Some(1i32),
            &["/s/a.java", "/s/b.java"],
            ColumnEncoding::Utf16,
        )
        .expect("parsed");
        assert_eq!(found.len(), 1);
        let related = &found[0].finding.related;
        assert_eq!(related.len(), 2);
        assert_eq!(related[0].role, "related");
        assert_eq!(related[0].message, "declared here");
        assert_eq!(
            related[0]
                .location
                .as_ref()
                .map(|line| (line.file.as_str(), line.start.line)),
            Some(("/s/b.java", 3))
        );
        assert_eq!(related[1].message, "outside");
        assert!(related[1].location.is_none());
    }
}
