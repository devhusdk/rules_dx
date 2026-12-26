use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

use quality_finding::common::{FileFinding, ParseError, as_text, finding, same_drive_path};

const TOOL: &str = "jet";

#[inline]
pub fn parse_jet(report: &[u8], files: &[&str]) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, report)?;
    let mut findings: Vec<FileFinding> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let entry: serde_json::Value = serde_json::from_str(line).map_err(|err| {
            ParseError::shape(
                TOOL,
                format!("report line {} is not JSON: {err}", index + 1),
            )
        })?;
        if entry.get("v").and_then(serde_json::Value::as_u64) != Some(1) {
            return Err(ParseError::shape(
                TOOL,
                format!("report line {} has an unknown version", index + 1),
            ));
        }
        let text_of = |key: &str| {
            entry
                .get(key)
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| {
                    ParseError::shape(TOOL, format!("report line {} has no {key}", index + 1))
                })
        };
        let kind = text_of("kind")?;
        let message = text_of("message")?;
        let frames = entry
            .get("frames")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| {
                ParseError::shape(TOOL, format!("report line {} has no frames", index + 1))
            })?;
        let mut owned: Option<(&str, u64)> = None;
        for frame in frames {
            let file = frame
                .get("file")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| ParseError::shape(TOOL, "frame without a file".to_owned()))?;
            let at = frame
                .get("line")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            if let Some(checked) = files.iter().find(|known| same_drive_path(known, file)) {
                owned = Some((checked, at));
            }
        }
        if let Some((file, at)) = owned {
            findings.push(finding(
                TOOL,
                file,
                format!("jet/{kind}"),
                message.to_owned(),
                ToolSeverity::Error,
                TextPosition {
                    line: at,
                    column: 1,
                },
                ColumnEncoding::Utf8,
            ));
        }
    }
    findings.sort_by(|left, right| {
        (&left.file, left.finding.start.line, &left.finding.rule_id).cmp(&(
            &right.file,
            right.finding.start.line,
            &right.finding.rule_id,
        ))
    });
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = concat!(
        r#"{"v":1,"kind":"UndefVarError","message":"`x` is not defined","frames":[{"file":"/s/a.jl","line":2},{"file":"/s/dep.jl","line":9},{"file":"/s/a.jl","line":7}]}"#,
        "\n",
        r#"{"v":1,"kind":"MethodError","message":"no method","frames":[{"file":"/s/dep.jl","line":3}]}"#,
        "\n",
        r#"{"v":1,"kind":"ToplevelError","message":"bad","frames":[{"file":"/s/b.jl","line":0}]}"#,
        "\n"
    );

    #[test]
    fn jet_uses_the_deepest_owned_frame_and_drops_dependency_reports() {
        let found = parse_jet(REPORT.as_bytes(), &["/s/a.jl", "/s/b.jl"]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| {
                (
                    entry.file.as_str(),
                    entry.finding.start.line,
                    entry.finding.rule_id.as_str(),
                    entry.finding.severity,
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                ("/s/a.jl", 7, "jet/UndefVarError", ToolSeverity::Error),
                ("/s/b.jl", 0, "jet/ToplevelError", ToolSeverity::Error),
            ]
        );
    }

    #[test]
    fn jet_reports_a_windows_root_joined_with_slashes_under_its_staged_name() {
        let report = br#"{"v":1,"kind":"MethodError","message":"no method","frames":[{"file":"C:\\s\\lib/deep/a.jl","line":5}]}"#;
        let staged = r"C:\s\lib\deep\a.jl";
        let found = parse_jet(report, &[staged]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| (entry.file.as_str(), entry.finding.start.line))
            .collect();
        assert_eq!(seen, vec![(staged, 5)]);
    }

    #[test]
    fn jet_empty_reports_have_no_findings() {
        let empty = parse_jet(b"", &["/s/a.jl"]).expect("empty");
        assert!(empty.is_empty(), "{empty:?}");
        let other = parse_jet(REPORT.as_bytes(), &["/s/other.jl"]).expect("other");
        assert!(other.is_empty(), "{other:?}");
    }

    #[test]
    fn jet_malformed_reports_fail_the_run() {
        assert!(parse_jet(b"not json", &[]).err().is_some());
        assert!(
            parse_jet(br#"{"v":2,"kind":"k","message":"m","frames":[]}"#, &[])
                .err()
                .is_some()
        );
        assert!(
            parse_jet(br#"{"v":1,"message":"m","frames":[]}"#, &[])
                .err()
                .is_some()
        );
        assert!(
            parse_jet(br#"{"v":1,"kind":"k","message":"m"}"#, &[])
                .err()
                .is_some()
        );
    }
}
