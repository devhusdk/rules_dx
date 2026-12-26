use alloc::collections::{BTreeMap, BTreeSet};

use super::{ReportError, finding_identity};
use dx_fingerprint::finding::finding_fingerprint;
use dx_output::{DiagnosticEvent, Severity, Snapshot, sort_diagnostics};
use dx_sarif::{
    ArtifactChange, ArtifactContent, ArtifactLocation, Fix, Invocation, Location, Message,
    Notification, PhysicalLocation, Region, Replacement, ReportingDescriptor, ResultLevel, Run,
    Sarif, SarifResult, Tool, ToolComponent,
};
use line_index::{LineIndex, TextSize, WideEncoding};

#[derive(Debug)]
pub struct TextLines<'text> {
    index: Option<LineIndex>,
    text: &'text str,
}

impl<'text> TextLines<'text> {
    #[must_use]
    #[inline]
    pub fn new(text: &'text str) -> Self {
        let index = (text.len() < u32::MAX as usize).then(|| LineIndex::new(text));
        Self { index, text }
    }

    #[inline]
    pub fn line_col(&self, path: &str, offset: u64) -> Result<(u64, u64), ReportError> {
        let text = self.text;
        let bad = || ReportError::BadOffset {
            path: path.to_owned(),
            offset,
        };
        if offset > text.len() as u64 {
            return Err(bad());
        }
        let Ok(offset_usize) = usize::try_from(offset) else {
            return Err(bad());
        };
        if !text.is_char_boundary(offset_usize) {
            return Err(bad());
        }
        let Some(index) = &self.index else {
            let prefix = text.get(..offset_usize).unwrap_or_default();
            let line = prefix.matches('\n').count() as u64 + 1;
            let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() as u64 + 1;
            return Ok((line, column));
        };
        let Ok(offset_u32) = u32::try_from(offset) else {
            return Err(bad());
        };
        let size = TextSize::from(offset_u32);
        let line_col = index.try_line_col(size).ok_or_else(bad)?;
        let wide = index
            .to_wide(WideEncoding::Utf32, line_col)
            .ok_or_else(bad)?;
        Ok((u64::from(wide.line) + 1, u64::from(wide.col) + 1))
    }
}

#[derive(Debug)]
pub struct SnapshotLines<'snap> {
    lines: BTreeMap<(Snapshot, &'snap str), TextLines<'snap>>,
    snapshots: &'snap BTreeMap<(Snapshot, String), String>,
}

impl<'snap> SnapshotLines<'snap> {
    #[must_use]
    #[inline]
    pub const fn new(snapshots: &'snap BTreeMap<(Snapshot, String), String>) -> Self {
        Self {
            lines: BTreeMap::new(),
            snapshots,
        }
    }

    #[inline]
    pub fn get(&mut self, snapshot: Snapshot, path: &str) -> Option<&TextLines<'snap>> {
        let snapshots = self.snapshots;
        let ((_, held), text) = snapshots.get_key_value(&(snapshot, path.to_owned()))?;
        Some(
            self.lines
                .entry((snapshot, held.as_str()))
                .or_insert_with(|| TextLines::new(text)),
        )
    }
}

const fn check_shape(finding: &DiagnosticEvent) -> Result<(), ReportError> {
    if finding.tool.is_empty() {
        return Err(ReportError::InvalidFinding {
            detail: "empty tool",
        });
    }
    if finding.message.is_empty() {
        return Err(ReportError::InvalidFinding {
            detail: "empty message",
        });
    }
    if finding.path.is_none() && finding.range.is_some() {
        return Err(ReportError::RangeWithoutPath);
    }
    if let Some((start, end)) = finding.range
        && start > end
    {
        return Err(ReportError::InvertedRange);
    }
    Ok(())
}

const fn sarif_level(severity: Severity) -> ResultLevel {
    match severity {
        Severity::Error => ResultLevel::Error,
        Severity::Warning => ResultLevel::Warning,
        Severity::Info => ResultLevel::Note,
    }
}

fn artifact(path: &str) -> ArtifactLocation {
    ArtifactLocation {
        uri: Some(path.to_owned()),
        uri_base_id: None,
    }
}

fn message(text: &str) -> Message {
    Message {
        text: Some(text.to_owned()),
    }
}

fn location(
    finding: &DiagnosticEvent,
    lines: &mut SnapshotLines<'_>,
) -> Result<Option<Location>, ReportError> {
    locate(
        finding.path.as_ref(),
        finding.range,
        finding.snapshot,
        lines,
    )
}

