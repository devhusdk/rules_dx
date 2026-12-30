use alloc::borrow::Cow;

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer};

use super::common::{
    FileFinding, ParseError, UnconfiguredPath, checked_source, code_name, external_source, finding,
    unconfigured_path,
};
use crate::{
    ColumnEncoding, Finding, FixApplicability, Related, RelatedLocation, Suggestion, TextPosition,
    ToolSeverity,
};

const MAX_RELATED: usize = 32;

const RULES_WITH_BREAKING_FIXES: [&str; 4] = [
    "clippy::allow_attributes",
    "clippy::assert_is_empty",
    "clippy::deref_by_slicing",
    "clippy::string_lit_as_bytes",
];

const LINKED_MESSAGE_TYPE: &str = "dx_linked_sources";

#[derive(Debug, Deserialize)]
struct LinkedSources {
    generated: Vec<String>,
    paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ClippyMessage {
    #[serde(default, deserialize_with = "readable_children")]
    children: Vec<Self>,
    code: Option<ClippyCode>,
    level: String,
    message: String,
    #[serde(default)]
    spans: Vec<ClippySpan>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Child {
    Read(Box<ClippyMessage>),
    Unread(IgnoredAny),
}

fn readable_children<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ClippyMessage>, D::Error> {
    Ok(Vec::<Child>::deserialize(deserializer)?
        .into_iter()
        .filter_map(|child| match child {
            Child::Read(message) => Some(*message),
            Child::Unread(_) => None,
        })
        .collect())
}

#[derive(Deserialize)]
struct MessageHeader<'a> {
    #[serde(borrow, default, rename = "$message_type")]
    message_type: Option<Cow<'a, str>>,
}

#[derive(Debug, Deserialize)]
struct ClippyCode {
    code: String,
}

#[derive(Debug, Deserialize)]
struct ClippySpan {
    byte_end: u64,
    byte_start: u64,
    column_end: u64,
    column_start: u64,
    file_name: String,
    is_primary: bool,
    #[serde(default)]
    label: Option<String>,
    line_end: u64,
    line_start: u64,
    suggested_replacement: Option<String>,
    suggestion_applicability: Option<String>,
    #[serde(default)]
    text: Vec<SpanLine>,
}

#[derive(Debug, Deserialize)]
struct SpanLine {
    text: String,
}

impl ClippySpan {
    fn end(&self) -> TextPosition {
        let line = self.text.last().map(|line| line.text.as_str());
        eof_aware(self.line_end, self.column_end, line)
    }

