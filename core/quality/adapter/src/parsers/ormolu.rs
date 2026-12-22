use super::common::{
    FileFinding, ParseError, as_text, code_name, excerpt, finding, known_native, unformatted_at,
};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "ormolu";

const OUTPUT_FAULTS: &[&str] = &[
    "AST of input and AST of formatted code differ.",
    "Formatting is not idempotent.",
    "The comments of the output do not correspond to the comments of",
];

const ADVICE: &str = "Please, consider reporting the bug.";

struct Block<'input> {
    body: Vec<&'input str>,
    file: &'input str,
    start: Option<TextPosition>,
}

#[inline]
pub fn parse_ormolu(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let err = as_text(TOOL, stderr)?;
    if !out.trim().is_empty() {
        return Err(ParseError::shape(TOOL, "unexpected stdout"));
    }
    if code == Some(0i32) {
        return if err.trim().is_empty() {
            Ok(Vec::new())
        } else {
            Err(ParseError::shape(TOOL, "exit 0 with output"))
        };
    }
    let findings: Vec<FileFinding> = blocks(err, files)?.iter().map(reported).collect();
    let explained = match code {
        Some(100i32) => !findings.is_empty(),
        Some(_) => findings
            .iter()
            .any(|entry| entry.finding.severity == ToolSeverity::Error),
        None => false,
    };
    if !explained {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} is not explained by the output: {}",
                code_name(code),
                excerpt(err)
            ),
        ));
    }
    Ok(findings)
}

fn blocks<'input>(
    stderr: &'input str,
    files: &[&'input str],
) -> Result<Vec<Block<'input>>, ParseError> {
    let mut found: Vec<Block<'input>> = Vec::new();
    for line in stderr.lines().map(str::trim_end) {
        if line.is_empty() {
            continue;
        }
        if let Some((file, start)) = locate(line, files) {
            found.push(Block {
                body: Vec::new(),
                file,
                start: Some(start),
            });
        } else if let Ok(file) = known_native(TOOL, files, line) {
            found.push(Block {
                body: Vec::new(),
                file,
                start: None,
            });
        } else if let Some(open) = found
            .last_mut()
            .filter(|open| open.start.is_some() || line.starts_with(['@', ' ', '+', '-']))
        {
            open.body.push(line.trim());
        } else {
            return Err(ParseError::shape(
                TOOL,
                format!("unrecognised output: {}", excerpt(stderr)),
            ));
        }
    }
    Ok(found)
}

fn reported(block: &Block<'_>) -> FileFinding {
    let body = block.body.iter().copied();
    let message: Vec<&str> = if block.start.is_some() {
        body.collect()
    } else {
        body.skip_while(|line| !OUTPUT_FAULTS.contains(line))
            .take_while(|line| *line != ADVICE)
            .collect()
    };
    if block.start.is_none() && message.is_empty() {
        return unformatted_at(TOOL, block.file, 1, 1, ColumnEncoding::Scalars);
    }
    finding(
        TOOL,
        block.file,
        String::new(),
        if message.is_empty() {
            "ormolu failed".to_owned()
        } else {
            message.join(" ")
        },
        ToolSeverity::Error,
        block.start.unwrap_or(TextPosition { line: 1, column: 1 }),
        ColumnEncoding::ScalarsTabs { width: 8 },
    )
}

