use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, finding, json_position, known_spelled,
    require_findings,
};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "lychee";
const UNREAD: &str = "Skipping file with invalid UTF-8 content: ";
const NO_ROOT: &str = "Cannot resolve root-relative link '";

#[inline]
pub fn parse_lychee(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 2i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {}: {}",
                code_name(code),
                String::from_utf8_lossy(stderr).trim()
            ),
        ));
    }
    if let Some((_, file)) = String::from_utf8_lossy(stderr)
        .lines()
        .find_map(|line| line.split_once(UNREAD))
    {
        return Err(ParseError::shape(
            TOOL,
            format!("input was not scanned, it is not UTF-8: {file}"),
        ));
    }
    let report: serde_json::Value =
        serde_json::from_str(as_text(TOOL, stdout)?).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let mut findings = Vec::new();
    for key in ["error_map", "timeout_map"] {
        let Some(section) = report.get(key) else {
            continue;
        };
        let map = section
            .as_object()
            .ok_or_else(|| ParseError::shape(TOOL, format!("{key} is not an object")))?;
        for (file, links) in map {
            let checked = known_spelled(TOOL, files, file)?;
            let list = links
                .as_array()
                .ok_or_else(|| ParseError::shape(TOOL, format!("{key} entry is not a list")))?;
            for link in list {
                findings.push(link_finding(checked, link)?);
            }
        }
    }
    if report.get("error_map").is_none() {
        return Err(ParseError::shape(TOOL, "missing error_map"));
    }
    findings.sort_by(|left, right| {
        (
            left.file.as_str(),
            left.finding.start.line,
            left.finding.start.column,
        )
            .cmp(&(
                right.file.as_str(),
                right.finding.start.line,
                right.finding.start.column,
            ))
    });
    require_findings(TOOL, &findings, code)?;
    Ok(findings)
}

fn link_finding(file: &str, link: &serde_json::Value) -> Result<FileFinding, ParseError> {
    let url = link
        .get("url")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(TOOL, "missing url"))?;
    let status = link
        .get("status")
        .and_then(|status| status.get("text"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(TOOL, "missing status text"))?;
    let unrooted = status
        .split_once(NO_ROOT)
        .map(|(_, rest)| rest.strip_suffix('\'').unwrap_or(rest));
    let (rule, message) = unrooted.map_or_else(
        || ("broken-link", format!("{url}: {status}")),
        |target| {
            (
                "no-site-root",
                format!(
                    "{target}: not checked, because the link starts with / and no site root is set; set site_root on the target, or root_dir in lychee.toml"
                ),
            )
        },
    );
    Ok(finding(
        TOOL,
        file,
        rule.to_owned(),
        message,
        ToolSeverity::Error,
        link.get("span").map_or(TextPosition::FILE, json_position),
        ColumnEncoding::Scalars,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = r#"{"total":3,"errors":2,"success_map":{},"error_map":{"/s/README.md":[{"url":"file:///s/docs/missing.md","status":{"text":"File not found. Check if file exists and path is correct","details":"x"},"span":{"line":4,"column":1}},{"url":"file:///s/docs/x.md#nope","status":{"text":"Cannot find fragment","details":"x"},"span":{"line":3,"column":7}}]},"timeout_map":{},"excluded_map":{"/s/README.md":[{"url":"https://example.com/","status":{"text":"Excluded"},"span":{"line":5,"column":1}}]}}"#;
    const CLEAN: &str =
        r#"{"total":1,"errors":0,"success_map":{},"error_map":{},"timeout_map":{}}"#;

    #[test]
    fn lychee_clean_run_is_clean() {
        let found =
            parse_lychee(CLEAN.as_bytes(), b"", Some(0i32), &["/s/README.md"]).expect("parsed");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn lychee_reports_failed_links_in_line_order() {
        let found =
            parse_lychee(DIRTY.as_bytes(), b"", Some(2i32), &["/s/README.md"]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].file, "/s/README.md");
        assert_eq!(found[0].finding.tool_id, "lychee");
        assert_eq!(found[0].finding.rule_id, "broken-link");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.start.column, 7);
        assert_eq!(
            found[0].finding.message,
            "file:///s/docs/x.md#nope: Cannot find fragment"
        );
        assert_eq!(found[1].finding.start.line, 4);
    }

    #[test]
    fn lychee_names_a_link_it_could_not_check_for_want_of_a_root() {
        let report = r#"{"error_map":{"/s/a.html":[{"url":"error:","status":{"text":"Error building URL for \"/it's\" (Attribute: Some(\"href\")): Cannot resolve root-relative link '/it's'","details":"x"},"span":{"line":2,"column":5}}]}}"#;
        let found =
            parse_lychee(report.as_bytes(), b"", Some(2i32), &["/s/a.html"]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "no-site-root");
        assert!(
            found[0].finding.message.starts_with("/it's: not checked"),
            "{}",
            found[0].finding.message
        );
    }

    #[test]
    fn lychee_runtime_errors_are_not_findings() {
        let err = parse_lychee(
            b"",
            b"Error: Cannot parse inputs\n",
            Some(1i32),
            &["/s/a.md"],
        )
        .expect_err("exit 1");
        assert!(err.to_string().contains("Cannot parse inputs"));
        assert!(
            parse_lychee(b"not json", b"", Some(0i32), &["/s/a.md"])
                .err()
                .is_some()
        );
        assert!(
            parse_lychee(b"{}", b"", Some(0i32), &["/s/a.md"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn lychee_exit_two_without_findings_and_unknown_files_are_errors() {
        assert!(
            parse_lychee(CLEAN.as_bytes(), b"", Some(2i32), &["/s/README.md"])
                .err()
                .is_some()
        );
        assert!(
            parse_lychee(DIRTY.as_bytes(), b"", Some(2i32), &["/s/other.md"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn a_page_lychee_skipped_is_an_error_at_exit_zero() {
        let stderr = b"  [WARN] Skipping file with invalid UTF-8 content: a.md\n";
        let err = parse_lychee(CLEAN.as_bytes(), stderr, Some(0i32), &["/s/README.md"])
            .expect_err("skipped");
        assert!(err.to_string().contains("not UTF-8: a.md"), "{err}");
    }
}
