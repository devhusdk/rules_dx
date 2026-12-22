use serde::Deserialize;

use super::common::{FileFinding, ParseError, code_name, known};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "qmllint";
const REVISION: u64 = 6;
const FAILED: i32 = 255;

const TYPECHECK_IDS: &[&str] = &[
    "alias-cycle",
    "bad-signal-handler-parameters",
    "enums-are-not-types",
    "import",
    "incompatible-type",
    "inheritance-cycle",
    "missing-enum-entry",
    "missing-property",
    "missing-type",
    "non-list-property",
    "read-only-property",
    "required",
    "restricted-type",
    "uncreatable-type",
    "unresolved-alias",
    "unresolved-type",
];

#[derive(Debug, Deserialize)]
struct QmlLintReport {
    files: Vec<QmlLintFile>,
    revision: u64,
}

#[derive(Debug, Deserialize)]
struct QmlLintFile {
    filename: String,
    success: bool,
    warnings: Vec<QmlLintRecord>,
}

#[derive(Debug, Deserialize)]
struct QmlLintRecord {
    column: Option<u64>,
    id: String,
    line: Option<u64>,
    message: String,
    #[serde(rename = "type")]
    severity: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QmllintView {
    Lint,
    Typecheck,
}

fn is_unread(record: &QmlLintRecord) -> bool {
    record.id == "import" && record.message.starts_with("Failed to open file")
}

fn in_view(record: &QmlLintRecord, view: QmllintView) -> bool {
    if record.id == "syntax" {
        return true;
    }
    let typed = TYPECHECK_IDS.contains(&record.id.as_str());
    typed == (view == QmllintView::Typecheck)
}

fn qmllint_severity(level: &str) -> Result<ToolSeverity, ParseError> {
    match level {
        "error" | "critical" => Ok(ToolSeverity::Error),
        "warning" => Ok(ToolSeverity::Warning),
        "info" | "note" | "none" => Ok(ToolSeverity::Info),
        other => Err(ParseError::shape(
            TOOL,
            format!("unknown severity: {other}"),
        )),
    }
}

fn read_report(stdout: &[u8]) -> Result<QmlLintReport, ParseError> {
    let text =
        core::str::from_utf8(stdout).map_err(|err| ParseError::shape(TOOL, err.to_string()))?;
    let report: QmlLintReport = serde_json::from_str(text).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if report.revision != REVISION {
        return Err(ParseError::shape(
            TOOL,
            format!("unsupported report revision {}", report.revision),
        ));
    }
    Ok(report)
}

fn implied_code(report: &QmlLintReport) -> i32 {
    if report.files.iter().any(|file| !file.success) {
        FAILED
    } else {
        0
    }
}

fn convert(
    report: &QmlLintReport,
    files: &[&str],
    require_all: bool,
    view: QmllintView,
) -> Result<Vec<FileFinding>, ParseError> {
    let mut seen: Vec<&str> = Vec::new();
    let mut findings = Vec::new();
    for file in &report.files {
        let normalized = file.filename.strip_prefix("./").unwrap_or(&file.filename);
        let checked = known(TOOL, files, normalized)?;
        if seen.contains(&checked) {
            return Err(ParseError::shape(
                TOOL,
                format!("{} is reported twice", file.filename),
            ));
        }
        seen.push(checked);
        let mut failing = false;
        for record in &file.warnings {
            let severity = qmllint_severity(&record.severity)?;
            failing |= severity != ToolSeverity::Info;
            if is_unread(record) {
                return Err(ParseError::shape(
                    TOOL,
                    format!("{}: {}", file.filename, record.message),
                ));
            }
            if record.id.is_empty() || record.line == Some(0) || record.column == Some(0) {
                return Err(ParseError::shape(
                    TOOL,
                    format!("malformed record for {}", file.filename),
                ));
            }
            if !in_view(record, view) {
                continue;
            }
            findings.push(FileFinding {
                file: checked.to_owned(),
                finding: Finding {
                    tool_id: TOOL.to_owned(),
                    rule_id: record.id.clone(),
                    message: record.message.clone(),
                    severity,
                    start: TextPosition {
                        column: record.column.unwrap_or(1),
                        line: record.line.unwrap_or(1),
                    },
                    end: None,
                    suggestions: Vec::new(),
                    encoding: ColumnEncoding::Utf16,
                    related: Vec::new(),
                },
            });
        }
        if failing == file.success {
            return Err(ParseError::shape(
                TOOL,
                format!(
                    "{} reports success {} with {} diagnostics",
                    file.filename,
                    file.success,
                    file.warnings.len()
                ),
            ));
        }
    }
    if require_all && let Some(missing) = files.iter().find(|file| !seen.contains(file)) {
        return Err(ParseError::shape(TOOL, format!("no report for {missing}")));
    }
    Ok(findings)
}

#[inline]
pub fn parse_qmllint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    view: QmllintView,
) -> Result<Vec<FileFinding>, ParseError> {
    if stdout.iter().all(u8::is_ascii_whitespace) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} with empty output", code_name(code)),
        ));
    }
    let report = read_report(stdout)?;
    let findings = convert(&report, files, true, view)?;
    let want = implied_code(&report);
    let reported = if code == Some(-1i32) {
        Some(FAILED)
    } else {
        code
    };
    if reported != Some(want) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "{} diagnostics with exit {} (want {want})",
                findings.len(),
                code_name(code)
            ),
        ));
    }
    Ok(findings)
}

