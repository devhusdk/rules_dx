use std::path::Path;

use quality_finding::common::{FileFinding, ParseError, rubocop_json};

#[inline]
pub fn parse_rubocop(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    rubocop_json("rubocop", stdout, stderr, code, files, cwd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quality_finding::ToolSeverity;
    use quality_finding::common::rubocop_shown_stderr;
    const DIRTY: &str = r#"{"files": [{"path": "Sample.rb", "offenses": [{"severity": "convention", "message": "Use double quotes", "cop_name": "Style/StringLiterals", "location": {"line": 3, "column": 1}}]}]}"#;
    const CLEAN: &str = r#"{"files": [{"path": "Sample.rb", "offenses": []}]}"#;
    const SYNTAX: &str = r#"{"files": [{"path": "bad.rb", "offenses": [{"severity": "fatal", "message": "unexpected token $end", "cop_name": "Lint/Syntax", "location": {"line": 2, "column": 1}}]}]}"#;
    const INFO: &str = r#"{"files": [{"path": "Sample.rb", "offenses": [{"severity": "info", "message": "Note", "cop_name": "Style/Note", "location": {"line": 1, "column": 2}}]}]}"#;
    #[test]
    fn rubocop_reports_json_offenses() {
        let root = Path::new("");
        let findings =
            parse_rubocop(DIRTY.as_bytes(), b"", Some(1i32), &["Sample.rb"], root).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "Style/StringLiterals");
        let clean =
            parse_rubocop(CLEAN.as_bytes(), b"", Some(0i32), &["Sample.rb"], root).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_rubocop(b"", b"", Some(1i32), &["Sample.rb"], root)
                .err()
                .is_some()
        );
        assert!(
            parse_rubocop(DIRTY.as_bytes(), b"", Some(1i32), &["other.rb"], root)
                .err()
                .is_some()
        );
        assert!(
            parse_rubocop(&[0xff], b"", Some(0i32), &["x"], root)
                .err()
                .is_some()
        );
    }
    #[test]
    fn rubocop_names_files_relative_to_the_run_directory() {
        let cwd = Path::new("/scratch");
        let findings = parse_rubocop(
            DIRTY.as_bytes(),
            b"",
            Some(1i32),
            &["/scratch/Sample.rb"],
            cwd,
        )
        .expect("parsed");
        assert_eq!(findings[0].file, "/scratch/Sample.rb");
        assert!(
            parse_rubocop(
                DIRTY.as_bytes(),
                b"",
                Some(1i32),
                &["/other/Sample.rb"],
                cwd
            )
            .err()
            .is_some()
        );
    }
    #[test]
    fn rubocop_syntax_errors_are_errors_and_info_is_info() {
        let root = Path::new("");
        let syntax =
            parse_rubocop(SYNTAX.as_bytes(), b"", Some(1i32), &["bad.rb"], root).expect("parsed");
        assert_eq!(syntax[0].finding.severity, ToolSeverity::Error);
        assert_eq!(syntax[0].finding.rule_id, "Lint/Syntax");
        let info =
            parse_rubocop(INFO.as_bytes(), b"", Some(1i32), &["Sample.rb"], root).expect("parsed");
        assert_eq!(info[0].finding.severity, ToolSeverity::Info);
    }
    #[test]
    fn rubocop_failing_without_offenses_is_an_error() {
        let root = Path::new("");
        assert!(
            parse_rubocop(CLEAN.as_bytes(), b"", Some(2i32), &["Sample.rb"], root)
                .err()
                .is_some()
        );
        let err = parse_rubocop(CLEAN.as_bytes(), b"", Some(1i32), &["Sample.rb"], root)
            .expect_err("exit 1 without offenses");
        assert!(
            err.to_string().contains("exit 1 with no diagnostics"),
            "{err}"
        );
    }
    #[test]
    fn rubocop_cop_crash_beside_an_offense_is_an_error() {
        let root = Path::new("");
        let stderr =
            b"\n1 error occurred:\nAn error occurred while Style/Foo cop was inspecting a.rb.\n";
        let err = parse_rubocop(DIRTY.as_bytes(), stderr, Some(1i32), &["Sample.rb"], root)
            .expect_err("crash");
        let text = err.to_string();
        assert!(
            text.contains(
                "cop crashed: An error occurred while Style/Foo cop was inspecting a.rb."
            ),
            "{text}"
        );
        let without_offenses =
            parse_rubocop(CLEAN.as_bytes(), stderr, Some(1i32), &["Sample.rb"], root)
                .expect_err("crash without offenses");
        assert!(
            without_offenses.to_string().contains("cop crashed"),
            "{without_offenses}"
        );
        assert!(
            parse_rubocop(b"not json", stderr, Some(0i32), &["Sample.rb"], root)
                .expect_err("crash before json")
                .to_string()
                .contains("cop crashed")
        );
        let summary = b"\x1b[31m2 errors occurred:\x1b[0m\n";
        let summary_err =
            parse_rubocop(DIRTY.as_bytes(), summary, Some(1i32), &["Sample.rb"], root)
                .expect_err("summary only");
        assert!(
            summary_err
                .to_string()
                .contains("cop crashed: 2 errors occurred:"),
            "{summary_err}"
        );
        let bytes = b"1 error occurred:\n\xff\xfe backtrace\n";
        assert!(
            parse_rubocop(DIRTY.as_bytes(), bytes, Some(1i32), &["Sample.rb"], root)
                .err()
                .is_some()
        );
    }
    #[test]
    fn rubocop_config_error_with_offenses_is_an_error() {
        let root = Path::new("");
        let stderr = b"Error: unrecognized cop or department Foo/Bar\n";
        let err = parse_rubocop(DIRTY.as_bytes(), stderr, Some(2i32), &["Sample.rb"], root)
            .expect_err("exit 2");
        let text = err.to_string();
        assert!(text.contains("exit 2"), "{text}");
        assert!(
            text.contains("Error: unrecognized cop or department Foo/Bar"),
            "{text}"
        );
        let signal = parse_rubocop(b"", b"", None, &["Sample.rb"], root).expect_err("signal");
        assert!(
            signal.to_string().contains("exit signal : no stderr"),
            "{signal}"
        );
    }
    #[test]
    fn rubocop_without_a_gem_or_file_says_what_to_do() {
        const FLAG: &str = "tool_rubocop=@gems//bin:rubocop";
        const PROJECT_GEM: &str = "cannot load such file -- acme_inflections\n\
            /ruby/lib/bundled_gems.rb:82:in 'Kernel.require'\n\
            /scratch/tools/acme_cop.rb:4:in '<top (required)>'\n\
            /ruby/lib/bundled_gems.rb:82:in 'Kernel.require'\n\
            <internal:kernel>:91:in 'Kernel#tap'\n\
            /scratch-other/rubocop_server.rb:70:in '<main>'\n";
        const WRAPPED: &str = "Ignoring racc-1.8.1 because its extensions are not built.\n\
            /gems/acme.rb:5:in 'Object#load_it': acme setup failed, run bin/setup (RuntimeError)\n\
            \tfrom /scratch/tools/acme_cop.rb:1:in '<main>'\n\
            <internal:/ruby/kernel_require.rb>:136:in 'Kernel#require': cannot load such file -- acme_missing (LoadError)\n\
            \tfrom /gems/acme.rb:2:in 'Object#load_it'\n";
        const NEW_COPS: &str = "The following cops were added to RuboCop, but are not configured.\n\
            Style/TimeNow: # new in 1.90\n\
            cannot load such file -- acme_inflections\n\
            /ruby/lib/bundled_gems.rb:82:in 'Kernel.require'\n\
            /scratch/tools/lazy.rb:7:in 'RuboCop::Cop::Acme::Lazy#on_send'\n\
            /gems/rubocop/cli.rb:45:in 'RuboCop::CLI#run'\n";
        for (code, stderr, cwd, wanted, shown) in [
            (
                2i32,
                "cannot load such file -- rubocop-rails\n/gems/rubocop/cli.rb:58:in 'run'\n",
                "/scratch",
                ["gem `rubocop-rails`", FLAG, "Gemfile.lock"],
                "cannot load such file -- rubocop-rails",
            ),
            (
                2i32,
                PROJECT_GEM,
                "/scratch",
                ["gem `acme_inflections`", FLAG, "Gemfile.lock"],
                "/scratch/tools/acme_cop.rb:4:in '<top (required)>'\ncannot load such file -- acme_inflections",
            ),
            (
                2i32,
                "cannot load such file -- acme\nD:/ruby/gems.rb:82:in 'require'\nD:/run/cop.rb:4:in '<top (required)>'\n",
                r"D:\run",
                ["gem `acme`", FLAG, "Gemfile.lock"],
                "D:/run/cop.rb:4:in '<top (required)>'\ncannot load such file -- acme",
            ),
            (
                2i32,
                "a warning\nUnable to find gem acme-style; is the gem installed? Could not find 'acme-style'\nChecked in 'GEM_PATH=/gems'\n/gems/rubocop/cli.rb:58:in 'run'\n",
                "/scratch",
                ["gem `acme-style`", FLAG, "Gemfile.lock"],
                "a warning\nUnable to find gem acme-style; is the gem installed? Could not find 'acme-style'\nChecked in 'GEM_PATH=/gems'",
            ),
            (
                2i32,
                "cannot load such file -- /scratch/tools/cop\n",
                "/scratch",
                ["file /scratch/tools/cop", "`require`", "`./`"],
                "cannot load such file -- /scratch/tools/cop",
            ),
            (
                2i32,
                "cannot load such file -- D:/run/tools/cop\n",
                r"D:\run",
                ["file D:/run/tools/cop", "`require`", "`./`"],
                "cannot load such file -- D:/run/tools/cop",
            ),
            (
                2i32,
                NEW_COPS,
                "/scratch",
                [
                    "exit 2 : cannot load such file -- acme_inflections; ",
                    "gem `acme_inflections`",
                    FLAG,
                ],
                "The following cops were added to RuboCop, but are not configured.\n\
                 Style/TimeNow: # new in 1.90\n\
                 /scratch/tools/lazy.rb:7:in 'RuboCop::Cop::Acme::Lazy#on_send'\n\
                 cannot load such file -- acme_inflections",
            ),
            (
                1i32,
                WRAPPED,
                "/scratch",
                ["gem `acme_missing`", FLAG, "Gemfile.lock"],
                "Ignoring racc-1.8.1 because its extensions are not built.\n\
                 /gems/acme.rb:5:in 'Object#load_it': acme setup failed, run bin/setup (RuntimeError)\n\
                 /scratch/tools/acme_cop.rb:1:in '<main>'\n\
                 <internal:/ruby/kernel_require.rb>:136:in 'Kernel#require': cannot load such file -- acme_missing (LoadError)",
            ),
        ] {
            let cwd = Path::new(cwd);
            let err = parse_rubocop(b"", stderr.as_bytes(), Some(code), &["a.rb"], cwd)
                .expect_err("no report")
                .to_string();
            for part in wanted {
                assert!(err.contains(part), "no {part}: {err}");
            }
            let kept = rubocop_shown_stderr(stderr.as_bytes(), cwd);
            assert_eq!(String::from_utf8_lossy(&kept), shown);
        }
        let other = b"boom\n/gems/rubocop/cli.rb:58:in 'run'\n";
        assert_eq!(rubocop_shown_stderr(other, Path::new("/scratch")), other);
    }
    #[test]
    fn rubocop_reports_no_file_when_the_config_excludes_all() {
        let report = br#"{"files": []}"#;
        let findings = parse_rubocop(report, b"", Some(0i32), &["a.rb"], Path::new(""));
        assert_eq!(findings.expect("parsed").len(), 0);
    }
    #[test]
    fn rubocop_warnings_on_stderr_do_not_fail() {
        let root = Path::new("");
        let stderr = b"Warning: Lint/Foo has the wrong namespace - should be Style\n\
            Style/Bar has been deprecated. 1 errors are not counted.\n";
        let findings = parse_rubocop(DIRTY.as_bytes(), stderr, Some(1i32), &["Sample.rb"], root)
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        let info = parse_rubocop(INFO.as_bytes(), b"", Some(0i32), &["Sample.rb"], root)
            .expect("info only exits 0");
        assert_eq!(info[0].finding.severity, ToolSeverity::Info);
    }
}