    fn start(&self) -> TextPosition {
        let line = self.text.first().map(|line| line.text.as_str());
        eof_aware(self.line_start, self.column_start, line)
    }
}

fn eof_aware(line: u64, column: u64, source_line: Option<&str>) -> TextPosition {
    let past_newline = source_line
        .map(|text| crate::column_width(text, ColumnEncoding::Scalars).saturating_add(2));
    if past_newline == Some(column) {
        return TextPosition {
            line: line.saturating_add(1),
            column: 1,
        };
    }
    TextPosition { line, column }
}

fn placed<'span, 'input>(
    files: &[&'input str],
    spans: &'span [ClippySpan],
) -> Option<(&'span ClippySpan, &'input str)> {
    let on = |primary: bool| {
        spans
            .iter()
            .filter(move |span| span.is_primary || !primary)
            .find_map(|span| checked_source(files, &span.file_name).map(|file| (span, file)))
    };
    on(true).or_else(|| on(false))
}

fn clippy_level(tool: &'static str, level: &str) -> Result<ToolSeverity, ParseError> {
    match level {
        "warning" => Ok(ToolSeverity::Warning),
        "error" => Ok(ToolSeverity::Error),
        _ => Err(ParseError::Shape {
            tool,
            detail: format!("unknown level: {level}"),
        }),
    }
}

#[inline]
pub fn parse_clippy(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_rust_diagnostics("clippy", stderr, code, files)
}

#[inline]
pub fn parse_rustc(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = parse_rust_diagnostics("rustc", stderr, code, files)?;
    findings.retain(|found| read_by_rustc(&found.finding.rule_id));
    Ok(findings)
}

fn read_by_rustc(rule_id: &str) -> bool {
    !rule_id.starts_with("clippy::") && rule_id != super::rust_unused_deps::RULE_ID
}

#[inline]
pub fn parse_unplaced(
    tool: &'static str,
    stderr: &[u8],
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let linked: Vec<LinkedSources> = messages(tool, stderr, LINKED_MESSAGE_TYPE)?;
    let mut found = Vec::new();
    for diagnostic in diagnostics(tool, stderr)? {
        let rule_id = diagnostic.code.map_or_else(String::new, |rule| rule.code);
        let skipped = if tool == "rustc" {
            !read_by_rustc(&rule_id)
        } else {
            rule_id == super::rust_unused_deps::RULE_ID
        };
        if skipped || placed(files, &diagnostic.spans).is_some() {
            continue;
        }
        let own = || {
            diagnostic
                .spans
                .iter()
                .filter(|span| !external_source(&span.file_name))
        };
        let (Some(span), Ok(severity)) = (
            own().find(|span| span.is_primary).or_else(|| own().next()),
            clippy_level(tool, &diagnostic.level),
        ) else {
            continue;
        };
        found.push(finding(
            tool,
            &shown_file(&linked, &span.file_name),
            rule_id,
            diagnostic.message,
            severity,
            span.start(),
            ColumnEncoding::Scalars,
        ));
    }
    Ok(found)
}

fn diagnostics(tool: &'static str, stderr: &[u8]) -> Result<Vec<ClippyMessage>, ParseError> {
    messages(tool, stderr, "diagnostic")
}

fn messages<T: DeserializeOwned>(
    tool: &'static str,
    stream: &[u8],
    message_type: &str,
) -> Result<Vec<T>, ParseError> {
    let stream_text = core::str::from_utf8(stream).map_err(|err| ParseError::Shape {
        tool,
        detail: err.to_string(),
    })?;
    let mut found = Vec::new();
    for line in stream_text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let header: MessageHeader<'_> =
            serde_json::from_str(line).map_err(|err| ParseError::Shape {
                tool,
                detail: format!("unparsable line: {err}"),
            })?;
        if header.message_type.as_deref() != Some(message_type) {
            continue;
        }
        found.push(serde_json::from_str(line).map_err(|err| ParseError::Shape {
            tool,
            detail: format!("malformed {message_type}: {err}"),
        })?);
    }
    Ok(found)
}

fn shown_file(linked: &[LinkedSources], path: &str) -> String {
    let (file, generated) = match unconfigured_path(path) {
        UnconfiguredPath::BelowBin(below) => {
            let checked_in = linked.iter().any(|sources| sources.paths.contains(&below));
            (below, !checked_in)
        }
        UnconfiguredPath::Source(source) => {
            let generated = linked
                .iter()
                .any(|sources| sources.generated.contains(&source));
            (source, generated)
        }
    };
    if generated {
        format!("generated file {file}")
    } else {
        file
    }
}

fn parse_rust_diagnostics(
    tool: &'static str,
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for diagnostic in diagnostics(tool, stderr)? {
        let Some((span, checked)) = placed(files, &diagnostic.spans) else {
            skipped.push(diagnostic.message);
            continue;
        };
        let mut suggestions = Vec::new();
        collect_suggestions(
            tool,
            &diagnostic.children,
            checked,
            &mut 0,
            &mut suggestions,
        )?;
        let rule_id = diagnostic.code.map_or_else(String::new, |rule| rule.code);
        if RULES_WITH_BREAKING_FIXES.contains(&rule_id.as_str()) {
            for suggestion in &mut suggestions {
                suggestion.applicability = FixApplicability::Unsafe;
            }
        }
        let related = collect_related(&diagnostic.spans, &diagnostic.children, files);
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: tool.to_owned(),
                rule_id,
                message: diagnostic.message,
                severity: clippy_level(tool, &diagnostic.level)?,
                start: span.start(),
                end: Some(span.end()),
                suggestions,
                encoding: ColumnEncoding::Scalars,
                related,
            },
        });
    }
    if findings.is_empty() && code != Some(0i32) {
        let detail = skipped.first().map_or_else(
            || format!("exit {} with no diagnostics", code_name(code)),
            |message| {
                format!(
                    "exit {} with no placed diagnostics: {message}",
                    code_name(code)
                )
            },
        );
        return Err(ParseError::Shape { tool, detail });
    }
    Ok(findings)
}

