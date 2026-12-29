use super::common::{FileFinding, ParseError, as_text, prefixed, require_error};
use super::zig_ast_check::zig_errors;

const TOOL: &str = "zig";
const EXEC_ROOT: &str = "/proc/self/cwd/";

#[inline]
pub fn parse_zig_compile(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text: String = as_text(TOOL, output)?
        .split_inclusive('\n')
        .map(|line| line.strip_prefix(EXEC_ROOT).unwrap_or(line))
        .collect();
    let errors = zig_errors(TOOL, text.as_bytes(), files, "compile")?;
    for line in text.lines() {
        if line.contains(": error:") && prefixed(line, files).is_none() {
            let path = line.split(':').next().unwrap_or(line);
            return Err(ParseError::UnknownFile {
                path: path.to_owned(),
                tool: TOOL,
            });
        }
    }
    if code == Some(0i32) && !errors.is_empty() {
        return Err(ParseError::shape(
            TOOL,
            "exit 0 with error diagnostics (want 1)",
        ));
    }
    require_error(TOOL, &errors, code, &text)?;
    Ok(errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 1] = ["zig/a.zig"];

    #[test]
    fn clean_run_has_no_findings() {
        let actual = parse_zig_compile(b"", Some(0i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn semantic_errors_are_reported_and_notes_skipped() {
        let err = "zig/a.zig:4:21: error: expected type 'i32', found '*const [5:0]u8'\n    const x: i32 = \"hello\";\n                    ^~~~~~~\nzig/a.zig:3:5: note: declared here\nreferenced by:\n    main: zig/a.zig:9:1\n";
        let found = parse_zig_compile(err.as_bytes(), Some(1i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "zig/a.zig");
        assert_eq!(found[0].finding.rule_id, "compile");
        assert_eq!(found[0].finding.start.line, 4);
        assert_eq!(found[0].finding.start.column, 21);
    }

    #[test]
    fn a_file_named_below_the_execution_root_is_a_checked_file() {
        let err = "/proc/self/cwd/zig/a.zig:4:21: error: bad\n";
        let found = parse_zig_compile(err.as_bytes(), Some(1i32), &FILES).expect("parsed");
        assert_eq!(found[0].file, "zig/a.zig");
        assert_eq!(found[0].finding.start.line, 4);
    }

    #[test]
    fn failures_are_errors() {
        assert!(parse_zig_compile(b"", Some(1i32), &FILES).err().is_some());
        assert!(
            parse_zig_compile(b"error: unable to find zig lib\n", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_zig_compile(b"zig/a.zig:1:1: error: bad\n", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_zig_compile(b"", None, &FILES).err().is_some());
    }

    #[test]
    fn an_error_in_a_foreign_file_is_rejected() {
        let err = "zig/gen.zig:2:3: error: bad\nzig/a.zig:1:1: error: also bad\n";
        let error = parse_zig_compile(err.as_bytes(), Some(1i32), &FILES).expect_err("foreign");
        assert!(error.to_string().contains("zig/gen.zig"), "{error}");
    }
}