fn locate(
    path: Option<&String>,
    range: Option<(u64, u64)>,
    snapshot: Snapshot,
    lines: &mut SnapshotLines<'_>,
) -> Result<Option<Location>, ReportError> {
    let Some(path) = path else {
        if range.is_some() {
            return Err(ReportError::RangeWithoutPath);
        }
        return Ok(None);
    };
    let region = if let Some((start, end)) = range {
        if start > end {
            return Err(ReportError::InvertedRange);
        }
        let text = lines
            .get(snapshot, path)
            .ok_or_else(|| ReportError::MissingSnapshot { path: path.clone() })?;
        let (start_line, start_column) = text.line_col(path, start)?;
        let (end_line, end_column) = text.line_col(path, end)?;
        Some(Region {
            end_column: Some(end_column.cast_signed()),
            end_line: Some(end_line.cast_signed()),
            start_column: Some(start_column.cast_signed()),
            start_line: Some(start_line.cast_signed()),
        })
    } else {
        None
    };
    Ok(Some(Location {
        physical_location: Some(PhysicalLocation {
            artifact_location: Some(artifact(path)),
            region,
        }),
        ..Location::default()
    }))
}

fn related_locations(
    finding: &DiagnosticEvent,
    lines: &mut SnapshotLines<'_>,
) -> Result<Vec<Location>, ReportError> {
    let mut out = Vec::with_capacity(finding.related.len());
    for (index, item) in finding.related.iter().enumerate() {
        let mut location = locate(item.path.as_ref(), item.range, finding.snapshot, lines)
            .or_else(|_| locate(item.path.as_ref(), None, finding.snapshot, lines))?
            .unwrap_or_default();
        location.id = Some(i64::try_from(index).unwrap_or(i64::MAX));
        location.message = Some(if item.role.is_empty() {
            message(&item.message)
        } else {
            message(&format!("{}: {}", item.role, item.message))
        });
        out.push(location);
    }
    Ok(out)
}

fn machine_fix(finding: &DiagnosticEvent, lines: &mut SnapshotLines<'_>) -> Option<Fix> {
    let mut by_path: BTreeMap<&str, Vec<(u64, u64, &str)>> = BTreeMap::new();
    for item in &finding.related {
        let Some(replacement) = item.replacement.as_deref() else {
            continue;
        };
        if item.applicability.as_deref() != Some("MachineApplicable") {
            continue;
        }
        let (Some(path), Some((start, end))) = (item.path.as_deref(), item.range) else {
            return None;
        };
        by_path
            .entry(path)
            .or_default()
            .push((start, end, replacement));
    }
    if by_path.is_empty() {
        return None;
    }
    let mut changes = Vec::with_capacity(by_path.len());
    for (path, mut edits) in by_path {
        edits.sort_unstable();
        if edits
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if right.1 < left.1 || right.0 == left.0))
        {
            return None;
        }
        let mut replacements = Vec::with_capacity(edits.len());
        for (start, end, text) in edits {
            let location = locate(
                Some(&path.to_owned()),
                Some((start, end)),
                finding.snapshot,
                lines,
            )
            .ok()??;
            let region = location.physical_location?.region?;
            replacements.push(Replacement {
                deleted_region: region,
                inserted_content: Some(ArtifactContent {
                    text: Some(text.to_owned()),
                }),
            });
        }
        changes.push(ArtifactChange {
            artifact_location: artifact(path),
            replacements,
        });
    }
    Some(Fix {
        artifact_changes: changes,
    })
}

fn result(
    finding: &DiagnosticEvent,
    lines: &mut SnapshotLines<'_>,
    rule_index: Option<i64>,
) -> Result<SarifResult, ReportError> {
    if finding.tool.is_empty() {
        return Err(ReportError::InvalidFinding {
            detail: "empty tool",
        });
    }
    if finding.message.is_empty() {
        return Err(ReportError::InvalidFinding {
            detail: "empty message",
        });
    }
    let locations = location(finding, lines)?.map(|single| vec![single]);
    let related = if finding.related.is_empty() {
        None
    } else {
        Some(related_locations(finding, lines)?)
    };
    let bytes = finding
        .path
        .as_ref()
        .and_then(|path| lines.snapshots.get(&(finding.snapshot, path.clone())))
        .map(String::as_bytes);
    let partial_fingerprints = finding_fingerprint(&finding_identity(finding, bytes))
        .map(|fingerprint| BTreeMap::from([("dx/v1".to_owned(), fingerprint)]));
    Ok(SarifResult {
        fixes: machine_fix(finding, lines).map(|fix| vec![fix]),
        level: Some(sarif_level(finding.severity)),
        locations,
        message: message(&finding.message),
        partial_fingerprints,
        related_locations: related,
        rule_id: finding.rule.clone(),
        rule_index,
        suppressions: None,
    })
}

