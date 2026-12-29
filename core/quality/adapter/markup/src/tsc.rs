use dx_host::Os;
use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, finding, known_native_for, missing,
    require_findings,
};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

struct Diagnostic<'input> {
    column: u64,
    line: u64,
    message: String,
    path: &'input str,
    rule: &'input str,
}

fn malformed(tool: &'static str, line: &str) -> ParseError {
    ParseError::shape(tool, format!("malformed diagnostic: {line:?}"))
}

fn diagnostic<'input>(
    tool: &'static str,
    line: &'input str,
) -> Result<Diagnostic<'input>, ParseError> {
    let (head, tail) = line
        .split_once("): ")
        .ok_or_else(|| missing(tool, "diagnostic location", line))?;
    let open = head
        .rfind('(')
        .ok_or_else(|| missing(tool, "diagnostic location", line))?;
    let (path, position) = head.split_at(open);
    let (line_text, column_text) = position
        .strip_prefix('(')
        .and_then(|inner| inner.split_once(','))
        .ok_or_else(|| missing(tool, "diagnostic location", line))?;
    let (severity, rest) = tail
        .split_once(' ')
        .ok_or_else(|| missing(tool, "diagnostic", line))?;
    if severity != "error" {
        return Err(ParseError::shape(
            tool,
            format!("unknown severity in {line:?}"),
        ));
    }
    let (rule, message) = rest
        .split_once(": ")
        .ok_or_else(|| missing(tool, "diagnostic", line))?;
    let code = rule
        .strip_prefix("TS")
        .or_else(|| rule.strip_prefix("svelte/"))
        .or_else(|| rule.strip_prefix("astro/"))
        .or_else(|| rule.strip_prefix("mdx/"))
        .or_else(|| rule.strip_prefix("vue/"))
        .unwrap_or_default();
    let (Ok(line_no), Ok(column)) = (line_text.parse::<u64>(), column_text.parse::<u64>()) else {
        return Err(malformed(tool, line));
    };
    if line_no < 1
        || column < 1
        || path.is_empty()
        || code.is_empty()
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || message.is_empty()
    {
        return Err(malformed(tool, line));
    }
    Ok(Diagnostic {
        column,
        line: line_no,
        message: message.to_owned(),
        path,
        rule,
    })
}

fn is_summary(line: &str) -> bool {
    line.strip_prefix("Found ")
        .is_some_and(|rest| rest.contains(" error"))
}