fn related_location(span: &ClippySpan, files: &[&str]) -> RelatedLocation {
    RelatedLocation {
        file: checked_source(files, &span.file_name)
            .unwrap_or(&span.file_name)
            .to_owned(),
        start: span.start(),
        end: Some(span.end()),
    }
}

fn collect_related(
    spans: &[ClippySpan],
    children: &[ClippyMessage],
    files: &[&str],
) -> Vec<Related> {
    let mut out = Vec::new();
    push_labels(spans, files, &mut out);
    push_children(children, files, &mut out);
    out.truncate(MAX_RELATED);
    out
}

fn push_labels(spans: &[ClippySpan], files: &[&str], out: &mut Vec<Related>) {
    for span in spans {
        let Some(label) = span.label.as_deref().filter(|label| !label.is_empty()) else {
            continue;
        };
        let mut item = Related::new("label", label);
        item.location = Some(related_location(span, files));
        out.push(item);
    }
}

fn push_children(children: &[ClippyMessage], files: &[&str], out: &mut Vec<Related>) {
    for child in children {
        if child.level == "note" || child.level == "help" {
            let span = child
                .spans
                .iter()
                .find(|span| span.is_primary)
                .or_else(|| child.spans.first());
            let mut item = Related::new(&child.level, &child.message);
            item.location = span.map(|at| related_location(at, files));
            if let Some(span) = span {
                item.replacement.clone_from(&span.suggested_replacement);
                if span.suggested_replacement.is_some() {
                    item.applicability = span.suggestion_applicability.clone().unwrap_or_default();
                }
            }
            if !item.message.is_empty() {
                out.push(item);
            }
        }
        push_children(&child.children, files, out);
    }
}

fn fix_applicability(rustc: &str) -> Option<FixApplicability> {
    match rustc {
        "MachineApplicable" => Some(FixApplicability::Safe),
        "MaybeIncorrect" => Some(FixApplicability::Unsafe),
        _ => None,
    }
}