#[inline]
pub fn render_sarif(
    tools: &[String],
    findings: &[DiagnosticEvent],
    snapshots: &BTreeMap<(Snapshot, String), String>,
    complete: bool,
) -> Result<String, ReportError> {
    render(tools, findings, snapshots, complete, &Notices::default())
}

#[inline]
pub fn render_sarif_with_notes(
    tools: &[String],
    findings: &[DiagnosticEvent],
    snapshots: &BTreeMap<(Snapshot, String), String>,
    complete: bool,
    notes: &BTreeMap<String, Vec<String>>,
) -> Result<String, ReportError> {
    let notices = Notices {
        notes: Some(notes),
        ..Notices::default()
    };
    render(tools, findings, snapshots, complete, &notices)
}

#[inline]
pub fn render_sarif_with_failures(
    tools: &[String],
    findings: &[DiagnosticEvent],
    snapshots: &BTreeMap<(Snapshot, String), String>,
    complete: bool,
    failures: &BTreeMap<String, Vec<String>>,
) -> Result<String, ReportError> {
    let notices = Notices {
        failures: Some(failures),
        ..Notices::default()
    };
    render(tools, findings, snapshots, complete, &notices)
}

#[derive(Default)]
struct Notices<'input> {
    failures: Option<&'input BTreeMap<String, Vec<String>>>,
    notes: Option<&'input BTreeMap<String, Vec<String>>>,
}

fn notifications(level: &str, texts: Option<&Vec<String>>) -> Vec<Notification> {
    texts
        .into_iter()
        .flatten()
        .map(|text| Notification {
            level: Some(level.to_owned()),
            message: message(text),
        })
        .collect()
}

fn render(
    tools: &[String],
    findings: &[DiagnosticEvent],
    snapshots: &BTreeMap<(Snapshot, String), String>,
    complete: bool,
    notices: &Notices<'_>,
) -> Result<String, ReportError> {
    let ordered: BTreeSet<&str> = tools.iter().map(String::as_str).collect();
    let mut working = findings.to_vec();
    sort_diagnostics(&mut working);
    let mut by_tool: BTreeMap<&str, Vec<&DiagnosticEvent>> = BTreeMap::new();
    for finding in &working {
        check_shape(finding)?;
        if !ordered.contains(finding.tool.as_str()) {
            return Err(ReportError::UnknownTool {
                tool: finding.tool.clone(),
            });
        }
        by_tool
            .entry(finding.tool.as_str())
            .or_default()
            .push(finding);
    }
    let mut lines = SnapshotLines::new(snapshots);
    let mut runs = Vec::with_capacity(ordered.len());
    for tool in ordered {
        let tool_findings = by_tool.get(tool).cloned().unwrap_or_default();
        let rules: Vec<&str> = tool_findings
            .iter()
            .filter_map(|finding| finding.rule.as_deref())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut results = Vec::with_capacity(tool_findings.len());
        for finding in tool_findings {
            let index = finding
                .rule
                .as_deref()
                .and_then(|rule| rules.binary_search(&rule).ok())
                .map(|position| i64::try_from(position).unwrap_or(i64::MAX));
            results.push(result(finding, &mut lines, index)?);
        }
        let descriptors = rules
            .into_iter()
            .map(|rule| ReportingDescriptor {
                id: rule.to_owned(),
            })
            .collect::<Vec<_>>();
        let failed = notices.failures.and_then(|failures| failures.get(tool));
        let noted = notices.notes.and_then(|notes| notes.get(tool));
        let mut messages = notifications("error", failed);
        messages.extend(notifications("note", noted));
        let successful = complete && failed.is_none();
        let invocations = (!successful || noted.is_some()).then(|| {
            vec![Invocation {
                execution_successful: successful,
                process_start_failure_message: None,
                tool_configuration_notifications: None,
                tool_execution_notifications: (!messages.is_empty()).then_some(messages),
            }]
        });
        runs.push(Run {
            column_kind: Some("unicodeCodePoints".to_owned()),
            invocations,
            original_uri_base_ids: None,
            results: Some(results),
            tool: Tool {
                driver: ToolComponent {
                    name: tool.to_owned(),
                    rules: Some(descriptors),
                },
            },
        });
    }
    let document = Sarif {
        schema: Some("https://json.schemastore.org/sarif-2.1.0.json".to_owned()),
        runs,
        version: "2.1.0".to_owned(),
    };
    Ok(dx_fingerprint::to_json(&document)?)
}

