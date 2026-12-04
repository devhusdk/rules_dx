//! Column unit tests for eslint and pmd output.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {

    use dx_testing::env_file;
    use std::path::{Path, PathBuf};

    use dx_testing::serde_json::{self, Value};
    use quality_adapter::commands::{self, Invocation};
    use quality_adapter::launch::ResolvedTool;
    use quality_adapter::parsers::{self, FileFinding};
    use quality_adapter::{ColumnEncoding, place_finding};
    use std::fs;
    use std::process::Command;

    struct Run {
        code: Option<i32>,
        combined: String,
        stdout: String,
    }

    fn run(invocation: &Invocation, cwd: &Path) -> Run {
        let program = Path::new(&invocation.argv[0]);
        let mut command = Command::new(program);
        let base = command
            .args(&invocation.argv[1..])
            .current_dir(cwd)
            .env("BAZEL_BINDIR", ".");
        let mut own = program.as_os_str().to_owned();
        own.push(".runfiles");
        let configured = if Path::new(&own).is_dir() {
            base.env_remove("RUNFILES_MANIFEST_FILE")
                .env("RUNFILES_DIR", &own)
        } else {
            base
        };
        let output = configured.output().expect("run tool");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr);
        Run {
            code: output.status.code(),
            combined: format!("{stdout}{stderr}"),
            stdout,
        }
    }

    fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, text).expect("write fixture");
        path
    }

    fn placed(
        findings: &[FileFinding],
        rule: &str,
        text: &str,
        context: &str,
    ) -> (u64, Option<u64>) {
        let found = findings
            .iter()
            .find(|found| found.finding.rule_id.ends_with(rule))
            .unwrap_or_else(|| panic!("no {rule} finding ({context}): {findings:#?}"));
        let placed = place_finding(&found.finding, "fixture", text)
            .unwrap_or_else(|err| panic!("{rule} did not place ({context}): {err}: {found:#?}"));
        (
            placed.start_byte.expect("start byte"),
            placed
                .end_byte
                .filter(|end| Some(*end) != placed.start_byte),
        )
    }

    fn byte_of(text: &str, marker: &str) -> u64 {
        u64::try_from(text.find(marker).expect("marker in fixture")).expect("offset fits in u64")
    }

    fn sarif_facts(stdout: &str) -> (String, Option<String>) {
        let log: Value = serde_json::from_str(stdout).expect("SARIF output");
        let run = &log["runs"][0];
        let version = run["tool"]["driver"]["version"]
            .as_str()
            .or_else(|| run["tool"]["driver"]["semanticVersion"].as_str())
            .unwrap_or("unknown")
            .to_owned();
        (version, run["columnKind"].as_str().map(str::to_owned))
    }

    fn assert_sarif_lands(
        out: &Run,
        name: &str,
        findings: &[FileFinding],
        absent: ColumnEncoding,
        rule: &str,
        text: &str,
        markers: &[&str],
    ) {
        let stdout = &out.combined;
        let (version, kind) = sarif_facts(&out.stdout);
        let context = format!("{name} {version}, columnKind {kind:?}");
        let mut matched: Vec<&FileFinding> = findings
            .iter()
            .filter(|item| item.finding.rule_id.ends_with(rule))
            .collect();
        matched.sort_by_key(|item| item.finding.start.line);
        assert_eq!(matched.len(), markers.len(), "{context}: {stdout}");
        let expected = match kind.as_deref() {
            Some("unicodeCodePoints") => ColumnEncoding::Scalars,
            Some("utf16CodeUnits") => ColumnEncoding::Utf16,
            None => absent,
            Some(other) => panic!("unexpected columnKind {other} ({context})"),
        };
        for (hit, marker) in matched.into_iter().zip(markers) {
            let encoding = match hit.finding.encoding {
                ColumnEncoding::ScalarsTabs { width: _ } => ColumnEncoding::Scalars,
                other
                @ (ColumnEncoding::Scalars | ColumnEncoding::Utf16 | ColumnEncoding::Utf8) => other,
            };
            assert_eq!(encoding, expected, "{context}");
            let placed = place_finding(&hit.finding, "fixture", text)
                .unwrap_or_else(|err| panic!("{rule} did not place ({context}): {err}: {stdout}"));
            let line_start = text
                .split_inclusive('\n')
                .take(
                    usize::try_from(hit.finding.start.line)
                        .expect("line fits in usize")
                        .checked_sub(1)
                        .expect("line is one-based"),
                )
                .map(str::len)
                .sum::<usize>();
            let offset = text
                .get(line_start..)
                .expect("string slice within bounds")
                .find(marker)
                .expect("marker on line");
            let want = line_start.checked_add(offset).expect("offset fits");
            assert_eq!(
                placed.start_byte,
                Some(u64::try_from(want).expect("offset fits in u64")),
                "{context} {marker:?}: {stdout}"
            );
        }
    }

    #[test]
    fn eslint_columns_are_utf16_units() {
        let dir_guard = dx_test_scratch::scratch("eslint").unwrap();
        let dir = dir_guard.path();
        let text = "const s = \"\u{1F600}\u{e9}\"; missing();\n";
        let file = write(dir, "a.js", text);
        let config = write(
            dir,
            "eslint.config.mjs",
            "export default [{ rules: { \"no-undef\": \"error\" } }];\n",
        );
        let launch = ResolvedTool::javascript("eslint", &env_file("DX_ESLINT"));
        let invocation = commands::eslint_check(&launch, &[file.as_path()], &config).expect("argv");
        let out = run(&invocation, dir);
        let name = file.to_str().expect("utf-8 path");
        let findings = parsers::parse_eslint(out.stdout.as_bytes(), out.code, &[name])
            .unwrap_or_else(|err| panic!("eslint output: {err}: {}", out.combined));
        let start = byte_of(text, "missing");
        assert_eq!(
            placed(&findings, "no-undef", text, "eslint"),
            (start, Some(start + 7)),
            "{}",
            out.combined
        );
    }

    #[test]
    fn pmd_sarif_columns_land_after_an_emoji() {
        let dir_guard = dx_test_scratch::scratch("pmd").unwrap();
        let dir = dir_guard.path();
        let text = "class B {\n  void f() { String s = \"\u{1F600}\u{e9}\"; int unused = (1) + s.length(); }\n}\n";
        let file = write(dir, "B.java", text);
        let ruleset = write(
            dir,
            "ruleset.xml",
            "<?xml version=\"1.0\"?>\n<ruleset name=\"t\" xmlns=\"http://pmd.sourceforge.net/ruleset/2.0.0\">\n  <description>t</description>\n  <rule ref=\"category/java/codestyle.xml/UselessParentheses\"/>\n</ruleset>\n",
        );
        let invocation = commands::pmd_check(&env_file("DX_PMD"), &[file.as_path()], &ruleset);
        let out = run(&invocation, dir);
        let name = file.to_str().expect("utf-8 path");
        let findings = parsers::parse_pmd(out.stdout.as_bytes(), out.code, &[name])
            .unwrap_or_else(|err| panic!("pmd output: {err}: {}", out.combined));
        assert_sarif_lands(
            &out,
            "pmd",
            &findings,
            ColumnEncoding::Utf16,
            "UselessParentheses",
            text,
            &["(1)"],
        );
    }
}
