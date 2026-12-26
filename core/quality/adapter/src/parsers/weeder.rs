use super::common::{
    FileFinding, ParseError, UnconfiguredPath, as_text, code_name, known_native, unconfigured_path,
};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "weeder";

const WEEDS_EXIT: i32 = 228;

const UNMATCHED_ROOT: &str = "no declaration matches roots entry";

fn weed(line: &str) -> Option<(&str, u64, u64, &str)> {
    let (_unit, rest) = line.split_once(": ")?;
    let (location, declaration) = rest.split_once(": ")?;
    let mut parts = location.rsplitn(3, ':');
    let column = parts.next()?.parse().ok()?;
    let line_number = parts.next()?.parse().ok()?;
    Some((parts.next()?, line_number, column, declaration.trim()))
}

fn checked<'input>(files: &[&'input str], path: &str) -> Result<Option<&'input str>, ParseError> {
    match (known_native(TOOL, files, path), unconfigured_path(path)) {
        (Ok(file), _) => Ok(Some(file)),
        (Err(_), UnconfiguredPath::BelowBin(below)) => {
            Ok(files.iter().copied().find(|file| *file == below))
        }
        (Err(error), UnconfiguredPath::Source(_)) => Err(error),
    }
}

#[inline]
pub fn parse_weeder(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stdout)?;
    if !matches!(code, Some(0i32 | WEEDS_EXIT)) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {}: {}",
                code_name(code),
                String::from_utf8_lossy(stderr).trim()
            ),
        ));
    }
    let mut findings = Vec::new();
    let mut weeds = 0usize;
    for line in text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with(UNMATCHED_ROOT))
    {
        let (path, line_number, column, message) = weed(line)
            .filter(|&(_, line_number, column, message)| {
                line_number > 0 && column > 0 && !message.is_empty()
            })
            .ok_or_else(|| ParseError::shape(TOOL, format!("unexpected line: {line}")))?;
        weeds += 1;
        let Some(file) = checked(files, path)? else {
            continue;
        };
        findings.push(FileFinding {
            file: file.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: "unused".to_owned(),
                message: format!("{message} is unused"),
                severity: ToolSeverity::Info,
                start: TextPosition {
                    line: line_number,
                    column,
                },
                end: None,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            },
        });
    }
    if (weeds == 0) != (code == Some(0i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} with {} weeds", code_name(code), weeds),
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/src/Lib.hs", "/s/src/Main.hs"];

    fn parse(stdout: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_weeder(stdout.as_bytes(), b"", Some(code), &FILES)
    }

    #[test]
    fn weeder_is_clean_on_empty_output_and_exit_zero() {
        let actual = parse("", 0).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn weeder_reports_an_unused_binding_as_info() {
        let findings =
            parse("lib-0.1-inplace: /s/src/Lib.hs:7:1: orphan\n", WEEDS_EXIT).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/src/Lib.hs");
        assert_eq!(findings[0].finding.tool_id, "weeder");
        assert_eq!(findings[0].finding.rule_id, "unused");
        assert_eq!(findings[0].finding.message, "orphan is unused");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Info);
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 7, column: 1 }
        );
    }

    #[test]
    fn weeder_ignores_unmatched_root_notices() {
        let out = "no declaration matches roots entry \"^Main\\\\.main$\"\n";
        let actual = parse(out, 0).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn weeder_leaves_out_weeds_of_unchecked_generated_modules() {
        let generated = "lib-0.1-inplace: bazel-out/k8-fastbuild/bin/lib/Version.hs:3:1: version\n";
        let weeds = format!("{generated}lib-0.1-inplace: /s/src/Lib.hs:7:1: orphan\n");
        let findings = parse(&weeds, WEEDS_EXIT).expect("parsed");
        let files: Vec<&str> = findings.iter().map(|found| found.file.as_str()).collect();
        assert_eq!(files, ["/s/src/Lib.hs"]);
        assert_eq!(parse(generated, WEEDS_EXIT), Ok(Vec::new()));
        let checked = parse_weeder(
            generated.as_bytes(),
            b"",
            Some(WEEDS_EXIT),
            &["lib/Version.hs"],
        )
        .expect("parsed");
        assert_eq!(checked[0].file, "lib/Version.hs");
    }

    #[test]
    fn weeder_fails_closed() {
        let weed = "lib-0.1-inplace: /s/src/Lib.hs:7:1: orphan\n";
        assert!(parse(weed, 0).err().is_some());
        assert!(parse("", WEEDS_EXIT).err().is_some());
        assert!(parse("", 1).err().is_some());
        assert!(parse_weeder(b"", b"", None, &FILES).err().is_some());
        assert!(parse("not a weed\n", WEEDS_EXIT).err().is_some());
        assert!(
            parse("u: /s/src/Lib.hs:0:1: x\n", WEEDS_EXIT)
                .err()
                .is_some()
        );
        assert!(
            parse("u: /s/src/Other.hs:7:1: x\n", WEEDS_EXIT)
                .err()
                .is_some()
        );
        assert!(
            parse_weeder(&[0xff, 0xfe], b"", Some(WEEDS_EXIT), &FILES)
                .err()
                .is_some()
        );
    }
}
