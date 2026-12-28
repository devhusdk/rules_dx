use super::common::{
    FileFinding, ParseError, as_text, code_name, finding, hunk_counts, known, path_row_col,
    unplaced,
};
use crate::{ColumnEncoding, Finding, LINE_END, TextPosition, ToolSeverity};

const TOOL: &str = "scalafix";
const NO_RULES: &str = "No rules requested to run";
const TEST_ERROR: i32 = 32;
const LINT_ERROR: i32 = 64;
const SEVERITIES: [(&str, ToolSeverity); 3] = [
    ("error: [", ToolSeverity::Error),
    ("warning: [", ToolSeverity::Warning),
    ("info: [", ToolSeverity::Info),
];
const EXIT_BITS: [(i32, &str); 6] = [
    (1i32, "unexpected error"),
    (2i32, "parse error"),
    (4i32, "command line error"),
    (8i32, "SemanticDB not found"),
    (16i32, "stale SemanticDB"),
    (128i32, "no files to check"),
];

struct Lint<'input> {
    message: &'input str,
    path: Option<&'input str>,
    rule: &'input str,
    severity: ToolSeverity,
    start: TextPosition,
}

struct Hunk {
    first: u64,
    last: u64,
}

fn failure(code: i32, stdout: &str, stderr: &[u8]) -> ParseError {
    let named: Vec<&str> = EXIT_BITS
        .iter()
        .filter(|&&(bit, _)| code & bit != 0i32)
        .map(|&(_, name)| name)
        .collect();
    let stderr = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(5)
        .collect();
    let mut detail = format!("exit {code} ({})", named.join(", "));
    if !lines.is_empty() {
        detail.push_str(": ");
        detail.push_str(&lines.join("; "));
    }
    ParseError::shape(TOOL, detail)
}

fn lint_header(line: &str) -> Option<Lint<'_>> {
    let (offset, marker, severity) = SEVERITIES
        .iter()
        .filter_map(|&(marker, severity)| line.find(marker).map(|at| (at, marker, severity)))
        .min_by_key(|&(at, _, _)| at)?;
    let (rule, message) = line.get(offset + marker.len()..)?.split_once(']')?;
    let place = line.get(..offset)?;
    let (path, start) = if place.is_empty() {
        (None, TextPosition::FILE)
    } else {
        let (path, row, column) = path_row_col(place.strip_suffix(": ")?)?;
        (Some(path), TextPosition { column, line: row })
    };
    Some(Lint {
        message: message.trim(),
        path,
        rule,
        severity,
        start,
    })
}

fn is_diff_start(lines: &[&str], at: usize) -> bool {
    lines.get(at).is_some_and(|line| line.starts_with("--- "))
        && lines
            .get(at + 1)
            .is_some_and(|next| next.starts_with("+++ "))
}

fn caret_width(line: &str) -> Option<u64> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|ch| ch == '^') {
        return None;
    }
    Some(trimmed.chars().count() as u64)
}

fn hunk_start(header: &str) -> Option<u64> {
    let rest = header.strip_prefix("@@ -")?;
    let (old, _) = rest.split_once(" +")?;
    old.split_once(',')
        .map_or(old, |(start, _)| start)
        .parse()
        .ok()
}

fn hunk_span(header: &str, body: &[&str]) -> Result<Hunk, ParseError> {
    let mut old = hunk_start(header)
        .ok_or_else(|| ParseError::shape(TOOL, format!("malformed hunk: {header}")))?;
    let mut first = None;
    let mut last = 1;
    for line in body {
        match line.chars().next() {
            Some('-') => {
                let _: &mut u64 = first.get_or_insert(old);
                last = last.max(old);
                old += 1;
            }
            Some('+') => {
                let anchor = old.saturating_sub(1).max(1);
                let _: &mut u64 = first.get_or_insert(anchor);
                last = last.max(anchor);
            }
            Some('\\') => {}
            _ => old += 1,
        }
    }
    let first_line =
        first.ok_or_else(|| ParseError::shape(TOOL, format!("hunk changes nothing: {header}")))?;
    Ok(Hunk {
        first: first_line,
        last,
    })
}