fn without_execroot(message: &str) -> String {
    let mut rest = message;
    let mut out = String::with_capacity(message.len());
    while let Some((head, tail)) = rest.split_once("/bazel-out/") {
        let quoted = head
            .rfind(['"', '\''])
            .and_then(|quote| head.split_at_checked(quote.saturating_add(1)))
            .filter(|(_, path)| path.contains("/execroot/"));
        if let (Some((before, _)), Some((_, relative))) = (quoted, tail.split_once("/bin/")) {
            out.push_str(before);
            rest = relative;
        } else {
            out.push_str(head);
            out.push_str("/bazel-out/");
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

fn is_installed(path: &str) -> bool {
    path.split(['/', '\\'])
        .any(|segment| segment == "node_modules")
}

#[inline]
pub fn parse_tsc_format(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    dep_files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_tsc_format_for(tool, stdout, code, files, dep_files, Os::host())
}

fn parse_tsc_format_for(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    dep_files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    let mut diagnostics: Vec<Diagnostic<'_>> = Vec::new();
    for line in as_text(tool, stdout)?.lines() {
        if line.trim().is_empty() || is_summary(line.trim()) {
            continue;
        }
        if line.starts_with(char::is_whitespace) {
            let last = diagnostics
                .last_mut()
                .ok_or_else(|| missing(tool, "diagnostic", line))?;
            last.message.push('\n');
            last.message.push_str(line.trim());
            continue;
        }
        diagnostics.push(diagnostic(tool, line)?);
    }
    let findings: Vec<FileFinding> = diagnostics
        .iter()
        .filter_map(|found| {
            let file = known_native_for(tool, files, found.path, os).ok()?;
            Some(finding(
                tool,
                file,
                found.rule.to_owned(),
                without_execroot(&found.message),
                ToolSeverity::Error,
                TextPosition {
                    line: found.line,
                    column: found.column,
                },
                ColumnEncoding::Utf16,
            ))
        })
        .collect();
    if findings.is_empty() && code.is_some_and(|status| status != 0i32) && !diagnostics.is_empty() {
        let Some(first) = diagnostics.iter().find(|found| {
            !is_installed(found.path) && known_native_for(tool, dep_files, found.path, os).is_err()
        }) else {
            return Ok(findings);
        };
        return Err(ParseError::shape(
            tool,
            format!(
                "exit {} with {} diagnostic(s) only outside the checked files, first unowned {}({},{}): {} {}",
                code_name(code),
                diagnostics.len(),
                first.path,
                first.line,
                first.column,
                first.rule,
                first.message.lines().next().unwrap_or_default()
            ),
        ));
    }
    require_findings(tool, &findings, code)?;
    Ok(findings)
}

#[inline]
pub fn parse_tsc(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    dep_files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_tsc_format("tsc", stdout, code, files, dep_files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "sub/a.ts(1,14): error TS2322: Type 'string' is not assignable to type 'number'.\nsub/a.ts(3,3): error TS2352: Conversion of type '{ a: number; b: { c: string; }; }' to type '{ a: number; b: string; }' may be a mistake because neither type sufficiently overlaps with the other. If this was intentional, convert the expression to 'unknown' first.\n  Types of property 'b' are incompatible.\n    Type '{ c: string; }' is not comparable to type 'string'.\nsub/b.ts(2,7): error TS2322: Type 'number' is not assignable to type 'string'.\nsub/b.ts(4,26): error TS2322: Type 'string' is not assignable to type 'number'.\n";
    const FILES: [&str; 2] = ["sub/a.ts", "sub/b.ts"];

    #[test]
    fn reports_a_single_error() {
        let one = REAL.lines().next().expect("line");
        let found = parse_tsc(one.as_bytes(), Some(2i32), &FILES, &[]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "sub/a.ts");
        assert_eq!(found[0].finding.tool_id, "tsc");
        assert_eq!(found[0].finding.rule_id, "TS2322");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            found[0].finding.start,
            TextPosition {
                line: 1,
                column: 14
            }
        );
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Utf16);
    }

    #[test]
    fn message_chains_attach_to_their_diagnostic() {
        let found = parse_tsc(REAL.as_bytes(), Some(2i32), &FILES, &[]).expect("parsed");
        assert_eq!(found.len(), 4);
        assert_eq!(found[1].finding.rule_id, "TS2352");
        assert!(found[1]
            .finding
            .message
            .ends_with("first.\nTypes of property 'b' are incompatible.\nType '{ c: string; }' is not comparable to type 'string'."));
        assert_eq!(found[2].file, "sub/b.ts");
        assert_eq!(
            found[3].finding.start,
            TextPosition {
                line: 4,
                column: 26
            }
        );
    }

    #[test]
    fn windows_separators_name_the_checked_file() {
        let line = "app\\App.svelte(3,5): error TS2322: Type 'string' is not assignable.\n";
        let parse = |os| {
            parse_tsc_format_for(
                "tsc",
                line.as_bytes(),
                Some(2i32),
                &["app/App.svelte"],
                &[],
                os,
            )
        };
        let found = parse(Os::Windows).expect("parsed");
        assert_eq!(found[0].file, "app/App.svelte");
        assert!(parse(Os::Linux).err().is_some());
    }

    #[test]
    fn crlf_output_parses() {
        let crlf = REAL.replace('\n', "\r\n");
        let found = parse_tsc(crlf.as_bytes(), Some(2i32), &FILES, &[]).expect("parsed");
        assert_eq!(found.len(), 4);
        assert_eq!(
            found[0].finding.message,
            "Type 'string' is not assignable to type 'number'."
        );
    }

    #[test]
    fn a_message_names_modules_without_the_sandbox_that_checked_them() {
        let shown = |message: &str| {
            let line = format!("sub/a.ts(1,1): error TS1192: {message}\n");
            let found = parse_tsc(line.as_bytes(), Some(2i32), &FILES, &[]).expect("parsed");
            found[0].finding.message.clone()
        };
        assert_eq!(
            shown(
                "Module '\"/tmp/sandbox/7/execroot/_main/bazel-out/k8-fastbuild/bin/sub/b\"' has no default export."
            ),
            "Module '\"sub/b\"' has no default export."
        );
        assert_eq!(
            shown(
                "Type 'import(\"C:/a b/execroot/_main/bazel-out/x64/bin/sub/a\").A' is not 'import(\"C:/a b/execroot/_main/bazel-out/x64/bin/sub/b\").B'."
            ),
            "Type 'import(\"sub/a\").A' is not 'import(\"sub/b\").B'."
        );
        for kept in [
            "Cannot find module './bazel-out/bin/b'.",
            "Cannot write /tmp/execroot/_main/bazel-out/k8-fastbuild/bin/sub/b.",
        ] {
            assert_eq!(shown(kept), kept);
        }
    }

    #[test]
    fn diagnostics_outside_the_owned_files_are_dropped() {
        let found = parse_tsc(REAL.as_bytes(), Some(2i32), &["sub/b.ts"], &[]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|found| found.file == "sub/b.ts"));
    }

    #[test]
    fn a_failure_with_no_owned_diagnostic_is_an_error() {
        assert!(
            parse_tsc(REAL.as_bytes(), Some(2i32), &["other.ts"], &[])
                .err()
                .is_some()
        );
        assert!(parse_tsc(b"", Some(2i32), &FILES, &[]).err().is_some());
        assert!(parse_tsc(b"", None, &FILES, &[]).err().is_some());
        let actual = parse_tsc(b"", Some(0i32), &FILES, &[]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn a_failure_with_only_out_of_scope_diagnostics_names_the_first() {
        let err = parse_tsc(REAL.as_bytes(), Some(2i32), &["other.ts"], &[]).expect_err("error");
        assert_eq!(
            err.to_string(),
            "tsc output is outside the pinned grammar: exit 2 with 4 diagnostic(s) only outside the checked files, first unowned sub/a.ts(1,14): TS2322 Type 'string' is not assignable to type 'number'."
        );
    }

    #[test]
    fn a_failure_with_only_dependency_diagnostics_is_clean() {
        let parse = |deps: &[&str]| parse_tsc(REAL.as_bytes(), Some(2i32), &["other.ts"], deps);
        let actual = parse(&FILES).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        let error = parse(&["sub/a.ts"]).expect_err("sub/b.ts has no owner");
        assert!(error.to_string().contains("sub/b.ts(2,7)"), "{error}");
        assert!(
            parse_tsc(b"", Some(2i32), &["other.ts"], &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_tsc(REAL.as_bytes(), None, &["other.ts"], &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn a_failure_with_only_installed_package_diagnostics_is_clean() {
        let line = "node_modules/.aspect_rules_js/a@1/node_modules/a/i.d.ts(1,1): error TS2307: Cannot find module 'b'.\n";
        let found = parse_tsc(line.as_bytes(), Some(2i32), &FILES, &[]).expect("clean");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_dependency_diagnostic_does_not_hide_an_owned_one() {
        let found =
            parse_tsc(REAL.as_bytes(), Some(2i32), &["sub/b.ts"], &["sub/a.ts"]).expect("parsed");
        assert!(found.iter().all(|found| found.file == "sub/b.ts"));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn location_less_and_malformed_diagnostics_fail_closed() {
        for bad in [
            "error TS5083: Cannot read file 'tsconfig.json'.\n",
            "error TS18003: No inputs were found in config file.\n",
            "garbage\n",
            "  orphan continuation\n",
            "sub/a.ts(0,1): error TS1234: msg\n",
            "sub/a.ts(1,0): error TS1234: msg\n",
            "sub/a.ts(x,1): error TS1234: msg\n",
            "sub/a.ts(1,1): warning TS1234: msg\n",
            "sub/a.ts(1,1): error 1234: msg\n",
            "sub/a.ts(1,1): error TS1234: \n",
        ] {
            assert!(
                parse_tsc(bad.as_bytes(), Some(2i32), &FILES, &[])
                    .err()
                    .is_some(),
                "{bad:?}"
            );
        }
        assert!(parse_tsc(&[0xff], Some(2i32), &FILES, &[]).err().is_some());
    }

    #[test]
    fn splitting_survives_parens_and_separators_in_text() {
        let line = "sub/weird(name).ts(1,2): error TS1234: unexpected token \"): \" here\n";
        let found =
            parse_tsc(line.as_bytes(), Some(2i32), &["sub/weird(name).ts"], &[]).expect("parsed");
        assert_eq!(found[0].file, "sub/weird(name).ts");
        assert_eq!(found[0].finding.message, "unexpected token \"): \" here");
    }

    #[test]
    fn an_mdx_diagnostic_keeps_its_mdx_position() {
        let line = "app/doc.mdx(3,5): error TS2345: Argument of type 'string' is not assignable.\n";
        let found = parse_tsc(line.as_bytes(), Some(2i32), &["app/doc.mdx"], &[]).expect("parsed");
        assert_eq!(found[0].file, "app/doc.mdx");
        assert_eq!(found[0].finding.start, TextPosition { line: 3, column: 5 });
    }

    #[test]
    fn a_vue_diagnostic_keeps_its_vue_position() {
        let line = "app/App.vue(3,5): error TS2345: Argument of type 'string' is not assignable.\n";
        let found = parse_tsc(line.as_bytes(), Some(2i32), &["app/App.vue"], &[]).expect("parsed");
        assert_eq!(found[0].file, "app/App.vue");
        assert_eq!(found[0].finding.start, TextPosition { line: 3, column: 5 });
    }

    #[test]
    fn an_astro_diagnostic_keeps_its_astro_position() {
        let line = "app/App.astro(3,5): error TS2322: Type 'string' is not assignable.\n";
        let found =
            parse_tsc(line.as_bytes(), Some(2i32), &["app/App.astro"], &[]).expect("parsed");
        assert_eq!(found[0].file, "app/App.astro");
        assert_eq!(found[0].finding.start, TextPosition { line: 3, column: 5 });
    }

    #[test]
    fn an_astro_parse_error_has_an_astro_rule() {
        let line = "app/App.astro(6,1): error astro/astro: Expected a closing tag\n";
        let found =
            parse_tsc(line.as_bytes(), Some(2i32), &["app/App.astro"], &[]).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "astro/astro");
    }

    #[test]
    fn an_mdx_parse_error_has_an_mdx_rule() {
        let line = "app/doc.mdx(1,16): error mdx/unexpected_eof: Unexpected end of file\n";
        let found = parse_tsc(line.as_bytes(), Some(2i32), &["app/doc.mdx"], &[]).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "mdx/unexpected_eof");
    }

    #[test]
    fn a_vue_parse_error_has_a_vue_rule() {
        let line = "app/App.vue(6,3): error vue/x_missing_end_tag: Element is missing end tag.\n";
        let found = parse_tsc(line.as_bytes(), Some(2i32), &["app/App.vue"], &[]).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "vue/x_missing_end_tag");
    }

    #[test]
    fn a_svelte_diagnostic_keeps_its_svelte_position() {
        let line = "app/App.svelte(3,5): error TS2322: Type 'string' is not assignable.\n";
        let found =
            parse_tsc(line.as_bytes(), Some(2i32), &["app/App.svelte"], &[]).expect("parsed");
        assert_eq!(found[0].file, "app/App.svelte");
        assert_eq!(found[0].finding.start, TextPosition { line: 3, column: 5 });
    }

    #[test]
    fn a_svelte_parse_error_has_a_svelte_rule() {
        let line = "app/App.svelte(1,1): error svelte/unclosed_element: `<div>` was left open\n";
        let found =
            parse_tsc(line.as_bytes(), Some(2i32), &["app/App.svelte"], &[]).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "svelte/unclosed_element");
    }

    #[test]
    fn the_found_summary_is_ignored_and_the_tool_id_is_a_parameter() {
        let text = format!("{REAL}Found 4 errors in 2 files.\n");
        let found =
            parse_tsc_format("vue_tsc", text.as_bytes(), Some(2i32), &FILES, &[]).expect("parsed");
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].finding.tool_id, "vue_tsc");
    }
}
