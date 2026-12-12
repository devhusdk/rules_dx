use super::clang_syntax::{diagnostic, include_entry, split_rule};
use super::common::{FileFinding, ParseError, finding, lines, missing, require_findings};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

fn is_count_trailer(line: &str) -> bool {
    let trimmed = line.trim_end();
    let Some((counts, rest)) = trimmed.split_once(" generated") else {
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

fn is_escalation_trailer(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    matches!(
        words.as_slice(),
        [count, "warning", "treated", "as", "error"] | [count, "warnings", "treated", "as", "errors"]
            if count.parse::<u64>().is_ok()
    )
}

fn is_driver_warning(line: &str) -> bool {
    let (escalated, body) = match (line.strip_prefix("warning: "), line.strip_prefix("error: ")) {
        (Some(body), _) => (false, body),
        (None, Some(body)) => (true, body),
        (None, None) => return false,
    };
    let (message, rule) = split_rule(body);
    !message.is_empty()
        && rule.starts_with("clang-diagnostic-")
        && !(escalated && rule.split(',').next() == Some("clang-diagnostic-error"))
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
        || path
            .get(1..3)
            .is_some_and(|drive| drive == ":\\" || drive == ":/")
}

fn checked_file<'input>(files: &[&'input str], path: &str) -> Option<&'input str> {
    if let Some(file) = files.iter().copied().find(|candidate| *candidate == path) {
        return Some(file);
    }
    let normalized = path.replace('\\', "/");
    if !is_absolute(path) {
        return files
            .iter()
            .copied()
            .find(|candidate| candidate.replace('\\', "/") == normalized);
    }
    files.iter().copied().find(|candidate| {
        !candidate.starts_with('/')
            && normalized.ends_with(&format!("/{}", candidate.replace('\\', "/")))
    })
}

fn outside_user_sources(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let components: Vec<&str> = normalized.split('/').filter(|ch| !ch.is_empty()).collect();
    let exec = if is_absolute(&normalized) {
        match components.iter().position(|ch| *ch == "execroot") {
            Some(at) => components.get(at + 2..).unwrap_or_default(),
            None => return false,
        }
    } else {
        &*components
    };
    match *exec {
        ["external" | "..", ..] => true,
        ["bazel-out", ref rest @ ..] => !rest.contains(&"_virtual_includes"),
        _ => false,
    }
}

const CONTEXT_LINES: usize = 20;
const CONTEXT_BYTES: usize = 2048;

fn bounded_context(context: &[&str]) -> String {
    let joined = context
        .iter()
        .skip(context.len().saturating_sub(CONTEXT_LINES))
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let total = joined.len();
    let tail = joined
        .char_indices()
        .map(|(offset, _)| offset)
        .find(|&offset| total - offset <= CONTEXT_BYTES)
        .and_then(|offset| joined.get(offset..))
        .filter(|tail| tail.len() < total);
    tail.map_or_else(|| joined.clone(), |tail| format!("...{tail}"))
}