#[cfg(test)]
mod tests {

    use super::*;
    use serde_json::{Value, json};

    fn finding(tool: &str, severity: Severity, path: Option<&str>) -> DiagnosticEvent {
        DiagnosticEvent {
            rule: Some(format!("{tool}/rule")),
            path: path.map(str::to_owned),
            ..DiagnosticEvent::new(severity, tool, format!("{tool} finding"))
        }
    }

    fn ranged(path: &str, start: u64, end: u64) -> DiagnosticEvent {
        DiagnosticEvent {
            rule: Some("lint-tool/rule".to_owned()),
            path: Some(path.to_owned()),
            range: Some((start, end)),
            ..DiagnosticEvent::new(Severity::Warning, "lint-tool", "ranged finding")
        }
    }

    fn fix_finding(applicability: &str) -> DiagnosticEvent {
        DiagnosticEvent {
            related: vec![dx_output::RelatedEvent {
                role: "suggestion".to_owned(),
                message: "use y".to_owned(),
                path: Some("src/a.py".to_owned()),
                range: Some((0, 1)),
                replacement: Some("y".to_owned()),
                applicability: Some(applicability.to_owned()),
            }],
            ..ranged("src/a.py", 0, 1)
        }
    }

    fn render_one(
        finding: DiagnosticEvent,
        snapshots: &BTreeMap<(Snapshot, String), String>,
    ) -> Value {
        let tools = [finding.tool.clone()];
        let text = render_sarif(&tools, &[finding], snapshots, true).expect("render");
        serde_json::from_str::<Value>(&text).expect("json")["runs"][0].clone()
    }