fn patch_finding(file: &str, hunk: &Hunk) -> FileFinding {
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: "Patch".to_owned(),
            message: "scalafix would rewrite this code".to_owned(),
            severity: ToolSeverity::Error,
            start: TextPosition {
                line: hunk.first,
                column: 1,
            },
            end: Some(TextPosition {
                line: hunk.last,
                column: LINE_END,
            }),
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

fn lint_finding(
    lines: &[&str],
    index: &mut usize,
    lint: &Lint<'_>,
    header: &str,
    files: &[&str],
) -> Result<FileFinding, ParseError> {
    let mut end = None;
    let mut message = lint.message.to_owned();
    let mut scan = *index;
    while let Some(&current) = lines.get(scan)
        && lint_header(current).is_none()
        && !is_diff_start(lines, scan)
    {
        if scan > *index
            && let Some(width) = caret_width(current)
        {
            end = Some(TextPosition {
                line: lint.start.line,
                column: lint.start.column + width,
            });
            for extra in lines.get(*index..scan - 1).into_iter().flatten() {
                message.push('\n');
                message.push_str(extra.trim());
            }
            *index = scan + 1;
            break;
        }
        scan += 1;
    }
    if lint.rule.is_empty() {
        return Err(ParseError::shape(TOOL, format!("malformed lint: {header}")));
    }
    let rule = lint.rule.to_owned();
    let mut found = match lint.path {
        Some(path) => finding(
            TOOL,
            known(TOOL, files, path)?,
            rule,
            message,
            lint.severity,
            lint.start,
            ColumnEncoding::Scalars,
        ),
        None => unplaced(TOOL, files, rule, message, lint.severity)?,
    };
    found.finding.end = end;
    Ok(found)
}

fn diff_findings(
    lines: &[&str],
    index: &mut usize,
    path: &str,
    files: &[&str],
    findings: &mut Vec<FileFinding>,
) -> Result<usize, ParseError> {
    let mut patches = 0usize;
    let file = known(TOOL, files, path.trim())?;
    *index += 1;
    while let Some(&header) = lines.get(*index)
        && header.starts_with("@@ ")
    {
        let (old, new) = hunk_counts(header)
            .ok_or_else(|| ParseError::shape(TOOL, format!("malformed hunk: {header}")))?;
        *index += 1;
        let begin = *index;
        let (mut seen_old, mut seen_new) = (0, 0);
        while let Some(&row) = lines.get(*index)
            && (seen_old < old || seen_new < new)
        {
            match row.chars().next() {
                Some('-') => seen_old += 1,
                Some('+') => seen_new += 1,
                Some('\\') => {}
                _ => {
                    seen_old += 1;
                    seen_new += 1;
                }
            }
            *index += 1;
        }
        if seen_old != old || seen_new != new {
            return Err(ParseError::shape(TOOL, format!("truncated hunk: {header}")));
        }
        while lines.get(*index).is_some_and(|row| row.starts_with('\\')) {
            *index += 1;
        }
        let body = lines
            .get(begin..*index)
            .ok_or_else(|| ParseError::shape(TOOL, format!("truncated hunk: {header}")))?;
        let hunk = hunk_span(header, body)?;
        findings.push(patch_finding(file, &hunk));
        patches += 1;
    }
    Ok(patches)
}

#[inline]
#[must_use]
pub fn ran_no_rules(stdout: &[u8]) -> bool {
    String::from_utf8_lossy(stdout).contains(NO_RULES)
}

#[inline]
pub fn parse_scalafix(
    stdout: &[u8],
    stderr: &[u8],
    status: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stdout)?;
    let Some(code) = status else {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} (killed)", code_name(None)),
        ));
    };
    if text.contains(NO_RULES) {
        return Err(ParseError::shape(
            TOOL,
            "no rules requested; set rules in the Scalafix config",
        ));
    }
    if code & !(TEST_ERROR | LINT_ERROR) != 0i32 {
        return Err(failure(code, text, stderr));
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut findings = Vec::new();
    let mut patches = 0usize;
    let mut errors = 0usize;
    let mut index = 0;
    while let Some(&line) = lines.get(index) {
        index += 1;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(lint) = lint_header(line) {
            let item = lint_finding(&lines, &mut index, &lint, line, files)?;
            if lint.severity == ToolSeverity::Error {
                errors += 1usize;
            }
            findings.push(item);
            continue;
        }
        if let (Some(path), Some(next)) = (line.strip_prefix("--- "), lines.get(index))
            && next.starts_with("+++ ")
        {
            patches += diff_findings(&lines, &mut index, path, files, &mut findings)?;
            continue;
        }
        return Err(ParseError::shape(
            TOOL,
            format!("unrecognized line: {}", line.trim()),
        ));
    }
    if (code & TEST_ERROR != 0i32) != (patches > 0usize) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {code} disagrees with {patches} reported rewrites"),
        ));
    }
    if (code & LINT_ERROR != 0i32) != (errors > 0usize) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {code} disagrees with {errors} reported lint errors"),
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/s/app/V.scala";

    const LINT: &str = "/s/app/V.scala:3:3: error: [DisableSyntax.var] mutable state should be avoided\n  var x = 1\n  ^^^\n/s/app/V.scala:4:19: warning: [DisableSyntax.null] null should be avoided, consider using Option instead\n  val y: String = null\n                  ^^^^\n";

    const DIFF: &str = "--- /s/app/V.scala\n+++ <expected fix>\n@@ -3,5 +3,5 @@\n \n object Helper {\n   def suffix(): String = \" world\"\n-  def n = List(1)\n+  def n: List[Int] = List(1)\n }\n";

    fn parse(out: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_scalafix(out.as_bytes(), b"", Some(code), &[FILE])
    }

    #[test]
    fn lint_errors_and_warnings_carry_rule_severity_and_span() {
        let findings = parse(LINT, 64).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, FILE);
        assert_eq!(findings[0].finding.rule_id, "DisableSyntax.var");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 3, column: 3 }
        );
        assert_eq!(
            findings[0].finding.end,
            Some(TextPosition { line: 3, column: 6 })
        );
        assert_eq!(findings[1].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            findings[1].finding.message,
            "null should be avoided, consider using Option instead"
        );
    }

    #[test]
    fn multi_line_lint_messages_keep_every_line_and_the_span() {
        let out = "/s/app/V.scala:3:3: error: [DisableSyntax.regex] first line\n  second line\n  third line\n  var x = 1\n  ^^^\n/s/app/V.scala:4:3: warning: [DisableSyntax.null] null\n  val y = null\n  ^^^^\n";
        let findings = parse(out, 64).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(
            findings[0].finding.message,
            "first line\nsecond line\nthird line"
        );
        assert_eq!(
            findings[0].finding.end,
            Some(TextPosition { line: 3, column: 6 })
        );
        assert_eq!(findings[1].finding.message, "null");
    }

    #[test]
    fn a_lint_without_a_position_is_on_the_first_file() {
        let findings = parse("error: [DisableSyntax] no source\n", 64).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, FILE);
        assert_eq!(findings[0].finding.rule_id, "DisableSyntax");
        assert_eq!(findings[0].finding.message, "no source");
    }

    #[test]
    fn warnings_alone_pass_with_exit_zero() {
        let out = "/s/app/V.scala:4:19: info: [DisableSyntax.null] null\n  val y = null\n          ^^^^\n";
        let findings = parse(out, 0).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Info);
        let actual = parse("", 0).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn rewrites_report_the_changed_lines() {
        let findings = parse(DIFF, 32).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "Patch");
        assert_eq!(findings[0].finding.start.line, 6);
        assert_eq!(findings[0].finding.end.map(|end| end.line), Some(6));
    }

    #[test]
    fn rewrites_and_lint_errors_can_share_one_run() {
        let both = format!("{LINT}{DIFF}");
        let findings = parse(&both, 96).expect("parsed");
        assert_eq!(findings.len(), 3);
    }

    #[test]
    fn runtime_failures_are_never_clean() {
        for (code, name) in [
            (1i32, "unexpected error"),
            (2i32, "parse error"),
            (4i32, "command line error"),
            (8i32, "SemanticDB not found"),
            (16i32, "stale SemanticDB"),
            (128i32, "no files to check"),
        ] {
            let err =
                parse("error: SemanticDB not found: app/V.scala\n", code).expect_err("failure");
            assert!(err.to_string().contains(name), "{err}");
            assert!(
                err.to_string()
                    .contains("SemanticDB not found: app/V.scala")
            );
        }
        assert!(parse("", 8 | 32).err().is_some());
        assert!(parse_scalafix(b"", b"", None, &[FILE]).err().is_some());
    }

    #[test]
    fn stderr_text_names_the_failure() {
        let err = parse_scalafix(b"", b"Exception in thread main\n", Some(1i32), &[FILE])
            .expect_err("failure");
        assert!(err.to_string().contains("Exception in thread main"));
    }

    #[test]
    fn an_empty_rule_set_is_not_a_clean_run() {
        for code in [0i32, 256i32] {
            let err = parse("No rules requested to run\n", code).expect_err("no rules");
            assert!(err.to_string().contains("set rules"), "{err}");
        }
    }

    #[test]
    fn inconsistent_output_is_rejected() {
        assert!(parse(DIFF, 0).err().is_some());
        assert!(parse("", 32).err().is_some());
        assert!(parse(LINT, 0).err().is_some());
        assert!(parse("", 64).err().is_some());
        assert!(parse(DIFF, 64).err().is_some());
    }

    #[test]
    fn unknown_files_and_noise_are_rejected() {
        let other = LINT.replace("/s/app/V.scala", "/s/app/Other.scala");
        assert!(parse(&other, 64).err().is_some());
        assert!(parse("surprise\n", 0).err().is_some());
        assert!(
            parse(
                "--- /s/app/V.scala\n+++ <expected fix>\n@@ -1 +1 @@\n-a\n",
                32
            )
            .err()
            .is_some()
        );
        assert!(
            parse_scalafix(&[0xff], b"", Some(0i32), &[FILE])
                .err()
                .is_some()
        );
    }

    #[test]
    fn insertions_anchor_on_the_previous_line() {
        let out = "--- /s/app/V.scala\n+++ <expected fix>\n@@ -2,2 +2,3 @@\n a\n+inserted\n b\n";
        let findings = parse(out, 32).expect("parsed");
        assert_eq!(findings[0].finding.start.line, 2);
    }
}
