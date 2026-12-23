use super::common::{FileFinding, ParseError, as_text, finding, lines, require_error};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "msvc_syntax";

const SEVERITIES: [(&str, Option<ToolSeverity>); 4] = [
    ("fatal error", Some(ToolSeverity::Error)),
    ("error", Some(ToolSeverity::Error)),
    ("warning", Some(ToolSeverity::Warning)),
    ("note", None),
];

struct Diagnostic<'input> {
    code: &'input str,
    file: &'input str,
    message: &'input str,
    position: Option<(u64, u64)>,
    severity: Option<ToolSeverity>,
}

fn location(head: &str) -> Option<(&str, Option<(u64, u64)>)> {
    let trimmed = head.trim_end();
    let Some(inner) = trimmed.strip_suffix(')') else {
        return Some((trimmed, None));
    };
    let Some((file, numbers)) = inner.rsplit_once('(') else {
        return Some((trimmed, None));
    };
    let (line, column) = numbers.split_once(',').unwrap_or((numbers, "1"));
    Some((file, Some((line.parse().ok()?, column.parse().ok()?))))
}

fn severity_and_code(tail: &str) -> Option<(Option<ToolSeverity>, &str, &str)> {
    let (rest, severity) = SEVERITIES.iter().find_map(|pair| {
        let word = &pair.0;
        let severity = &pair.1;
        tail.strip_prefix(word)
            .filter(|rest| rest.starts_with(':') || rest.starts_with(' '))
            .map(|rest| (rest, severity))
    })?;
    if let Some(message) = rest.strip_prefix(": ") {
        return Some((*severity, "", message));
    }
    let spaced = rest.strip_prefix(' ')?;
    let (code, message) = spaced.split_once(':')?;
    let name = code.trim_end();
    let letters = name.chars().take_while(char::is_ascii_uppercase).count();
    let digits = name.get(letters..)?;
    if letters == 0 || digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some((*severity, name, message.trim_start()))
}

fn diagnostic(line: &str) -> Option<Diagnostic<'_>> {
    let mut from = 0;
    while let Some(offset) = line.get(from..).and_then(|rest| rest.find(": ")) {
        let at = from + offset;
        from = at + 1;
        let Some((severity, code, message)) = line.get(at + 2..).and_then(severity_and_code) else {
            continue;
        };
        let (file, position) = location(line.get(..at)?)?;
        return Some(Diagnostic {
            code,
            file,
            message,
            position,
            severity,
        });
    }
    None
}

fn checked<'input>(file: &str, files: &[&'input str]) -> Option<&'input str> {
    let normalized = file.replace('\\', "/");
    let relative = normalized.strip_prefix("./").unwrap_or(&normalized);
    files
        .iter()
        .copied()
        .find(|candidate| relative == *candidate || relative.ends_with(&format!("/{candidate}")))
}

#[inline]
pub fn parse_msvc_syntax(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = Vec::new();
    for line in lines(TOOL, stdout)? {
        let Some(found) = diagnostic(line) else {
            continue;
        };
        let Some(severity) = found.severity else {
            continue;
        };
        let (file, (line_no, column)) = if let Some(position) = found.position {
            let Some(file) = checked(found.file, files) else {
                continue;
            };
            (file, position)
        } else {
            let Some(file) = files.first().copied() else {
                continue;
            };
            (file, (0, 0))
        };
        findings.push(finding(
            TOOL,
            file,
            found.code.to_owned(),
            found.message.trim().to_owned(),
            severity,
            TextPosition {
                line: line_no,
                column,
            },
            ColumnEncoding::Scalars,
        ));
    }
    require_error(TOOL, &findings, code, as_text(TOOL, stdout)?)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "src/a.cpp";

    fn parse(text: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_msvc_syntax(text.as_bytes(), Some(code), &[FILE])
    }

    #[test]
    fn reports_an_error_with_line_column_and_code() {
        let text = "a.cpp\nC:\\src\\src\\a.cpp(12,5): error C2065: 'x': undeclared identifier\n";
        let found = parse(text, 2).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.rule_id, "C2065");
        assert_eq!(found[0].finding.message, "'x': undeclared identifier");
        assert_eq!(found[0].finding.start.line, 12);
        assert_eq!(found[0].finding.start.column, 5);
        assert!(matches!(found[0].finding.severity, ToolSeverity::Error));
    }

    #[test]
    fn reports_a_warning_with_only_a_line() {
        let text =
            "src\\a.cpp(7) : warning C4100: 'p': unreferenced parameter [C:\\b\\a.vcxproj]\n";
        let found = parse(text, 0).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "C4100");
        assert_eq!(found[0].finding.start.line, 7);
        assert_eq!(found[0].finding.start.column, 1);
        assert!(matches!(found[0].finding.severity, ToolSeverity::Warning));
    }

    #[test]
    fn reports_a_fatal_error() {
        let text = "src/a.cpp(1): fatal error C1083: Cannot open include file: 'x.h': No such file or directory\n";
        let found = parse(text, 2).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "C1083");
        assert!(
            found[0]
                .finding
                .message
                .starts_with("Cannot open include file: 'x.h'")
        );
    }

    #[test]
    fn clang_cl_diagnostics_have_no_code() {
        let text = "src/a.cpp(3,9): error: use of undeclared identifier 'y'\n";
        let found = parse(text, 1).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "");
        assert_eq!(found[0].finding.message, "use of undeclared identifier 'y'");
    }

    #[test]
    fn notes_and_continuation_lines_are_skipped() {
        let text = "src/a.cpp(4,1): error C2440: 'initializing': cannot convert\nsrc/a.cpp(4,1): note: types pointed to are unrelated\n        with\n        [\n            T=int\n        ]\n";
        let found = parse(text, 2).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "C2440");
    }

    #[test]
    fn a_linker_error_is_reported_at_the_first_file() {
        let text = "a.obj : error LNK2019: unresolved external symbol main\nLINK : fatal error LNK1104: cannot open file 'b.lib'\n";
        let found = parse(text, 2).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.rule_id, "LNK2019");
        assert_eq!(found[1].finding.rule_id, "LNK1104");
        assert_eq!(found[0].file, FILE);
    }

    #[test]
    fn a_foreign_file_is_dropped_and_fails_closed() {
        let text = "C:\\other\\c.h(2): error C2143: syntax error\n";
        let warned = format!("src/a.cpp(7): warning C4100: unused\n{text}");
        for failed in [text, &warned] {
            let message = parse(failed, 2).expect_err("a failed run").to_string();
            assert!(message.contains(text.trim()), "{message}");
        }
        let warnings = parse(&text.replace("error", "warning"), 0).expect("parsed");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn a_malformed_line_is_not_a_diagnostic() {
        let text =
            "src/a.cpp(x,y): error C2065: nope\nsrc/a.cpp(1,2): error 2065: nope\nerror C1: x\n";
        let actual = parse(text, 0).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(parse(text, 2).err().is_some());
    }

    #[test]
    fn a_tool_failure_without_a_diagnostic_fails_closed() {
        let text = "cl : Command line error D8021 : invalid numeric argument '/Wx'\n";
        assert!(parse(text, 2).err().is_some());
        let actual = parse("", 0).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn non_utf8_input_is_an_error() {
        assert!(
            parse_msvc_syntax(&[0xff], Some(1i32), &[FILE])
                .err()
                .is_some()
        );
    }
}
