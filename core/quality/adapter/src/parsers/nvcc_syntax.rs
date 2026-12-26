use super::clang_syntax::{Includes, diagnostic, locate, split_rule};
use super::common::{
    FileFinding, ParseError, as_text, checked_source, finding, lines, require_error,
};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "nvcc_syntax";

fn edg_diagnostic(line: &str) -> Option<(&str, u64, Option<ToolSeverity>, String, &str)> {
    let mut from = 0;
    while let Some(offset) = line.get(from..).and_then(|tail| tail.find("): ")) {
        let end = from + offset;
        from = end + 1;
        let Some((file, number)) = line.get(..end).and_then(|head| head.rsplit_once('(')) else {
            continue;
        };
        let Ok(line_no) = number.parse::<u64>() else {
            continue;
        };
        let rest = line.get(end + 3..)?;
        let (word, severity) = [
            ("catastrophic error", Some(ToolSeverity::Error)),
            ("error", Some(ToolSeverity::Error)),
            ("warning", Some(ToolSeverity::Warning)),
            ("remark", None),
            ("note", None),
        ]
        .into_iter()
        .find(|&(word, _)| {
            rest.strip_prefix(word)
                .is_some_and(|tail| tail.starts_with(':') || tail.starts_with(" #"))
        })?;
        let tail = rest.get(word.len()..)?;
        let (rule, message) = match tail.strip_prefix(" #") {
            Some(tail) => {
                let (rule, message) = tail.split_once(": ")?;
                (rule.to_owned(), message)
            }
            None => (String::new(), tail.strip_prefix(": ")?),
        };
        return Some((file, line_no, severity, rule, message));
    }
    None
}

fn is_noise(line: &str) -> bool {
    line.starts_with("Remark: The warnings can be suppressed")
        || (line.contains(" detected in the compilation of ")
            && (line.ends_with('.') || line.ends_with('"') || line.ends_with('\''))
            && line.split_whitespace().nth(1).is_some_and(|word| {
                word == "error" || word == "errors" || word == "warning" || word == "warnings"
            }))
}