    #[test]
    fn sarif_fixes_only_come_from_machine_applicable_items() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "x = 1\n".to_owned(),
        )]);
        let run = render_one(fix_finding("MachineApplicable"), &snapshots);
        assert_eq!(
            run["results"][0]["fixes"],
            json!([{"artifactChanges": [{
                "artifactLocation": {"uri": "src/a.py"},
                "replacements": [{
                    "deletedRegion": {
                        "startLine": 1i32, "startColumn": 1i32, "endLine": 1i32, "endColumn": 2i32
                    },
                    "insertedContent": {"text": "y"}
                }]
            }]}])
        );
        let incorrect_run = render_one(fix_finding("MaybeIncorrect"), &snapshots);
        assert!(incorrect_run["results"][0].get("fixes").is_none());
    }

    #[test]
    fn sarif_drops_the_whole_fix_when_replacements_overlap_or_do_not_resolve() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "x = 1\n".to_owned(),
        )]);
        let mut overlapping = fix_finding("MachineApplicable");
        let mut second = overlapping.related[0].clone();
        second.range = Some((0, 3));
        overlapping.related.push(second);
        let run = render_one(overlapping, &snapshots);
        assert!(run["results"][0].get("fixes").is_none());
        let mut unresolved = fix_finding("MachineApplicable");
        unresolved.related[0].range = Some((0, 99));
        let unresolved_run = render_one(unresolved, &snapshots);
        assert!(unresolved_run["results"][0].get("fixes").is_none());
    }

    #[test]
    fn sarif_fingerprints_follow_the_baseline_identity() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "x = 1\n".to_owned(),
        )]);
        let origin = dx_output::Origin {
            producer: "p".to_owned(),
            target: "//a:b".to_owned(),
            configuration: None,
        };
        let pathless = DiagnosticEvent {
            origins: vec![origin],
            ..finding("lint-tool", Severity::Error, None)
        };
        let pathed = DiagnosticEvent {
            path: Some("src/a.py".to_owned()),
            ..finding("lint-tool", Severity::Error, None)
        };
        for diagnostic in [pathless, pathed] {
            let bytes = diagnostic
                .path
                .as_ref()
                .and_then(|path| snapshots.get(&(diagnostic.snapshot, path.clone())))
                .map(String::as_bytes);
            let want = finding_fingerprint(&finding_identity(&diagnostic, bytes)).expect("key");
            let run = render_one(diagnostic, &snapshots);
            assert_eq!(
                run["results"][0]["partialFingerprints"]["dx/v1"],
                json!(want)
            );
        }
        let bare = finding("lint-tool", Severity::Error, None);
        let run = render_one(bare, &snapshots);
        assert!(run["results"][0].get("partialFingerprints").is_none());
    }

    #[test]
    fn sarif_fingerprints_findings_at_the_end_of_the_file() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "x = 1".to_owned(),
        )]);
        let at_end = render_one(ranged("src/a.py", 5, 5), &snapshots);
        let at_start = render_one(ranged("src/a.py", 0, 0), &snapshots);
        let fingerprint = &at_end["results"][0]["partialFingerprints"]["dx/v1"];
        assert!(fingerprint.is_string());
        assert_eq!(
            fingerprint,
            &at_start["results"][0]["partialFingerprints"]["dx/v1"]
        );
    }

    #[test]
    fn sarif_columns_count_code_points() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "\u{1f600}x = 1\n".to_owned(),
        )]);
        let run = render_one(ranged("src/a.py", 4, 5), &snapshots);
        assert_eq!(run["columnKind"], json!("unicodeCodePoints"));
        assert_eq!(
            run["results"][0]["locations"][0]["physicalLocation"]["region"]["startColumn"],
            json!(2i32)
        );
    }

    #[test]
    fn line_col_counts_lines_and_characters() {
        let text = "ab\nc\u{e9}d\nef";
        assert_eq!(TextLines::new(text).line_col("f", 0), Ok((1, 1)));
        assert_eq!(TextLines::new(text).line_col("f", 2), Ok((1, 3)));
        assert_eq!(TextLines::new(text).line_col("f", 3), Ok((2, 1)));
        assert_eq!(TextLines::new(text).line_col("f", 4), Ok((2, 2)));
        assert_eq!(TextLines::new(text).line_col("f", 7), Ok((2, 4)));
        assert_eq!(TextLines::new(text).line_col("f", 8), Ok((3, 1)));
        assert_eq!(
            TextLines::new(text).line_col("f", text.len() as u64),
            Ok((3, 3))
        );
    }

    #[test]
    fn line_col_covers_empty_trailing_crlf_and_astral() {
        assert_eq!(TextLines::new("").line_col("f", 0), Ok((1, 1)));
        let trailing = "ab\n";
        assert_eq!(TextLines::new(trailing).line_col("f", 0), Ok((1, 1)));
        assert_eq!(TextLines::new(trailing).line_col("f", 2), Ok((1, 3)));
        assert_eq!(TextLines::new(trailing).line_col("f", 3), Ok((2, 1)));
        let crlf = "a\r\nb";
        assert_eq!(TextLines::new(crlf).line_col("f", 0), Ok((1, 1)));
        assert_eq!(TextLines::new(crlf).line_col("f", 1), Ok((1, 2)));
        assert_eq!(TextLines::new(crlf).line_col("f", 2), Ok((1, 3)));
        assert_eq!(TextLines::new(crlf).line_col("f", 3), Ok((2, 1)));
        assert_eq!(TextLines::new(crlf).line_col("f", 4), Ok((2, 2)));
        let astral = "a\u{1f496}b";
        assert_eq!(TextLines::new(astral).line_col("f", 0), Ok((1, 1)));
        assert_eq!(TextLines::new(astral).line_col("f", 1), Ok((1, 2)));
        assert_eq!(TextLines::new(astral).line_col("f", 5), Ok((1, 3)));
        assert_eq!(TextLines::new(astral).line_col("f", 6), Ok((1, 4)));
    }

    #[test]
    fn line_col_rejects_bad_offsets() {
        let text = "\u{e9}x";
        assert_eq!(
            TextLines::new(text).line_col("f", 1),
            Err(ReportError::BadOffset {
                path: "f".to_owned(),
                offset: 1,
            })
        );
        assert_eq!(
            TextLines::new(text).line_col("f", 99),
            Err(ReportError::BadOffset {
                path: "f".to_owned(),
                offset: 99,
            })
        );
        let astral = "a\u{1f496}b";
        for offset in [2, 3, 4] {
            assert_eq!(
                TextLines::new(astral).line_col("f", offset),
                Err(ReportError::BadOffset {
                    path: "f".to_owned(),
                    offset,
                })
            );
        }
    }

    #[test]
    fn snapshot_lines_index_a_text_once_and_map_like_a_fresh_index() {
        let text = "ab\nc\u{e9}d\n";
        let snapshots = BTreeMap::from([((Snapshot::Initial, "a".to_owned()), text.to_owned())]);
        let mut lines = SnapshotLines::new(&snapshots);
        for offset in 0..=9 {
            let mapped = lines
                .get(Snapshot::Initial, "a")
                .map(|held| held.line_col("a", offset));
            assert_eq!(mapped, Some(TextLines::new(text).line_col("a", offset)));
        }
        assert_eq!(lines.lines.len(), 1);
        assert!(lines.get(Snapshot::Terminal, "a").is_none());
        assert!(lines.get(Snapshot::Initial, "b").is_none());
    }

    #[test]
    fn sarif_projects_runs_rules_results_and_regions() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "x = 1\nxx = 2\n".to_owned(),
        )]);
        let tools = ["lint-tool".to_owned(), "other-tool".to_owned()];
        let findings = vec![
            finding("other-tool", Severity::Error, None),
            ranged("src/a.py", 0, 5),
            DiagnosticEvent {
                path: Some("src/a.py".to_owned()),
                ..DiagnosticEvent::new(Severity::Info, "lint-tool", "note without rule")
            },
        ];
        let document: Value = serde_json::from_str(
            &render_sarif(&tools, &findings, &snapshots, true).expect("render"),
        )
        .expect("valid JSON");
        assert_eq!(document["version"], json!("2.1.0"));
        let runs = document["runs"].as_array().expect("runs");
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0]["tool"]["driver"]["name"], json!("lint-tool"));
        assert_eq!(runs[1]["tool"]["driver"]["name"], json!("other-tool"));
        let lint_results = runs[0]["results"].as_array().expect("results");
        assert_eq!(lint_results.len(), 2);
        assert_eq!(lint_results[0]["level"], json!("warning"));
        assert_eq!(
            lint_results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            json!("src/a.py")
        );
        assert_eq!(
            lint_results[0]["locations"][0]["physicalLocation"]["region"],
            json!({"startLine": 1i32, "startColumn": 1i32, "endLine": 1i32, "endColumn": 6i32})
        );
        assert_eq!(lint_results[1]["level"], json!("note"));
        assert!(lint_results[1].get("ruleId").is_none());
        assert_eq!(
            lint_results[1]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            json!("src/a.py")
        );
        assert!(
            lint_results[1]["locations"][0]["physicalLocation"]
                .get("region")
                .is_none()
        );
        let rules = runs[0]["tool"]["driver"]["rules"]
            .as_array()
            .expect("rules");
        assert_eq!(rules, &vec![json!({"id": "lint-tool/rule"})]);
        let index = usize::try_from(lint_results[0]["ruleIndex"].as_u64().expect("ruleIndex"))
            .expect("ruleIndex fits usize");
        assert_eq!(rules[index]["id"], lint_results[0]["ruleId"]);
        assert_eq!(runs[1]["results"][0]["level"], json!("error"));
        assert!(runs[1]["results"][0].get("locations").is_none());
        assert!(document.get("invocations").is_none());
        assert!(runs[0].get("invocations").is_none());
    }

    #[test]
    fn sarif_keeps_empty_runs_and_marks_partial_invocations() {
        let document: Value = serde_json::from_str(
            &render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), false).expect("render"),
        )
        .expect("valid JSON");
        let runs = document["runs"].as_array().expect("runs");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["results"], json!([]));
        assert_eq!(
            runs[0]["invocations"],
            json!([{"executionSuccessful": false}])
        );
        assert_eq!(runs[0]["tool"]["driver"]["rules"], json!([]));
    }

    #[test]
    fn sarif_names_a_failed_producer_without_findings() {
        let tools = ["fmt-tool".to_owned(), "lint-tool".to_owned()];
        let failures = BTreeMap::from([(
            "fmt-tool".to_owned(),
            vec!["//a:one did not converge: OSCILLATION after 2 round(s) of fmt-tool".to_owned()],
        )]);
        let document: Value = serde_json::from_str(
            &render_sarif_with_failures(&tools, &[], &BTreeMap::new(), true, &failures)
                .expect("render"),
        )
        .expect("valid JSON");
        assert_eq!(
            document["runs"][0]["invocations"],
            json!([{
                "executionSuccessful": false,
                "toolExecutionNotifications": [{
                    "level": "error",
                    "message": {
                        "text": "//a:one did not converge: OSCILLATION after 2 round(s) of fmt-tool"
                    },
                }],
            }])
        );
        assert_eq!(document["runs"][0]["results"], json!([]));
        assert!(document["runs"][1].get("invocations").is_none());
    }

    #[test]
    fn sarif_notes_what_a_successful_tool_left_out() {
        let tools = ["fmt-tool".to_owned(), "lint-tool".to_owned()];
        let notes = BTreeMap::from([("lint-tool".to_owned(), vec!["not checked: dub".to_owned()])]);
        for complete in [true, false] {
            let document: Value = serde_json::from_str(
                &render_sarif_with_notes(&tools, &[], &BTreeMap::new(), complete, &notes)
                    .expect("render"),
            )
            .expect("valid JSON");
            assert_eq!(
                document["runs"][1]["invocations"],
                json!([{
                    "executionSuccessful": complete,
                    "toolExecutionNotifications": [{
                        "level": "note",
                        "message": {"text": "not checked: dub"},
                    }],
                }])
            );
            assert_eq!(
                document["runs"][0].get("invocations").is_none(),
                complete,
                "{document}"
            );
        }
    }

    #[test]
    fn sarif_is_deterministic_over_finding_order() {
        let snapshots = BTreeMap::new();
        let tools = ["b-tool".to_owned(), "a-tool".to_owned()];
        let first = vec![
            finding("b-tool", Severity::Error, None),
            finding("a-tool", Severity::Info, None),
        ];
        let mut second = first.clone();
        second.reverse();
        assert_eq!(
            render_sarif(&tools, &first, &snapshots, true),
            render_sarif(&tools, &second, &snapshots, true)
        );
    }

    #[test]
    fn sarif_rejects_inconsistent_inputs() {
        let snapshots = BTreeMap::new();
        let tools = ["lint-tool".to_owned()];
        assert_eq!(
            render_sarif(
                &tools,
                &[finding("other-tool", Severity::Error, None)],
                &snapshots,
                true
            ),
            Err(ReportError::UnknownTool {
                tool: "other-tool".to_owned(),
            })
        );
        assert_eq!(
            render_sarif(&tools, &[ranged("src/a.py", 0, 1)], &snapshots, true),
            Err(ReportError::MissingSnapshot {
                path: "src/a.py".to_owned(),
            })
        );
        assert_eq!(
            render_sarif(
                &tools,
                &[DiagnosticEvent {
                    range: Some((1, 0)),
                    ..ranged("src/a.py", 1, 0)
                }],
                &BTreeMap::from([((Snapshot::Terminal, "src/a.py".to_owned()), "ab".to_owned())]),
                true,
            ),
            Err(ReportError::InvertedRange)
        );
        assert_eq!(
            render_sarif(
                &tools,
                &[DiagnosticEvent {
                    range: Some((0, 1)),
                    path: None,
                    ..finding("lint-tool", Severity::Error, None)
                }],
                &snapshots,
                true,
            ),
            Err(ReportError::RangeWithoutPath)
        );
        assert_eq!(
            render_sarif(
                &tools,
                &[DiagnosticEvent {
                    tool: String::new(),
                    ..finding("lint-tool", Severity::Error, None)
                }],
                &snapshots,
                true,
            ),
            Err(ReportError::InvalidFinding {
                detail: "empty tool"
            })
        );
        assert_eq!(
            render_sarif(
                &tools,
                &[DiagnosticEvent {
                    message: String::new(),
                    ..finding("lint-tool", Severity::Error, None)
                }],
                &snapshots,
                true,
            ),
            Err(ReportError::InvalidFinding {
                detail: "empty message"
            })
        );
    }

    #[test]
    fn shape_helpers_reject_locally() {
        let snapshots = BTreeMap::new();
        let mut lines = SnapshotLines::new(&snapshots);
        assert_eq!(
            location(
                &DiagnosticEvent {
                    range: Some((0, 1)),
                    path: None,
                    ..finding("lint-tool", Severity::Error, None)
                },
                &mut lines,
            ),
            Err(ReportError::RangeWithoutPath)
        );
        assert_eq!(
            location(&finding("lint-tool", Severity::Error, None), &mut lines),
            Ok(None)
        );
        assert_eq!(
            location(
                &DiagnosticEvent {
                    range: Some((1, 0)),
                    ..ranged("src/a.py", 1, 0)
                },
                &mut lines,
            ),
            Err(ReportError::InvertedRange)
        );
        assert_eq!(
            result(
                &DiagnosticEvent {
                    tool: String::new(),
                    ..finding("lint-tool", Severity::Error, None)
                },
                &mut lines,
                None,
            ),
            Err(ReportError::InvalidFinding {
                detail: "empty tool"
            })
        );
        assert_eq!(
            result(
                &DiagnosticEvent {
                    message: String::new(),
                    ..finding("lint-tool", Severity::Error, None)
                },
                &mut lines,
                None,
            ),
            Err(ReportError::InvalidFinding {
                detail: "empty message"
            })
        );
    }

    #[test]
    fn sarif_output_parses_as_typed_sarif() {
        let snapshots = BTreeMap::from([(
            (Snapshot::Terminal, "src/a.py".to_owned()),
            "x = 1\n".to_owned(),
        )]);
        let tools = ["lint-tool".to_owned(), "other-tool".to_owned()];
        let findings = vec![
            finding("other-tool", Severity::Error, None),
            ranged("src/a.py", 0, 1),
            fix_finding("MachineApplicable"),
        ];
        let text = render_sarif(&tools, &findings, &snapshots, false).expect("render");
        let typed: Sarif = serde_json::from_str(&text).expect("typed SARIF");
        let results = typed.runs[0].results.as_ref().expect("results");
        assert!(results.iter().any(|result| result.fixes.is_some()));
        let first = &results[0];
        assert!(first.partial_fingerprints.is_some());
        assert!(first.rule_index.is_some());
        assert!(typed.runs[0].column_kind.is_some());
        assert_eq!(typed.version, "2.1.0");
        assert_eq!(typed.runs.len(), 2);
        assert_eq!(typed.runs[0].tool.driver.name, "lint-tool");
        assert_eq!(typed.runs[0].results.as_ref().expect("results").len(), 2);
        assert!(typed.runs[0].invocations.is_some());
    }

    #[test]
    fn sarif_empty_and_multi_run_fixtures_are_schema_valid() {
        let empty = render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), false)
            .expect("empty render");
        let typed_empty: Sarif = serde_json::from_str(&empty).expect("typed empty");
        assert_eq!(typed_empty.runs.len(), 1);
        assert_eq!(
            typed_empty.runs[0].results.as_ref().expect("results").len(),
            0
        );

        let snapshots = BTreeMap::new();
        let tools = ["b-tool".to_owned(), "a-tool".to_owned()];
        let findings = vec![
            finding("b-tool", Severity::Error, None),
            finding("a-tool", Severity::Info, None),
        ];
        let multi = render_sarif(&tools, &findings, &snapshots, true).expect("multi render");
        let typed_multi: Sarif = serde_json::from_str(&multi).expect("typed multi");
        assert_eq!(typed_multi.runs.len(), 2);
        assert_eq!(typed_multi.runs[0].tool.driver.name, "a-tool");
        assert_eq!(typed_multi.runs[1].tool.driver.name, "b-tool");
        for run in &typed_multi.runs {
            assert_eq!(run.results.as_ref().expect("results").len(), 1);
            assert!(run.invocations.is_none());
        }
    }

    #[test]
    fn related_context_renders_as_related_locations() {
        let mut event = ranged("src/a.rs", 0, 1);
        event.related = vec![
            dx_output::RelatedEvent {
                role: "label".to_owned(),
                message: "defined here".to_owned(),
                path: Some("src/b.rs".to_owned()),
                range: Some((1, 2)),
                replacement: None,
                applicability: None,
            },
            dx_output::RelatedEvent {
                role: "note".to_owned(),
                message: "no snapshot".to_owned(),
                path: Some("src/c.rs".to_owned()),
                range: Some((0, 1)),
                replacement: None,
                applicability: None,
            },
            dx_output::RelatedEvent {
                role: "help".to_owned(),
                message: "unlocated".to_owned(),
                path: None,
                range: None,
                replacement: None,
                applicability: None,
            },
        ];
        let mut snapshots = BTreeMap::new();
        snapshots.extend([
            (
                (Snapshot::Terminal, "src/a.rs".to_owned()),
                "ab\n".to_owned(),
            ),
            (
                (Snapshot::Terminal, "src/b.rs".to_owned()),
                "x\r\n\u{e9}\n".to_owned(),
            ),
        ]);
        let document =
            render_sarif(&["lint-tool".to_owned()], &[event], &snapshots, true).expect("render");
        let value: Value = serde_json::from_str(&document).expect("json");
        let result = &value["runs"][0]["results"][0];
        assert_eq!(result["locations"].as_array().map(Vec::len), Some(1));
        let related = result["relatedLocations"].as_array().expect("related");
        assert_eq!(related.len(), 3);
        assert_eq!(related[0]["message"]["text"], json!("label: defined here"));
        assert_eq!(
            related[0]["physicalLocation"]["region"]["startLine"],
            json!(1i32)
        );
        assert!(related[1]["physicalLocation"]["region"].is_null());
        assert_eq!(
            related[1]["physicalLocation"]["artifactLocation"]["uri"],
            json!("src/c.rs")
        );
        assert!(related[2]["physicalLocation"].is_null());
        assert_eq!(related[2]["id"], json!(2i32));
    }
}