#[inline]
pub fn parse_qmllint_report(
    stdout: &[u8],
    files: &[&str],
    view: QmllintView,
) -> Result<Vec<FileFinding>, ParseError> {
    let report = read_report(stdout)?;
    convert(&report, files, false, view)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRITICAL: &str = r#"{"files":[{"filename":"warn.qml","success":false,"warnings":[{"charOffset":49,"column":28,"id":"unqualified","length":3,"line":3,"message":"Unqualified access","suggestions":[{"charOffset":49,"column":28,"documentEdits":[{"filename":"warn.qml","location":{"charOffset":49,"column":28,"length":3,"line":3},"replacement":"top"}],"isAutoApplicable":false,"length":3,"line":3,"message":"Did you mean \"top\"?"}],"type":"critical"}]}],"revision":6}"#;
    const INFO: &str = r#"{"files":[{"filename":"warn.qml","success":true,"warnings":[{"charOffset":49,"column":28,"id":"unqualified","length":3,"line":3,"message":"Unqualified access","suggestions":[{"charOffset":49,"column":28,"documentEdits":[{"filename":"warn.qml","location":{"charOffset":49,"column":28,"length":3,"line":3},"replacement":"top"}],"isAutoApplicable":false,"length":3,"line":3,"message":"Did you mean \"top\"?"}],"type":"info"}]}],"revision":6}"#;
    const SYNTAX: &str = r#"{"files":[{"filename":"syntax.qml","success":false,"warnings":[{"charOffset":48,"column":1,"id":"syntax","length":1,"line":4,"message":"Expected token `numeric literal'","suggestions":[],"type":"warning"}]}],"revision":6}"#;
    const IMPORT: &str = r#"{"files":[{"filename":"imp.qml","success":false,"warnings":[{"charOffset":0,"column":1,"id":"import","length":6,"line":1,"message":"Warnings occurred while importing module \"Nope.Missing\":","suggestions":[],"type":"warning"},{"charOffset":0,"column":1,"id":"import","length":6,"line":1,"message":"Failed to import Nope.Missing. Are your import paths set up properly?","suggestions":[],"type":"warning"},{"charOffset":20,"column":1,"id":"import","length":4,"line":2,"message":"Item was not found. Did you add all imports and dependencies?","suggestions":[],"type":"warning"}]}],"revision":6}"#;
    const MISSING_FILE: &str = r#"{"files":[{"filename":"nonexist.qml","success":false,"warnings":[{"id":"import","message":"Failed to open file nonexist.qml: No such file or directory","suggestions":[],"type":"warning"}]}],"revision":6}"#;
    const EMOJI: &str = r#"{"files":[{"filename":"emoji.qml","success":false,"warnings":[{"charOffset":64,"column":50,"id":"unqualified","length":3,"line":2,"message":"Unqualified access","suggestions":[{"charOffset":64,"column":50,"documentEdits":[{"filename":"emoji.qml","location":{"charOffset":64,"column":50,"length":3,"line":2},"replacement":"top"}],"isAutoApplicable":false,"length":3,"line":2,"message":"Did you mean \"top\"?"}],"type":"warning"}]}],"revision":6}"#;
    const CLEAN: &str =
        r#"{"files":[{"filename":"clean.qml","success":true,"warnings":[]}],"revision":6}"#;

    fn lint(
        stdout: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        parse_qmllint(stdout, code, files, QmllintView::Lint)
    }

    fn lint_report(stdout: &[u8], files: &[&str]) -> Result<Vec<FileFinding>, ParseError> {
        parse_qmllint_report(stdout, files, QmllintView::Lint)
    }

    fn warning() -> String {
        CRITICAL.replace("\"critical\"", "\"warning\"")
    }

    #[test]
    fn qmllint_takes_the_windows_exit_status_for_255() {
        let findings = lint(warning().as_bytes(), Some(-1i32), &["warn.qml"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert!(
            lint(CLEAN.as_bytes(), Some(-1i32), &["clean.qml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn warnings_fail_the_run_and_keep_their_location() {
        let findings = lint(warning().as_bytes(), Some(255i32), &["warn.qml"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        let finding = &findings[0].finding;
        assert_eq!(findings[0].file, "warn.qml");
        assert_eq!(finding.rule_id, "unqualified");
        assert_eq!(finding.message, "Unqualified access");
        assert_eq!(finding.severity, ToolSeverity::Warning);
        assert_eq!((finding.start.line, finding.start.column), (3, 28));
        assert_eq!(finding.encoding, ColumnEncoding::Utf16);
        assert!(
            lint(warning().as_bytes(), Some(0i32), &["warn.qml"])
                .err()
                .is_some()
        );
        assert!(
            lint(warning().as_bytes(), Some(1i32), &["warn.qml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn critical_records_are_errors() {
        let findings = lint(CRITICAL.as_bytes(), Some(255i32), &["warn.qml"]).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn info_records_are_reported_and_exit_zero() {
        let findings = lint(INFO.as_bytes(), Some(0i32), &["warn.qml"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.severity, ToolSeverity::Info);
        assert!(
            lint(INFO.as_bytes(), Some(255i32), &["warn.qml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn clean_reports_need_exit_zero() {
        let clean = lint(CLEAN.as_bytes(), Some(0i32), &["clean.qml"]).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            lint(CLEAN.as_bytes(), Some(255i32), &["clean.qml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn syntax_and_import_failures_are_findings() {
        let syntax = lint(SYNTAX.as_bytes(), Some(255i32), &["syntax.qml"]).expect("parsed");
        assert_eq!(syntax[0].finding.rule_id, "syntax");
        assert_eq!(
            (syntax[0].finding.start.line, syntax[0].finding.start.column),
            (4, 1)
        );
        let import = parse_qmllint(
            IMPORT.as_bytes(),
            Some(255i32),
            &["imp.qml"],
            QmllintView::Typecheck,
        )
        .expect("parsed");
        assert_eq!(import.len(), 3);
        assert!(import.iter().all(|found| found.finding.rule_id == "import"));
        assert!(
            import[1]
                .finding
                .message
                .contains("Failed to import Nope.Missing")
        );
    }

    #[test]
    fn utf16_columns_count_surrogate_pairs() {
        let findings = lint(EMOJI.as_bytes(), Some(255i32), &["emoji.qml"]).expect("parsed");
        assert_eq!(findings[0].finding.start.column, 50);
        assert_eq!(findings[0].finding.encoding, ColumnEncoding::Utf16);
    }

    #[test]
    fn a_record_without_a_location_is_reported_at_the_start_of_the_file() {
        for (id, message, view) in [
            (
                "recursion-depth-errors",
                "Maximum statement or expression depth exceeded",
                QmllintView::Lint,
            ),
            (
                "import",
                "Warnings occurred while importing base modules:",
                QmllintView::Typecheck,
            ),
            (
                "import",
                "Type warnings occurred while evaluating file:",
                QmllintView::Typecheck,
            ),
        ] {
            let report = serde_json::json!({
                "files": [{
                    "filename": "a.qml",
                    "success": false,
                    "warnings": [{
                        "id": id,
                        "message": message,
                        "suggestions": [],
                        "type": "warning",
                    }],
                }],
                "revision": REVISION,
            })
            .to_string();
            let found = parse_qmllint(report.as_bytes(), Some(255i32), &["a.qml"], view)
                .expect("parsed")
                .remove(0);
            assert_eq!(found.finding.start, TextPosition { column: 1, line: 1 });
            assert_eq!(found.finding.rule_id, id);
            assert_eq!(found.finding.message, message);
        }
    }

    #[test]
    fn a_file_qmllint_cannot_open_is_an_infrastructure_failure() {
        let err = lint(MISSING_FILE.as_bytes(), Some(255i32), &["nonexist.qml"])
            .expect_err("unread file");
        assert!(
            err.to_string().contains("Failed to open file nonexist.qml"),
            "{err}"
        );
    }

    #[test]
    fn every_requested_file_must_be_reported_once() {
        let missing = lint(CLEAN.as_bytes(), Some(0i32), &["clean.qml", "other.qml"]);
        assert!(
            missing
                .expect_err("missing")
                .to_string()
                .contains("no report for other.qml")
        );
        let twice = CLEAN.replace(
            ']',
            ",{\"filename\":\"clean.qml\",\"success\":true,\"warnings\":[]}]",
        );
        assert!(
            lint(twice.as_bytes(), Some(0i32), &["clean.qml"])
                .err()
                .is_some()
        );
        assert!(
            lint(CLEAN.as_bytes(), Some(0i32), &["other.qml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn unsupported_or_malformed_reports_are_never_clean() {
        let old = CLEAN.replace("\"revision\":6", "\"revision\":4");
        assert!(
            lint(old.as_bytes(), Some(0i32), &["clean.qml"])
                .err()
                .is_some()
        );
        let diagnostics_only = r#"{"diagnostics":[],"revision":6}"#;
        assert!(
            lint(diagnostics_only.as_bytes(), Some(0i32), &["clean.qml"])
                .err()
                .is_some()
        );
        assert!(lint(b"", Some(0i32), &["clean.qml"]).err().is_some());
        assert!(lint(b"", Some(255i32), &["clean.qml"]).err().is_some());
        assert!(lint(b"not json", Some(255i32), &["x"]).err().is_some());
        assert!(lint(&[0xff], Some(255i32), &["x"]).err().is_some());
        let zero = warning().replace("\"line\":3", "\"line\":0");
        assert!(
            lint(zero.as_bytes(), Some(255i32), &["warn.qml"])
                .err()
                .is_some()
        );
        let unknown = warning().replace("\"warning\"", "\"loud\"");
        assert!(
            lint(unknown.as_bytes(), Some(255i32), &["warn.qml"])
                .err()
                .is_some()
        );
        let lying = warning().replace("\"success\":false", "\"success\":true");
        assert!(
            lint(lying.as_bytes(), Some(0i32), &["warn.qml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn saved_reports_derive_their_exit_from_the_report() {
        let info = lint_report(INFO.as_bytes(), &["warn.qml"]).expect("parsed");
        assert_eq!(info.len(), 1);
        let warned = lint_report(warning().as_bytes(), &["warn.qml"]).expect("parsed");
        assert_eq!(warned.len(), 1);
        assert!(lint_report(b"", &["warn.qml"]).err().is_some());
        let partial = lint_report(CLEAN.as_bytes(), &["clean.qml", "other.qml"]);
        let actual = partial.expect("one report per source");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn views_split_type_ids_from_lint_ids() {
        let both = r#"{"files":[{"filename":"a.qml","success":false,"warnings":[{"column":1,"id":"unqualified","line":1,"message":"u","type":"warning"},{"column":2,"id":"unresolved-type","line":2,"message":"t","type":"warning"},{"column":3,"id":"brand-new","line":3,"message":"n","type":"warning"}]}],"revision":6}"#;
        let ids = |view| {
            parse_qmllint(both.as_bytes(), Some(255i32), &["a.qml"], view)
                .expect("parsed")
                .into_iter()
                .map(|entry| entry.finding.rule_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(QmllintView::Lint), ["unqualified", "brand-new"]);
        assert_eq!(ids(QmllintView::Typecheck), ["unresolved-type"]);
    }

    #[test]
    fn fatal_records_land_in_both_views() {
        for view in [QmllintView::Lint, QmllintView::Typecheck] {
            let syntax = parse_qmllint(SYNTAX.as_bytes(), Some(255i32), &["syntax.qml"], view)
                .expect("parsed");
            assert_eq!(syntax.len(), 1);
        }
        let import = parse_qmllint(
            IMPORT.as_bytes(),
            Some(255i32),
            &["imp.qml"],
            QmllintView::Lint,
        )
        .expect("parsed");
        assert!(import.is_empty(), "{import:?}");
        let report = parse_qmllint_report(IMPORT.as_bytes(), &["imp.qml"], QmllintView::Typecheck)
            .expect("parsed");
        assert_eq!(report.len(), 3);
    }
}
