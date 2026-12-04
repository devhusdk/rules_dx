use super::clang_syntax::{diagnostic, include_entry, split_rule};
use super::{FileFinding, ParseError, finding, lines, missing, require_findings};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

fn is_count_trailer(line: &str) -> bool {
    let line = line.trim_end();
    let Some((counts, rest)) = line.split_once(" generated") else {
        return false;
    };
    let target_ok = rest == "."
        || rest
            .strip_prefix(" when compiling for ")
            .and_then(|target| target.strip_suffix('.'))
            .is_some_and(|target| !target.is_empty() && !target.contains(char::is_whitespace));
    let numbered = |word: Option<&str>| word.is_some_and(|w| w.parse::<u64>().is_ok());
    let kind =
        |word: Option<&str>| matches!(word, Some("warning" | "warnings" | "error" | "errors"));
    target_ok
        && counts.split(" and ").all(|part| {
            let mut words = part.split_whitespace();
            numbered(words.next()) && kind(words.next()) && words.next().is_none()
        })
}

const ESCALATED: &str = ",-warnings-as-errors";

fn is_driver_diagnostic(line: &str, prefix: &str, escalated: bool) -> bool {
    line.strip_prefix(prefix)
        .map(split_rule)
        .is_some_and(|(message, rule)| {
            let name = rule.strip_suffix(ESCALATED);
            let diagnostic = name.unwrap_or(&rule).starts_with("clang-diagnostic-");
            !message.is_empty() && diagnostic && name.is_some() == escalated
        })
}

fn is_error_limit(line: &str) -> bool {
    line.strip_prefix("error: ").map(split_rule)
        == Some((
            "too many errors emitted, stopping now".to_owned(),
            "clang-diagnostic-error".to_owned(),
        ))
}

fn is_driver_warning(line: &str) -> bool {
    is_driver_diagnostic(line, "warning: ", false)
}

fn is_escalated_driver_warning(line: &str) -> bool {
    is_driver_diagnostic(line, "error: ", true)
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || path.get(1..3).is_some_and(|s| s == ":\\" || s == ":/")
}

fn checked_file<'a>(files: &[&'a str], path: &str) -> Option<&'a str> {
    if let Some(file) = files.iter().copied().find(|f| *f == path) {
        return Some(file);
    }
    if !is_absolute(path) {
        return None;
    }
    let path = path.replace('\\', "/");
    files
        .iter()
        .copied()
        .find(|f| !f.starts_with('/') && path.ends_with(&format!("/{}", f.replace('\\', "/"))))
}

/// Whether a diagnostic path lies outside the sources a user writes: an external
/// repository, or a generated output (moc, qrc, cxx bridge headers). A header under
/// `_virtual_includes` is a copy of a user's own header, so it stays reported.
fn outside_user_sources(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let components: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
    // An absolute path is classified by its part below `execroot/<workspace>/`.
    let exec = if is_absolute(&path) {
        match components.iter().position(|c| *c == "execroot") {
            Some(at) => components.get(at + 2..).unwrap_or_default(),
            None => return false,
        }
    } else {
        &components[..]
    };
    match exec {
        ["external" | "..", ..] => true,
        ["bazel-out", rest @ ..] => !rest.contains(&"_virtual_includes"),
        _ => false,
    }
}