#[inline]
pub fn parse_clang_tidy(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "clang_tidy";
    let mut findings = Vec::new();
    let mut seen = false;
    let mut failed = false;
    let mut context: Vec<&str> = Vec::new();
    for line in lines(TOOL, stderr)? {
        if include_entry(line).is_some() {
            continue;
        }
        if let Some((path, line_no, column, raw_severity, raw_message)) = diagnostic(line) {
            seen = true;
            let Some(severity) = raw_severity else {
                continue;
            };
            let relative = path.strip_prefix("./").unwrap_or(path);
            let (message, rule_id) = split_rule(raw_message.trim());
            let escalated = rule_id.ends_with(",-warnings-as-errors");
            let plain_rule = rule_id
                .strip_suffix(",-warnings-as-errors")
                .map(str::to_owned)
                .unwrap_or(rule_id);
            let Some(file) = checked_file(files, relative) else {
                if severity == ToolSeverity::Error && !escalated {
                    return Err(ParseError::Incomplete {
                        detail: format!("compile error in an unchecked file: {line}"),
                        tool: TOOL,
                    });
                }
                if outside_user_sources(relative) {
                    continue;
                }
                return Err(ParseError::UnknownFile {
                    path: relative.to_owned(),
                    tool: TOOL,
                });
            };
            if message.is_empty() {
                return Err(missing(TOOL, "message", line));
            }
            findings.push(finding(
                TOOL,
                file,
                plain_rule,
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
            context.push(line);
            continue;
        }
        if is_driver_warning(line) {
            context.push(line);
            continue;
        }
        if is_count_trailer(line)
            || is_escalation_trailer(line)
            || line.starts_with("Suppressed ")
            || line.starts_with("Use -header-filter=")
            || line.starts_with("Use -system-headers")
        {
            continue;
        }
        if seen {
            context.push(line);
            continue;
        }
        return Err(missing(TOOL, "location", line));
    }
    if failed && findings.is_empty() {
        return Err(missing(
            TOOL,
            "location",
            &format!(
                "clang-tidy failed to process the file\n{}",
                bounded_context(&context)
            ),
        ));
    }
    require_findings(TOOL, &findings, code)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "cc/tests/fixtures/clang_tidy/Sample.c:4:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n";

    #[test]
    fn a_failed_run_reports_the_unlocated_diagnostics() {
        let log = "error: unknown argument: '-foo' [clang-diagnostic-unknown-argument]\nError while processing C:/x.cu.\n";
        let message = parse_clang_tidy(log.as_bytes(), Some(1i32), &["C:/x.cu"])
            .expect_err("a failed run")
            .to_string();
        assert!(message.contains("unknown argument: '-foo'"), "{message}");
        assert!(
            message.contains("Error while processing C:/x.cu."),
            "{message}"
        );
        let flood = format!(
            "{}Error while processing a.cc.\n",
            "error: unknown argument: 'x' [clang-diagnostic-unknown-argument]\n".repeat(100)
        );
        let capped = parse_clang_tidy(flood.as_bytes(), Some(1i32), &["a.cc"])
            .expect_err("a failed run")
            .to_string();
        assert!(capped.contains("Error while processing a.cc."), "{capped}");
        assert!(capped.lines().count() <= CONTEXT_LINES + 1, "{capped}");
        let wide = format!(
            "{}Error while processing b.cc.\n",
            format!(
                "error: unknown argument: '{}' [clang-diagnostic-unknown-argument]\n",
                "x".repeat(200)
            )
            .repeat(20)
        );
        let trimmed = parse_clang_tidy(wide.as_bytes(), Some(1i32), &["b.cc"])
            .expect_err("a failed run")
            .to_string();
        assert!(
            trimmed.contains("Error while processing b.cc."),
            "{trimmed}"
        );
        assert!(trimmed.contains("..."), "{trimmed}");
    }

    #[test]
    fn a_failed_run_keeps_the_compiler_errors_after_a_located_diagnostic() {
        let error = "error: cannot find CUDA installation [clang-diagnostic-error]";
        for newline in ["\n", "\r\n"] {
            let log = format!(
                "D:/a/_bazel/execroot/_main/external/cuda/x.h:1:1: warning: odd [clang-diagnostic-x]{newline}{error}{newline}Error while processing D:/a/x.cu.{newline}"
            );
            let message = parse_clang_tidy(log.as_bytes(), Some(1i32), &["a/y.cu"])
                .expect_err("a failed run")
                .to_string();
            assert!(message.contains(error), "{message}");
            assert!(
                message.contains("Error while processing D:/a/x.cu."),
                "{message}"
            );
            assert!(!message.contains('\r'), "{message}");
        }
    }

    #[test]
    fn a_driver_warning_escalated_to_an_error_is_not_a_finding() {
        let driver = b"2 warnings generated.\nerror: no such include directory: 'x' [clang-diagnostic-missing-include-dirs]\nerror: argument unused during compilation: '/std:c++17' [clang-diagnostic-unused-command-line-argument,-warnings-as-errors]\nSuppressed 1 warnings (1 in non-user code).\n1 warning treated as error\n";
        assert_eq!(
            parse_clang_tidy(driver, Some(0i32), &["a.cc"]).expect("parsed"),
            Vec::new()
        );
        drop(
            parse_clang_tidy(
                b"error: too many errors emitted, stopping now [clang-diagnostic-error]\n",
                Some(1i32),
                &["a.cc"],
            )
            .expect_err("a fatal clang-tidy error"),
        );
    }

    #[test]
    fn a_relative_path_with_backslashes_matches_the_owned_file() {
        let found = parse_clang_tidy(
            b"cc\\tests\\a.cc:4:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n",
            Some(0i32),
            &["cc/tests/a.cc"],
        )
        .expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "cc/tests/a.cc");
    }

    #[test]
    fn clang_tidy_reports_text_diagnostics() {
        let findings = parse_clang_tidy(
            DIRTY.as_bytes(),
            Some(1i32),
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
        let clean = parse_clang_tidy(b"", Some(0i32), &["cc/tests/fixtures/clang_tidy/Sample.c"])
            .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_clang_tidy(b"", Some(1i32), &["cc/tests/fixtures/clang_tidy/Sample.c"])
                .err()
                .is_some()
        );
        assert!(
            parse_clang_tidy(DIRTY.as_bytes(), Some(1i32), &["other.c"])
                .err()
                .is_some()
        );
        assert!(
            parse_clang_tidy(b"nope\n", Some(1i32), &["x"])
                .err()
                .is_some()
        );
        assert!(
            parse_clang_tidy(&[0xff], Some(1i32), &["x"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn clang_tidy_keeps_the_reported_level_for_unused_code_rules() {
        let text = "a.c:1:14: warning: parameter 'x' is unused [misc-unused-parameters]\na.c:4:12: warning: unused function 'f' [clang-diagnostic-unused-function]\na.c:2:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n";
        let findings = parse_clang_tidy(text.as_bytes(), Some(0i32), &["a.c"]).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(findings[1].finding.severity, ToolSeverity::Warning);
        assert_eq!(findings[2].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn clang_tidy_skips_an_escalated_warning_in_a_generated_file() {
        let text = "bazel-out/k8-fastbuild/bin/app/qrc_res.cpp:14:14: error: do not declare C-style arrays [modernize-avoid-c-arrays,-warnings-as-errors]\na.c:1:14: error: parameter 'x' is unused [misc-unused-parameters,-warnings-as-errors]\n";
        let findings = parse_clang_tidy(text.as_bytes(), Some(1i32), &["a.c"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "a.c");
        let compile = "bazel-out/k8-fastbuild/bin/app/qrc_res.cpp:14:14: error: use of undeclared identifier 'x' [clang-diagnostic-error]\n";
        assert!(
            parse_clang_tidy(compile.as_bytes(), Some(1i32), &["a.c"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn clang_tidy_rejects_an_escalated_warning_in_an_unchecked_user_file() {
        let text = "src/other.c:3:5: error: parameter 'x' is unused [misc-unused-parameters,-warnings-as-errors]\n";
        assert!(matches!(
            parse_clang_tidy(text.as_bytes(), Some(1i32), &["a.c"]),
            Err(ParseError::UnknownFile { .. })
        ));
    }

    #[test]
    fn clang_tidy_drops_the_warnings_as_errors_marker_from_the_rule() {
        let text = "a.c:1:14: error: parameter 'x' is unused [misc-unused-parameters,-warnings-as-errors]\n";
        let findings = parse_clang_tidy(text.as_bytes(), Some(1i32), &["a.c"]).expect("parsed");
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
            let findings = parse_clang_tidy(text.as_bytes(), Some(1i32), &[file]).expect("parsed");
            assert_eq!(findings[0].file, file);
        }
        let other = "/x/notquality/a.c:3:1: warning: w [readability-else-after-return]\n";
        assert!(
            parse_clang_tidy(other.as_bytes(), Some(1i32), &[file])
                .err()
                .is_some()
        );
    }

    #[test]
    fn clang_tidy_reads_drive_rooted_paths() {
        let file = "C:\\tmp\\a.c";
        let findings = parse_clang_tidy("C:\\tmp\\a.c:3:1: warning: do not use 'else' after 'return' [readability-else-after-return]\n".as_bytes(), Some(1i32), &[file]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, file);
        assert_eq!(findings[0].finding.start.line, 3);
        assert_eq!(findings[0].finding.start.column, 1);
    }

    #[test]
    fn clang_tidy_skips_clang_cl_driver_warnings() {
        let file = "cc/tests/fixtures/googletest/greeter_test.cc";
        let log = "warning: unknown argument ignored in clang-cl: '-std=c++17' [clang-diagnostic-unknown-argument]\n1 warning generated.\nD:\\_bazel\\execroot\\_main\\cc\\tests\\fixtures\\googletest\\greeter_test.cc:12:3: warning: do not use 'else' after 'return' [readability-else-after-return]\n";
        let found = parse_clang_tidy(log.as_bytes(), Some(0i32), &[file]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, file);
        assert_eq!(found[0].finding.start.line, 12);
        assert_eq!(found[0].finding.start.column, 3);
        let clean = "warning: unknown argument ignored in clang-cl: '-std=c++17' [clang-diagnostic-unknown-argument]\n1 warning generated.\n";
        assert_eq!(
            parse_clang_tidy(clean.as_bytes(), Some(0_i32), &[file]).expect("parsed"),
            Vec::<FileFinding>::new()
        );
        for unplaced in [
            "error: unknown argument: '-foo' [clang-diagnostic-error]\n",
            "warning: no rule\n",
            "warning: [clang-diagnostic-unknown-argument]\n",
        ] {
            assert!(
                parse_clang_tidy(unplaced.as_bytes(), Some(0i32), &[file])
                    .err()
                    .is_some(),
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
            Some(0i32),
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
        let found = parse_clang_tidy(log.as_bytes(), Some(0i32), &[file]).expect("parsed");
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
        assert!(is_escalation_trailer("94 warnings treated as errors"));
        assert!(!is_escalation_trailer("1 warning treated as errors"));
        assert!(!is_escalation_trailer("some warnings treated as errors"));
    }

    #[test]
    fn clang_tidy_fails_closed_on_unknown_files_and_crashes() {
        let files = ["x.c"];
        assert!(matches!(
            parse_clang_tidy(DIRTY.as_bytes(), Some(0i32), &files),
            Err(ParseError::UnknownFile { .. })
        ));
        let header = "/sdk/Headers/CoreFoundation.h:12:10: error: 'stdarg.h' file not found [clang-diagnostic-error]\n";
        let Err(ParseError::Incomplete { detail, .. }) =
            parse_clang_tidy(header.as_bytes(), Some(1i32), &files)
        else {
            panic!("an error in an unchecked header fails as incomplete");
        };
        assert!(detail.contains("'stdarg.h' file not found"), "{detail}");
        assert!(
            parse_clang_tidy(b"Error while processing x.c.\n", Some(0i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_clang_tidy(b"nope\n1 warning generated.\n", Some(0i32), &files)
                .err()
                .is_some()
        );
    }

    #[test]
    fn clang_tidy_drops_warnings_located_in_external_repositories() {
        let file = "thrift/tests/cc_roundtrip_test.cc";
        let log = format!(
            "external/+dx_pins+dx_thrift/lib/cpp/src/thrift/protocol/TBinaryProtocol.tcc:23:10: warning: circular header file dependency detected while including 'TBinaryProtocol.h', please check the include path [misc-header-include-cycle]\n   23 | #include <thrift/protocol/TBinaryProtocol.h>\n      |          ^\n/s/execroot/_main/{file}:5:10: note: 'TBinaryProtocol.h' included from here\n/s/execroot/_main/{file}:25:19: warning: variable name 'in' is too short, expected at least 3 characters [readability-identifier-length]\n"
        );
        let found = parse_clang_tidy(log.as_bytes(), Some(0i32), &[file]).expect("parsed");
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
                parse_clang_tidy(generated.as_bytes(), Some(0i32), &[file])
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
                    parse_clang_tidy(unknown.as_bytes(), Some(0i32), &[file]),
                    Err(ParseError::UnknownFile { .. })
                ),
                "{unknown}"
            );
        }
    }

    #[test]
    fn clang_tidy_columns_are_utf8_bytes() {
        let file = "cc/a.c";
        let line = "const char *s = \"\u{e9}\"; int b = 1;\n";
        let text = format!("{line}\t{line}");
        let log = format!(
            "{file}:1:27: warning: unused variable 'b' [-Wunused-variable]\n{file}:2:28: warning: unused variable 'b' [-Wunused-variable]\n"
        );
        let found = parse_clang_tidy(log.as_bytes(), Some(0i32), &[file]).expect("parsed");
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
