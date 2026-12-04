//! Parser for topiary output.

use super::common::{
    FileFinding, ParseError, as_text, check_output_size, code_name, known_native, unformatted_at,
};
use crate::ColumnEncoding;

const TOOL: &str = "topiary";

/// Parses topiary.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_topiary(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    check_output_size(TOOL, stdout)?;
    let out = as_text(TOOL, stdout)?;
    let mut dirty: Vec<&str> = Vec::new();
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let file = known_native(TOOL, files, line)?;
        if !dirty.contains(&file) {
            dirty.push(file);
        }
    }
    let want = if dirty.is_empty() {
        Some(0_i32)
    } else {
        Some(1_i32)
    };
    if code != want {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "unexpected exit {} with {} unformatted files",
                code_name(code),
                dirty.len()
            ),
        ));
    }
    Ok(dirty
        .into_iter()
        .map(|file| unformatted_at(TOOL, file, 1, 1, ColumnEncoding::Scalars))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 3] = ["/w/a.ml", "/w/b.ml", "/w/sp ace/c.ml"];

    #[test]
    fn clean_run_has_no_findings() {
        let actual = parse_topiary(b"", Some(0_i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn unformatted_files_are_reported_by_name() {
        let findings =
            parse_topiary(b"/w/a.ml\n/w/sp ace/c.ml\n", Some(1_i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/w/a.ml");
        assert_eq!(findings[0].finding.start.line, 1);
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(findings[1].file, "/w/sp ace/c.ml");
    }

    #[test]
    fn a_path_the_run_did_not_name_is_an_error() {
        assert!(
            parse_topiary(b"/w/other.ml\n", Some(1_i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn exit_codes_that_disagree_with_the_output_are_errors() {
        assert!(parse_topiary(b"", Some(2_i32), &FILES).err().is_some());
        assert!(
            parse_topiary(b"/w/a.ml\n", Some(2_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_topiary(b"", Some(1_i32), &FILES).err().is_some());
        assert!(
            parse_topiary(b"/w/a.ml\n", Some(0_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_topiary(b"", None, &FILES).err().is_some());
        assert!(parse_topiary(&[0xff], Some(0_i32), &FILES).err().is_some());
    }
}