pub fn parse_clang_tidy(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "clang_tidy";
    let mut findings = Vec::new();
    let mut seen = false;
    let mut failed = false;
    let mut escalated_driver = false;
    let mut error_limit = None;
    for line in lines(TOOL, stderr)? {
        if include_entry(line).is_some() {
            continue;
        }
        if let Some((path, line_no, column, severity, message)) = diagnostic(line) {
            seen = true;
            let Some(severity) = severity else {
                continue;
            };
            let path = path.strip_prefix("./").unwrap_or(path);
            let (message, rule_id) = split_rule(message.trim());
            let escalated = rule_id.ends_with(",-warnings-as-errors");
            let rule_id = rule_id
                .strip_suffix(",-warnings-as-errors")
                .map(str::to_owned)
                .unwrap_or(rule_id);
            let Some(file) = checked_file(files, path) else {
                if severity == ToolSeverity::Error && !escalated {
                    return Err(ParseError::Incomplete {
                        tool: TOOL,
                        detail: format!("compile error in an unchecked file: {line}"),
                    });
                }
                if outside_user_sources(path) {
                    continue;
                }
                return Err(ParseError::UnknownFile {
                    tool: TOOL,
                    path: path.to_owned(),
                });
            };
            if message.is_empty() {
                return Err(missing(TOOL, "message", line));
            }
            findings.push(finding(
                TOOL,
                file,
                rule_id,
                message,
                severity,
                TextPosition {
                    line: line_no,
                    column,
                },
                ColumnEncoding::Utf8,
            ));
            continue;
        }
        if line.starts_with("Error while processing ") || line.starts_with("Found compiler error") {
            failed = true;
            continue;
        }
        if is_error_limit(line) {
            error_limit = Some(line);
            continue;
        }
        if is_escalated_driver_warning(line) {
            escalated_driver = true;
            continue;
        }
        if is_count_trailer(line)
            || is_driver_warning(line)
            || line.starts_with("Suppressed ")
            || line.starts_with("Use -header-filter=")
            || line.starts_with("Use -system-headers")
            || seen
        {
            continue;
        }
        return Err(missing(TOOL, "location", line));
    }
    if failed && findings.is_empty() {
        return Err(missing(
            TOOL,
            "location",
            "clang-tidy failed to process the file",
        ));
    }
    if let Some(line) = error_limit.filter(|_| !escalated_driver) {
        return Err(missing(TOOL, "location", line));
    }
    if !escalated_driver {
        require_findings(TOOL, &findings, code)?;
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "cc/tests/fixtures/clang_tidy/Sample.c:4:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n";

    #[test]
    fn clang_tidy_reports_text_diagnostics() {
        let findings = parse_clang_tidy(
            DIRTY.as_bytes(),
            Some(1),
            &["cc/tests/fixtures/clang_tidy/Sample.c"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "cc/tests/fixtures/clang_tidy/Sample.c");
        assert_eq!(findings[0].finding.rule_id, "readability-else-after-return");
        assert_eq!(
            findings[0].finding.message,
            "do not use 'else' after 'return'"
        );
        let clean = parse_clang_tidy(b"", Some(0), &["cc/tests/fixtures/clang_tidy/Sample.c"])
            .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_clang_tidy(b"", Some(1), &["cc/tests/fixtures/clang_tidy/Sample.c"]).is_err()
        );
        assert!(parse_clang_tidy(DIRTY.as_bytes(), Some(1), &["other.c"]).is_err());
        assert!(parse_clang_tidy(b"nope\n", Some(1), &["x"]).is_err());
        assert!(parse_clang_tidy(&[0xff], Some(1), &["x"]).is_err());
    }

    #[test]
    fn clang_tidy_keeps_the_reported_level_for_unused_code_rules() {
        let text = "a.c:1:14: warning: parameter 'x' is unused [misc-unused-parameters]\na.c:4:12: warning: unused function 'f' [clang-diagnostic-unused-function]\na.c:2:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n";
        let findings = parse_clang_tidy(text.as_bytes(), Some(0), &["a.c"]).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(findings[1].finding.severity, ToolSeverity::Warning);
        assert_eq!(findings[2].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn clang_tidy_skips_an_escalated_warning_in_a_generated_file() {
        let text = "bazel-out/k8-fastbuild/bin/app/qrc_res.cpp:14:14: error: do not declare C-style arrays [modernize-avoid-c-arrays,-warnings-as-errors]\na.c:1:14: error: parameter 'x' is unused [misc-unused-parameters,-warnings-as-errors]\n";
        let findings = parse_clang_tidy(text.as_bytes(), Some(1), &["a.c"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "a.c");
        let compile = "bazel-out/k8-fastbuild/bin/app/qrc_res.cpp:14:14: error: use of undeclared identifier 'x' [clang-diagnostic-error]\n";
        assert!(parse_clang_tidy(compile.as_bytes(), Some(1), &["a.c"]).is_err());
    }

    #[test]
    fn clang_tidy_rejects_an_escalated_warning_in_an_unchecked_user_file() {
        let text = "src/other.c:3:5: error: parameter 'x' is unused [misc-unused-parameters,-warnings-as-errors]\n";
        assert!(matches!(
            parse_clang_tidy(text.as_bytes(), Some(1), &["a.c"]),
            Err(ParseError::UnknownFile { .. })
        ));
    }

    #[test]
    fn clang_tidy_drops_the_warnings_as_errors_marker_from_the_rule() {
        let text = "a.c:1:14: error: parameter 'x' is unused [misc-unused-parameters,-warnings-as-errors]\n";
        let findings = parse_clang_tidy(text.as_bytes(), Some(1), &["a.c"]).expect("parsed");
        assert_eq!(findings[0].finding.rule_id, "misc-unused-parameters");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn clang_tidy_maps_execroot_paths_to_checked_files() {
        let file = "core/quality/a.c";
        for path in [
            "/sandbox/1/execroot/_main/core/quality/a.c",
            "C:\\b\\execroot\\_main\\core\\quality\\a.c",
        ] {
            let text = format!(
                "{path}:3:1: warning: do not use 'else' after 'return' [readability-else-after-return]\n"
            );
            let findings = parse_clang_tidy(text.as_bytes(), Some(1), &[file]).expect("parsed");
            assert_eq!(findings[0].file, file);
        }
        let other = "/x/notquality/a.c:3:1: warning: w [readability-else-after-return]\n";
        assert!(parse_clang_tidy(other.as_bytes(), Some(1), &[file]).is_err());
    }

    #[test]
    fn clang_tidy_reads_drive_rooted_paths() {
        let file = "C:\\tmp\\a.c";
        let findings = parse_clang_tidy("C:\\tmp\\a.c:3:1: warning: do not use 'else' after 'return' [readability-else-after-return]\n".as_bytes(), Some(1), &[file]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, file);
        assert_eq!(findings[0].finding.start.line, 3);
        assert_eq!(findings[0].finding.start.column, 1);
    }

    #[test]
    fn clang_tidy_skips_clang_cl_driver_warnings() {
        let file = "cc/tests/fixtures/googletest/greeter_test.cc";
        let log = "warning: unknown argument ignored in clang-cl: '-std=c++17' [clang-diagnostic-unknown-argument]\n1 warning generated.\nD:\\_bazel\\execroot\\_main\\cc\\tests\\fixtures\\googletest\\greeter_test.cc:12:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n";
        let found = parse_clang_tidy(log.as_bytes(), Some(0), &[file]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, file);
        assert_eq!(found[0].finding.start.line, 12);
        assert_eq!(found[0].finding.start.column, 3);
        let clean = "warning: unknown argument ignored in clang-cl: '-std=c++17' [clang-diagnostic-unknown-argument]\n1 warning generated.\n";
        assert!(
            parse_clang_tidy(clean.as_bytes(), Some(0), &[file])
                .expect("parsed")
                .is_empty()
        );
        let escalated = "error: unknown argument ignored in clang-cl: '-std=c++17' [clang-diagnostic-unknown-argument,-warnings-as-errors]\nerror: no such include directory: 'bazel-out/x/external/cccl' [clang-diagnostic-missing-include-dirs,-warnings-as-errors]\n";
        assert!(
            parse_clang_tidy(escalated.as_bytes(), Some(1), &[file])
                .expect("parsed")
                .is_empty()
        );
        let limit = "error: too many errors emitted, stopping now [clang-diagnostic-error]\n";
        assert!(
            parse_clang_tidy(format!("{escalated}{limit}").as_bytes(), Some(1), &[file])
                .expect("parsed")
                .is_empty()
        );
        for unplaced in [
            limit,
            "error: unknown argument: '-foo' [clang-diagnostic-error]\n",
            "error: a style rule [misc-unused-parameters,-warnings-as-errors]\n",
            "warning: x [clang-diagnostic-y,-warnings-as-errors]\n",
            "warning: no rule\n",
            "warning: [clang-diagnostic-unknown-argument]\n",
        ] {
            assert!(
                parse_clang_tidy(unplaced.as_bytes(), Some(0), &[file]).is_err(),
                "{unplaced}"
            );
        }
    }

    #[test]
    fn clang_tidy_skips_snippets_notes_and_trailers() {
        let log = format!(
            "1 warning generated.\n{DIRTY}    return 1;\n  ^~~~\ncc/tests/fixtures/clang_tidy/Sample.c:3:3: note: previous return\nSuppressed 3 warnings (3 in non-user code).\nUse -header-filter=.* to display errors from all non-system headers. Use -system-headers to display errors from system headers as well.\n"
        );
        let findings = parse_clang_tidy(
            log.as_bytes(),
            Some(0),
            &["cc/tests/fixtures/clang_tidy/Sample.c"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn clang_tidy_skips_cuda_count_trailers() {
        let file = "cuda/a.cu";
        let log = format!(
            "{file}:6:5: warning: do not use 'else' after 'return' [readability-else-after-return]\n2 warnings and 1 error generated when compiling for host.\n"
        );
        let found = parse_clang_tidy(log.as_bytes(), Some(0), &[file]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert!(is_count_trailer(
            "1 warning generated when compiling for sm_89."
        ));
        assert!(is_count_trailer("3 errors generated."));
        assert!(!is_count_trailer(
            "1 warning generated when compiling for ."
        ));
        assert!(!is_count_trailer("1 warning and generated."));
        assert!(!is_count_trailer("many warnings generated."));
    }

    #[test]
    fn clang_tidy_fails_closed_on_unknown_files_and_crashes() {
        let files = ["x.c"];
        assert!(matches!(
            parse_clang_tidy(DIRTY.as_bytes(), Some(0), &files),
            Err(ParseError::UnknownFile { .. })
        ));
        let header = "/sdk/Headers/CoreFoundation.h:12:10: error: 'stdarg.h' file not found [clang-diagnostic-error]\n";
        let Err(ParseError::Incomplete { detail, .. }) =
            parse_clang_tidy(header.as_bytes(), Some(1), &files)
        else {
            panic!("an error in an unchecked header fails as incomplete");
        };
        assert!(detail.contains("'stdarg.h' file not found"), "{detail}");
        assert!(parse_clang_tidy(b"Error while processing x.c.\n", Some(0), &files).is_err());
        assert!(parse_clang_tidy(b"nope\n1 warning generated.\n", Some(0), &files).is_err());
    }

    #[test]
    fn clang_tidy_drops_warnings_located_in_external_repositories() {
        let file = "thrift/tests/cc_roundtrip_test.cc";
        let log = format!(
            "external/+dx_pins+dx_thrift/lib/cpp/src/thrift/protocol/TBinaryProtocol.tcc:23:10: warning: circular header file dependency detected while including 'TBinaryProtocol.h', please check the include path [misc-header-include-cycle]\n   23 | #include <thrift/protocol/TBinaryProtocol.h>\n      |          ^\n/s/execroot/_main/{file}:5:10: note: 'TBinaryProtocol.h' included from here\n/s/execroot/_main/{file}:25:19: warning: variable name 'in' is too short, expected at least 3 characters [readability-identifier-length]\n"
        );
        let found = parse_clang_tidy(log.as_bytes(), Some(0), &[file]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, file);
        assert!(outside_user_sources("/s/execroot/_main/external/r/a.h"));
        assert!(outside_user_sources(
            "bazel-out/k8-fastbuild/bin/external/llvm/a.h"
        ));
        assert!(outside_user_sources("../r/a.h"));
        assert!(outside_user_sources(
            "bazel-out/k8-fastbuild/bin/cc/store_build.h"
        ));
        assert!(!outside_user_sources("/s/execroot/_main/cc/a.h"));
        assert!(!outside_user_sources("tools/execroot/x/external/a.h"));
        assert!(!outside_user_sources(
            "/s/execroot/_main/tools/execroot/x/external/a.h"
        ));
        assert!(outside_user_sources(
            "bazel-out/k8-fastbuild/bin/cc/_virtual_includes_x/a.h"
        ));
        assert!(outside_user_sources(
            "C:\\s\\execroot\\_main\\external\\r\\a.h"
        ));
    }

    #[test]
    fn clang_tidy_drops_generated_outputs_and_keeps_virtual_includes_headers() {
        let file = "cc/store.cc";
        for generated in [
            "bazel-out/k8-fastbuild/bin/cc/store_build.h:1:1: warning: w [misc-x]\n",
            "/s/execroot/_main/bazel-out/k8-fastbuild/bin/qt/app/_qt/t/moc_t.cpp:1:1: warning: w [misc-x]\n",
        ] {
            assert_eq!(
                parse_clang_tidy(generated.as_bytes(), Some(0), &[file])
                    .expect("parsed")
                    .len(),
                0,
                "{generated}"
            );
        }
        for unknown in [
            "cc/other.h:1:1: warning: w [misc-x]\n",
            "bazel-out/k8-fastbuild/bin/cc/_virtual_includes/lib/cc/a.h:1:1: warning: w [misc-x]\n",
            "/s/execroot/_main/bazel-out/k8-fastbuild/bin/cc/_virtual_includes/lib/cc/a.h:1:1: warning: w [misc-x]\n",
        ] {
            assert!(
                matches!(
                    parse_clang_tidy(unknown.as_bytes(), Some(0), &[file]),
                    Err(ParseError::UnknownFile { .. })
                ),
                "{unknown}"
            );
        }
    }

    #[test]
    fn clang_tidy_columns_are_utf8_bytes() {
        let file = "cc/a.c";
        let line = "const char *s = \"é\"; int b = 1;\n";
        let text = format!("{line}\t{line}");
        let log = format!(
            "{file}:1:27: warning: unused variable 'b' [-Wunused-variable]\n{file}:2:28: warning: unused variable 'b' [-Wunused-variable]\n"
        );
        let found = parse_clang_tidy(log.as_bytes(), Some(0), &[file]).expect("parsed");
        assert_eq!(found.len(), 2);
        let offsets = [text.find("b = 1"), text.rfind("b = 1")];
        for (item, offset) in found.iter().zip(offsets) {
            let at = item.finding.start;
            assert_eq!(item.finding.encoding, ColumnEncoding::Utf8);
            assert_eq!(
                crate::line_col_to_byte(&text, at.line, at.column, item.finding.encoding),
                offset.map(|i| i as u64)
            );
        }
    }
}