#[inline]
pub fn parse_nvcc_syntax(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings: Vec<FileFinding> = Vec::new();
    let mut includes = Includes::default();
    let mut push = |file: &str, line_no: u64, rule: String, message: String, severity| {
        let candidate = finding(
            TOOL,
            file,
            rule,
            message,
            severity,
            TextPosition {
                line: line_no,
                column: 1,
            },
            ColumnEncoding::Scalars,
        );
        if !findings.contains(&candidate) {
            findings.push(candidate);
        }
    };
    for line in lines(TOOL, stderr)? {
        if is_noise(line) || includes.read(line) {
            continue;
        }
        if let Some((file, line_no, level, rule, message)) = edg_diagnostic(line) {
            let Some(severity) = level else {
                continue;
            };
            if let Some(checked) = checked_source(files, file) {
                push(checked, line_no, rule, message.trim().to_owned(), severity);
            }
            continue;
        }
        let Some((path, row, column, level, text)) = diagnostic(line) else {
            continue;
        };
        let included_from = includes.of(path);
        let Some(severity) = level else {
            continue;
        };
        let Some((located_file, located_line, _, located_message)) =
            locate(path, row, column, text, included_from, files)
        else {
            continue;
        };
        let (message, rule) = split_rule(&located_message);
        push(located_file, located_line, rule, message, severity);
    }
    require_error(TOOL, &findings, code, as_text(TOOL, stderr)?)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "cuda/a.cu";

    fn parse(text: &str, code: i32) -> Result<Vec<FileFinding>, ParseError> {
        parse_nvcc_syntax(text.as_bytes(), Some(code), &[FILE])
    }

    #[test]
    fn reports_an_edg_error_and_a_numbered_warning() {
        let text = "cuda/a.cu(7): error: identifier \"x\" is undefined\n    int y = x;\n            ^\n\ncuda/a.cu(3): warning #177-D: variable \"y\" was declared but never referenced\n\nRemark: The warnings can be suppressed with \"-diag-suppress <warning-number>\"\n\n1 error detected in the compilation of \"cuda/a.cu\".\n";
        let found = parse(text, 1).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.message, "identifier \"x\" is undefined");
        assert_eq!(found[0].finding.start.line, 7);
        assert!(matches!(found[0].finding.severity, ToolSeverity::Error));
        assert_eq!(found[1].finding.rule_id, "177-D");
        assert!(matches!(found[1].finding.severity, ToolSeverity::Warning));
    }

    #[test]
    fn duplicates_across_architectures_collapse() {
        let line =
            "cuda/a.cu(3): warning #177-D: variable \"y\" was declared but never referenced\n";
        let found = parse(&line.repeat(3), 0).expect("parsed");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn host_preprocessor_errors_are_located() {
        let text = "cuda/a.cu:1:10: fatal error: 'missing.h' file not found\n";
        let found = parse(text, 1).expect("parsed");
        assert_eq!(found.len(), 1);
        assert!(matches!(found[0].finding.severity, ToolSeverity::Error));
    }

    #[test]
    fn a_failure_without_a_located_error_shows_the_output() {
        let warning =
            "cuda/a.cu(3): warning #177-D: variable \"y\" was declared but never referenced\n";
        for failure in [
            "nvcc fatal   : Unknown option '--bogus'",
            "ptxas /tmp/tmpxft_1.ptx, line 5; error   : bad",
        ] {
            for before in ["", warning] {
                let message = parse(&format!("{before}{failure}\n"), 1)
                    .expect_err("a failed run")
                    .to_string();
                assert!(message.contains(failure), "{message}");
            }
        }
        let actual = parse("", 0).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn a_header_in_the_target_set_is_reported() {
        let text = "cuda/b.cuh(2): error: expected a \";\"\n";
        let found =
            parse_nvcc_syntax(text.as_bytes(), Some(1i32), &[FILE, "cuda/b.cuh"]).expect("parsed");
        assert_eq!(found[0].file, "cuda/b.cuh");
    }

    #[test]
    fn a_foreign_header_is_dropped_and_fails_closed() {
        let text = "other/c.cuh(2): error: boom\n";
        assert!(parse(text, 1).err().is_some());
        let warned = parse(text.replace("error", "warning").as_str(), 0).expect("parsed");
        assert!(warned.is_empty(), "{warned:?}");
    }

    #[test]
    fn nvcc_on_windows_names_checked_files_by_execroot_and_relativized_paths() {
        const DIRTY: &str = "core/quality/testdata/nvcc_syntax/dirty.cu";
        const TWO_ARCHS: &str = "core/quality/testdata/nvcc_syntax/two_archs.cu";
        for (line, expected) in [
            (
                r#"D:\bz\rogjiast\execroot\_main\core\quality\testdata\nvcc_syntax\dirty.cu(7): error: calling a __host__ function("_NV_ANON_NAMESPACE::host_only()") from a __global__ function("dirty_kernel") is not allowed"#,
                Some((
                    DIRTY,
                    7,
                    "",
                    r#"calling a __host__ function("_NV_ANON_NAMESPACE::host_only()") from a __global__ function("dirty_kernel") is not allowed"#,
                )),
            ),
            (
                r#"D:\bz\rogjiast\execroot\_main\core\quality\testdata\nvcc_syntax\dirty.cu(7): error: identifier "_NV_ANON_NAMESPACE::host_only" is undefined in device code"#,
                Some((
                    DIRTY,
                    7,
                    "",
                    r#"identifier "_NV_ANON_NAMESPACE::host_only" is undefined in device code"#,
                )),
            ),
            (
                r#"D:\bz\rogjiast\execroot\_main\core\quality\testdata\nvcc_syntax\two_archs.cu(4): error #177-D: variable "unused" was declared but never referenced"#,
                Some((
                    TWO_ARCHS,
                    4,
                    "177-D",
                    r#"variable "unused" was declared but never referenced"#,
                )),
            ),
            (
                r#"core/quality/testdata/nvcc_syntax/dirty.cu(7): error: identifier "_NV_ANON_NAMESPACE::host_only" is undefined in device code"#,
                Some((
                    DIRTY,
                    7,
                    "",
                    r#"identifier "_NV_ANON_NAMESPACE::host_only" is undefined in device code"#,
                )),
            ),
            (
                r#"core/quality/testdata/nvcc_syntax/two_archs.cu(4): error #177-D: variable "unused" was declared but never referenced"#,
                Some((
                    TWO_ARCHS,
                    4,
                    "177-D",
                    r#"variable "unused" was declared but never referenced"#,
                )),
            ),
            (
                r#"external/cuda/core/quality/testdata/nvcc_syntax/dirty.cu(7): error: identifier "x" is undefined"#,
                None,
            ),
            (
                r#"D:\bz\rogjiast\execroot\_main\external\cuda\core\quality\testdata\nvcc_syntax\dirty.cu(7): error: identifier "x" is undefined"#,
                None,
            ),
            (
                r#"C:\sdk\core\quality\testdata\nvcc_syntax\dirty.cu(7): error: identifier "x" is undefined"#,
                None,
            ),
        ] {
            let parsed = parse_nvcc_syntax(
                format!("dirty.cu\r\n{line}\r\n").as_bytes(),
                Some(1i32),
                &[DIRTY, TWO_ARCHS],
            );
            let Some((file, line_no, rule, message)) = expected else {
                assert!(parsed.is_err(), "{line}: {parsed:?}");
                continue;
            };
            let found = parsed.expect(line);
            assert_eq!(found.len(), 1, "{line}");
            assert_eq!(found[0].file, file);
            assert_eq!(found[0].finding.start.line, line_no);
            assert_eq!(found[0].finding.rule_id, rule);
            assert_eq!(found[0].finding.message, message);
        }
    }

    #[test]
    fn a_clang_include_chain_maps_to_the_including_unit() {
        let text = "In file included from cuda/a.cu:4:\n./dep/b.h:2:5: error: boom\n";
        let found = parse(text, 1).expect("parsed");
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.start.line, 4);
        assert!(found[0].finding.message.starts_with("dep/b.h:2:5: "));
    }

    #[test]
    fn non_utf8_input_is_an_error() {
        assert!(
            parse_nvcc_syntax(&[0xff], Some(1i32), &[FILE])
                .err()
                .is_some()
        );
    }
}