fn collect_suggestions(
    tool: &'static str,
    messages: &[ClippyMessage],
    file: &str,
    groups: &mut u64,
    out: &mut Vec<Suggestion>,
) -> Result<(), ParseError> {
    for message in messages {
        let replacements = message
            .spans
            .iter()
            .filter(|span| span.suggested_replacement.is_some());
        let mut group = Vec::new();
        let mut whole = true;
        for span in replacements {
            if let (Some(replacement), Some(applicability)) = (
                span.suggested_replacement.as_ref(),
                span.suggestion_applicability
                    .as_deref()
                    .and_then(fix_applicability),
            ) && checked_source(&[file], &span.file_name).is_some()
            {
                if span.byte_start > span.byte_end {
                    return Err(ParseError::Shape {
                        tool,
                        detail: format!("inverted suggestion span in {}", message.message),
                    });
                }
                group.push(Suggestion {
                    start: span.byte_start,
                    end: span.byte_end,
                    group: *groups,
                    replacement: replacement.as_bytes().to_vec(),
                    applicability,
                });
            } else {
                whole = false;
            }
        }
        if whole && !group.is_empty() {
            out.append(&mut group);
            *groups += 1;
        }
        collect_suggestions(tool, &message.children, file, groups, out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIPPY_LINT: &str = r#"{"$message_type":"diagnostic","message":"length comparison to zero","code":{"code":"clippy::len_zero","explanation":null},"level":"warning","spans":[{"file_name":"/s/len.rs","byte_start":19,"byte_end":33,"line_start":2,"line_end":2,"column_start":8,"column_end":22,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"using `is_empty` is clearer and more explicit","code":null,"level":"help","spans":[{"file_name":"/s/len.rs","byte_start":19,"byte_end":33,"line_start":2,"line_end":2,"column_start":8,"column_end":22,"is_primary":true,"text":[],"label":null,"suggested_replacement":"\"x\".is_empty()","suggestion_applicability":"MachineApplicable","expansion":null}],"children":[],"rendered":null}],"rendered":null}
{"$message_type":"diagnostic","message":"1 warning emitted","code":null,"level":"warning","spans":[],"children":[],"rendered":null}"#;

    const CLIPPY_BROKEN: &str = r#"{"$message_type":"diagnostic","message":"this file contains an unclosed delimiter","code":null,"level":"error","spans":[{"file_name":"/s/broken.rs","byte_start":11,"byte_end":11,"line_start":1,"line_end":1,"column_start":12,"column_end":12,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}
{"$message_type":"diagnostic","message":"aborting due to 1 previous error","code":null,"level":"error","spans":[],"children":[],"rendered":null}"#;

    const RUSTC_TYPE_ERROR: &str = r#"{"$message_type":"diagnostic","message":"mismatched types","code":{"code":"E0308","explanation":null},"level":"error","spans":[{"file_name":"/s/type.rs","byte_start":27,"byte_end":32,"line_start":2,"line_end":2,"column_start":9,"column_end":14,"is_primary":true,"text":[],"label":"expected `i32`, found `&str`","suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}
{"$message_type":"diagnostic","message":"aborting due to 1 previous error","code":null,"level":"error","spans":[],"children":[],"rendered":null}"#;

    const CLIPPY_CONTEXT: &str = r#"{"$message_type":"diagnostic","message":"mismatched types","code":{"code":"E0308","explanation":null},"level":"error","spans":[{"file_name":"/s/a.rs","byte_start":27,"byte_end":32,"line_start":2,"line_end":2,"column_start":9,"column_end":14,"is_primary":true,"text":[],"label":"expected `i32`, found `&str`","suggested_replacement":null,"suggestion_applicability":null,"expansion":null},{"file_name":"/s/b.rs","byte_start":3,"byte_end":6,"line_start":1,"line_end":1,"column_start":4,"column_end":7,"is_primary":false,"text":[],"label":"expected due to this","suggested_replacement":null,"suggestion_applicability":null,"expansion":null},{"file_name":"/s/b.rs","byte_start":9,"byte_end":10,"line_start":1,"line_end":1,"column_start":10,"column_end":11,"is_primary":false,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"required by a bound in `take`","code":null,"level":"note","spans":[{"file_name":"/rustc/abc/library/core/src/x.rs","byte_start":1,"byte_end":2,"line_start":5,"line_end":5,"column_start":1,"column_end":2,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null},{"message":"try converting","code":null,"level":"help","spans":[{"file_name":"/s/a.rs","byte_start":27,"byte_end":32,"line_start":2,"line_end":2,"column_start":9,"column_end":14,"is_primary":true,"text":[],"label":null,"suggested_replacement":"1","suggestion_applicability":"MaybeIncorrect","expansion":null}],"children":[],"rendered":null},{"message":"plain note","code":null,"level":"note","spans":[],"children":[],"rendered":null},{"broken":true}],"rendered":null}"#;

    fn diagnostic(message: &str, level: &str, spans: &str, children: &str) -> String {
        format!(
            r#"{{"$message_type": "diagnostic", "message": {message}, "code": null, "level": "{level}", "spans": [{spans}], "children": [{children}], "rendered": null}}"#
        )
    }

    fn span(file: &str, line: u64, column: u64, primary: bool) -> String {
        format!(
            concat!(
                r#"{{"file_name": "{file}", "byte_start": 0, "byte_end": 1, "#,
                r#""line_start": {line}, "line_end": {line}, "#,
                r#""column_start": {column}, "column_end": {column}, "#,
                r#""is_primary": {primary}, "text": [], "label": null, "#,
                r#""suggested_replacement": null, "suggestion_applicability": null, "expansion": null}}"#
            ),
            file = file,
            line = line,
            column = column,
            primary = primary
        )
    }

    #[test]
    fn clippy_parses_output_beyond_eight_mebibytes() {
        let lint = CLIPPY_LINT.lines().next().expect("lint line");
        let copies = 8 * 1024 * 1024 / lint.len() + 2;
        let big = vec![lint; copies].join("\n");
        assert!(big.len() > 8 * 1024 * 1024);
        let findings = parse_clippy(big.as_bytes(), Some(0i32), &["/s/len.rs"]).expect("parsed");
        assert!(!findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn clippy_places_backslash_paths_on_the_checked_file() {
        let lint = CLIPPY_LINT.replace("/s/len.rs", r"src\\len.rs");
        let findings = parse_clippy(lint.as_bytes(), Some(0i32), &["src/len.rs"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "src/len.rs");
        assert_eq!(findings[0].finding.suggestions.len(), 1);
        let native = parse_clippy(lint.as_bytes(), Some(0i32), &[r"src\len.rs"]).expect("parsed");
        assert_eq!(native[0].file, r"src\len.rs");
        assert_eq!(native[0].finding.suggestions.len(), 1);
    }

    #[test]
    fn clippy_places_diagnostics_and_harvests_suggestions() {
        let findings =
            parse_clippy(CLIPPY_LINT.as_bytes(), Some(0i32), &["/s/len.rs"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "clippy::len_zero");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition { line: 2, column: 8 },
                Some(TextPosition {
                    line: 2,
                    column: 22
                })
            )
        );
        assert_eq!(
            findings[0].finding.suggestions,
            vec![Suggestion {
                start: 19,
                end: 33,
                group: 0,
                replacement: b"\"x\".is_empty()".to_vec(),
                applicability: FixApplicability::Safe,
            }]
        );

        let broken =
            parse_clippy(CLIPPY_BROKEN.as_bytes(), Some(1i32), &["/s/broken.rs"]).expect("parsed");
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].finding.rule_id, "");
        assert_eq!(broken[0].finding.severity, ToolSeverity::Error);

        let actual = parse_clippy(b"", Some(0i32), &["/s/clean.rs"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let err = parse_clippy(
            CLIPPY_LINT.lines().nth(1).expect("summary").as_bytes(),
            Some(1i32),
            &["/s/len.rs"],
        )
        .expect_err("unplaced failure");
        assert!(err.to_string().contains("1 warning emitted"));
    }

    #[test]
    fn rustc_parses_the_shared_diagnostic_grammar_as_typecheck() {
        let findings =
            parse_rustc(RUSTC_TYPE_ERROR.as_bytes(), Some(1i32), &["/s/type.rs"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/type.rs");
        assert_eq!(findings[0].finding.tool_id, "rustc");
        assert_eq!(findings[0].finding.rule_id, "E0308");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition { line: 2, column: 9 },
                Some(TextPosition {
                    line: 2,
                    column: 14
                })
            )
        );
        let actual = parse_rustc(b"", Some(0i32), &["/s/clean.rs"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let err = parse_rustc(
            RUSTC_TYPE_ERROR.lines().nth(1).expect("summary").as_bytes(),
            Some(1i32),
            &["/s/type.rs"],
        )
        .expect_err("unplaced failure");
        assert!(err.to_string().contains("rustc"));
        assert!(err.to_string().contains("aborting due to"));
    }

    #[test]
    fn rustc_keeps_only_rustc_findings_of_clippy_output() {
        let unused = r#"{"$message_type":"diagnostic","message":"extern crate `x` is unused in crate `y`","code":{"code":"unused_crate_dependencies","explanation":null},"level":"warning","spans":[{"file_name":"/s/type.rs","byte_start":0,"byte_end":0,"line_start":1,"line_end":1,"column_start":1,"column_end":1,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}"#;
        let output = [CLIPPY_LINT, unused, RUSTC_TYPE_ERROR].join("\n");
        let findings = parse_rustc(output.as_bytes(), Some(0i32), &["/s/len.rs", "/s/type.rs"])
            .expect("parsed");
        let rules: Vec<&str> = findings
            .iter()
            .map(|found| found.finding.rule_id.as_str())
            .collect();
        assert_eq!(rules, ["E0308"]);
        let lint = parse_clippy(output.as_bytes(), Some(0i32), &["/s/len.rs", "/s/type.rs"])
            .expect("parsed");
        assert_eq!(lint.len(), 3);
    }

    #[test]
    fn clippy_maps_end_of_file_after_the_final_newline_to_the_next_line() {
        let eof = concat!(
            r#"{"$message_type": "diagnostic", "message": "missing documentation for the crate", "code": null, "level": "warning", "spans": [{"file_name": "/s/x.rs", "#,
            r#""byte_start": 7, "byte_end": 7, "line_start": 1, "line_end": 1, "column_start": 8, "column_end": 8, "is_primary": true, "#,
            r#""text": [{"text": "// abc", "highlight_start": 8, "highlight_end": 8}], "label": null, "#,
            r#""suggested_replacement": null, "suggestion_applicability": null, "expansion": null}], "children": [], "rendered": null}"#
        );
        let findings = parse_clippy(eof.as_bytes(), Some(1i32), &["/s/x.rs"]).expect("parsed");
        let at = TextPosition { line: 2, column: 1 };
        assert_eq!(findings[0].finding.start, at);
        assert_eq!(findings[0].finding.end, Some(at));
    }

    #[test]
    fn clippy_rejects_bytes_lines_and_unplaced_diagnostics() {
        assert!(
            parse_clippy(b"\xff", Some(1i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
        let actual = parse_clippy(b"  \n", Some(0i32), &["/s/x.rs"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_clippy(b"hello\n", Some(0i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
        let artifact = "{\"$message_type\": \"artifact\", \"x\": 1}\n";
        let artifact_actual =
            parse_clippy(artifact.as_bytes(), Some(0i32), &["/s/x.rs"]).expect("parsed");
        assert!(artifact_actual.is_empty(), "{artifact_actual:?}");
        let bare = "{\"$message_type\": \"diagnostic\"}\n";
        assert!(
            parse_clippy(bare.as_bytes(), Some(0i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
        let outside = diagnostic(
            "\"elsewhere\"",
            "warning",
            &span("/other.rs", 1, 1, true),
            "",
        );
        let outside_actual =
            parse_clippy(outside.as_bytes(), Some(0i32), &["/s/x.rs"]).expect("parsed");
        assert!(outside_actual.is_empty(), "{outside_actual:?}");
        let err = parse_clippy(outside.as_bytes(), Some(1i32), &["/s/x.rs"])
            .expect_err("unplaced failure");
        assert!(err.to_string().contains("elsewhere"));
        let config = diagnostic(
            "\"`dx_process::startup_argv_with` does not refer to a reachable function\"",
            "warning",
            &span("/s/clippy.toml", 10, 3, true),
            "",
        );
        let lint = diagnostic("\"lint\"", "warning", &span("/s/x.rs", 1, 1, true), "");
        let mixed = format!("{config}\n{lint}");
        let findings = parse_clippy(mixed.as_bytes(), Some(1i32), &["/s/x.rs"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/x.rs");
        let noted = diagnostic("\"noted\"", "note", &span("/s/x.rs", 1, 1, true), "");
        assert!(
            parse_clippy(noted.as_bytes(), Some(0i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
        let empty_err = parse_clippy(b"", Some(1i32), &["/s/x.rs"]).expect_err("empty failure");
        assert!(empty_err.to_string().contains('1'));
    }

    #[test]
    fn clippy_marks_fixes_that_break_the_build_unsafe() {
        for (rule, applicability) in [
            ("clippy::len_zero", FixApplicability::Safe),
            ("clippy::allow_attributes", FixApplicability::Unsafe),
            ("clippy::assert_is_empty", FixApplicability::Unsafe),
            ("clippy::deref_by_slicing", FixApplicability::Unsafe),
            ("clippy::string_lit_as_bytes", FixApplicability::Unsafe),
        ] {
            let line = CLIPPY_LINT.replace("clippy::len_zero", rule);
            let findings =
                parse_clippy(line.as_bytes(), Some(0i32), &["/s/len.rs"]).expect("parsed");
            let found: Vec<FixApplicability> = findings
                .iter()
                .flat_map(|found| &found.finding.suggestions)
                .map(|suggestion| suggestion.applicability)
                .collect();
            assert_eq!(found, [applicability], "{rule}");
        }
    }

    #[test]
    fn clippy_marks_maybe_incorrect_suggestions_unsafe() {
        let maybe = concat!(
            r#"{"message": "maybe", "code": null, "level": "help", "spans": ["#,
            r#"{"file_name": "/s/x.rs", "byte_start": 0, "byte_end": 1, "#,
            r#""line_start": 1, "line_end": 1, "column_start": 1, "column_end": 2, "#,
            r#""is_primary": true, "text": [], "label": null, "#,
            r#""suggested_replacement": "y", "suggestion_applicability": "MaybeIncorrect", "#,
            r#""expansion": null}], "children": [], "rendered": null}"#
        )
        .to_owned();
        let plain = concat!(
            r#"{"message": "plain", "code": null, "level": "help", "spans": ["#,
            r#"{"file_name": "/s/x.rs", "byte_start": 0, "byte_end": 1, "#,
            r#""line_start": 1, "line_end": 1, "column_start": 1, "column_end": 2, "#,
            r#""is_primary": true, "text": [], "label": null, "#,
            r#""suggested_replacement": null, "suggestion_applicability": null, "#,
            r#""expansion": null}], "children": [], "rendered": null}"#
        )
        .to_owned();
        let secondary = span("/s/x.rs", 2, 3, false);
        let line = diagnostic(
            "\"lint\"",
            "warning",
            &secondary,
            &format!("{maybe}, {plain}"),
        );
        let findings = parse_clippy(line.as_bytes(), Some(0i32), &["/s/x.rs"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(
            (findings[0].finding.start, findings[0].finding.end),
            (
                TextPosition { line: 2, column: 3 },
                Some(TextPosition { line: 2, column: 3 })
            )
        );
        assert_eq!(
            findings[0].finding.suggestions,
            vec![Suggestion {
                start: 0,
                end: 1,
                group: 0,
                replacement: b"y".to_vec(),
                applicability: FixApplicability::Unsafe,
            }]
        );
        let inverted = concat!(
            r#"{"message": "fix", "code": null, "level": "help", "spans": ["#,
            r#"{"file_name": "/s/x.rs", "byte_start": 5, "byte_end": 2, "#,
            r#""line_start": 1, "line_end": 1, "column_start": 1, "column_end": 2, "#,
            r#""is_primary": true, "text": [], "label": null, "#,
            r#""suggested_replacement": "y", "suggestion_applicability": "MachineApplicable", "#,
            r#""expansion": null}], "children": [], "rendered": null}"#
        )
        .to_owned();
        let bad = diagnostic(
            "\"lint\"",
            "warning",
            &span("/s/x.rs", 1, 1, true),
            &inverted,
        );
        assert!(
            parse_clippy(bad.as_bytes(), Some(0i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn rust_keeps_labels_notes_help_and_related_locations() {
        let findings = parse_rustc(
            CLIPPY_CONTEXT.as_bytes(),
            Some(1i32),
            &["/s/a.rs", "/s/b.rs"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        let finding = &findings[0].finding;
        assert_eq!(finding.message, "mismatched types");
        assert_eq!(finding.suggestions.len(), 1);
        assert_eq!(
            finding.suggestions[0].applicability,
            FixApplicability::Unsafe
        );
        let roles: Vec<(&str, &str)> = finding
            .related
            .iter()
            .map(|item| (item.role.as_str(), item.message.as_str()))
            .collect();
        assert_eq!(
            roles,
            vec![
                ("label", "expected `i32`, found `&str`"),
                ("label", "expected due to this"),
                ("note", "required by a bound in `take`"),
                ("help", "try converting"),
                ("note", "plain note"),
            ]
        );
        assert_eq!(
            finding.related[0].location.as_ref().expect("a").file,
            "/s/a.rs"
        );
        assert_eq!(
            finding.related[1].location.as_ref().expect("b").file,
            "/s/b.rs"
        );
        assert_eq!(finding.related[3].replacement.as_deref(), Some("1"));
        assert_eq!(finding.related[3].applicability, "MaybeIncorrect");
        assert!(finding.related[4].location.is_none());
        assert_eq!(finding.related[2].replacement, None);
    }

    #[test]
    fn rust_without_context_has_no_related_items() {
        let findings =
            parse_clippy(CLIPPY_BROKEN.as_bytes(), Some(1i32), &["/s/broken.rs"]).expect("parsed");
        let actual = &findings[0].finding.related;
        assert!(actual.is_empty(), "{actual:?}");
    }
}