fn locate<'input>(line: &str, files: &[&'input str]) -> Option<(&'input str, TextPosition)> {
    let file = files.iter().find(|file| {
        line.strip_prefix(**file)
            .is_some_and(|rest| rest.starts_with(':'))
    })?;
    let rest = line.strip_prefix(*file)?.strip_prefix(':')?;
    let (row, column) = if let Some(span) = rest.strip_prefix('(') {
        let (row, after) = span.split_once(',')?;
        (row, after.split(')').next()?)
    } else {
        let mut parts = rest.split(':');
        let row = parts.next()?;
        (row, parts.next()?.split(['-', ' ']).next()?)
    };
    let start = TextPosition {
        line: row.parse::<u64>().ok()?.max(1),
        column: column.parse::<u64>().ok()?.max(1),
    };
    Some((file, start))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.hs", "/s/b.hs"];
    const DIRTY: &str = "/s/a.hs\n@@ -1,4 +1,5 @@\n  module B where\n- main::IO()\n- main   =   putStrLn    \"h\u{e9}llo\"\n\n+ main :: IO ()\n+ main = putStrLn \"h\u{e9}llo\"\n+\n";
    const BROKEN: &str = "/s/b.hs:2:8\n  The GHC parser (in Haddock mode) failed:\n  [GHC-58481] parse error on input `='\n";

    #[test]
    fn ormolu_clean_is_empty() {
        let actual = parse_ormolu(b"", b"", Some(0i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn ormolu_reports_an_unformatted_file_with_a_non_ascii_diff() {
        let findings = parse_ormolu(b"", DIRTY.as_bytes(), Some(100i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/a.hs");
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn ormolu_locates_a_parse_error() {
        let findings = parse_ormolu(b"", BROKEN.as_bytes(), Some(3i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/b.hs");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[0].finding.start.line, 2);
        assert_eq!(findings[0].finding.start.column, 8);
        assert!(findings[0].finding.message.contains("parse error"));
    }

    #[test]
    fn ormolu_counts_a_tab_as_eight_columns() {
        let findings = parse_ormolu(b"", BROKEN.as_bytes(), Some(3i32), &FILES).expect("ok");
        let encoding = findings[0].finding.encoding;
        assert_eq!(encoding, ColumnEncoding::ScalarsTabs { width: 8 });
        assert_eq!(
            crate::line_col_to_byte("\tx = undefinedVar", 1, 9, encoding),
            Some(1)
        );
    }

    #[test]
    fn ormolu_locates_a_multi_line_span_at_its_start() {
        let spanned =
            "/s/b.hs:(2,8)-(3,4): error:\n  The GHC parser failed:\n  parse error on input `='\n";
        let findings = parse_ormolu(b"", spanned.as_bytes(), Some(3i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/b.hs");
        assert_eq!(findings[0].finding.start.line, 2);
        assert_eq!(findings[0].finding.start.column, 8);
        assert!(findings[0].finding.message.contains("parse error"));
    }

    #[test]
    fn ormolu_rejects_a_malformed_span() {
        for broken in [
            "/s/b.hs:(2)-(3,4): error:\n  x\n",
            "/s/b.hs:(2,x): error:\n  x\n",
        ] {
            assert!(
                parse_ormolu(b"", broken.as_bytes(), Some(3i32), &FILES)
                    .err()
                    .is_some(),
                "{broken}"
            );
        }
    }

    #[test]
    fn ormolu_reports_what_it_did_to_every_file() {
        const DIFF: &str = "@@ -1,2 +1,2 @@\n  module A where\n- a   = 1\n+ a = 1\n\n";
        const REPORT: &str =
            "  Please, consider reporting the bug.\n  To format anyway, use --unsafe.\n";
        for (code, stderr, want) in [
            (
                5i32,
                format!(
                    "/s/a.hs\n{DIFF}  AST of input and AST of formatted code differ.\n    at /s/a.hs:2:1-5\n{REPORT}"
                ),
                Some(vec![(
                    "/s/a.hs",
                    "AST of input and AST of formatted code differ. at /s/a.hs:2:1-5",
                )]),
            ),
            (
                6i32,
                format!("/s/a.hs\n{DIFF}  Formatting is not idempotent.\n  {ADVICE}\n"),
                Some(vec![("/s/a.hs", "Formatting is not idempotent.")]),
            ),
            (
                11i32,
                format!(
                    "/s/a.hs\n  Comment missing in the output: -- x\n\n  The comments of the output do not correspond to the comments of\n  the input.\n{REPORT}"
                ),
                Some(vec![(
                    "/s/a.hs",
                    "The comments of the output do not correspond to the comments of the input.",
                )]),
            ),
            (
                102i32,
                format!("{BROKEN}/s/a.hs\n{DIFF}"),
                Some(vec![
                    (
                        "/s/b.hs",
                        "The GHC parser (in Haddock mode) failed: [GHC-58481] parse error on input `='",
                    ),
                    ("/s/a.hs", "file is not formatted"),
                ]),
            ),
            (102i32, format!("/s/a.hs\n{DIFF}"), None),
            (
                7i32,
                "The following GHC options were not recognized:\n  -XNope\n".to_owned(),
                None,
            ),
            (100i32, format!("/s/a.hs\n{DIFF}/s/other.hs\n{DIFF}"), None),
        ] {
            let found = parse_ormolu(b"", stderr.as_bytes(), Some(code), &FILES).ok();
            let seen = found.as_ref().map(|all| {
                all.iter()
                    .map(|entry| (entry.file.as_str(), entry.finding.message.as_str()))
                    .collect::<Vec<_>>()
            });
            assert_eq!(seen, want, "{stderr}");
        }
    }

    #[test]
    fn ormolu_never_reports_a_failure_as_clean() {
        assert!(parse_ormolu(b"", b"", Some(100i32), &FILES).err().is_some());
        assert!(parse_ormolu(b"", b"", Some(3i32), &FILES).err().is_some());
        assert!(parse_ormolu(b"", b"", Some(102i32), &FILES).err().is_some());
        assert!(parse_ormolu(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse_ormolu(b"", b"boom\n", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"", b"warning\n", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"x\n", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"", b"/s/other.hs\n@@\n", Some(100i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"", &[0xff], Some(100i32), &FILES)
                .err()
                .is_some()
        );
    }
}
