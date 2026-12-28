use dx_testing::CommandExt as _;
use dx_testing::env_file;
use dx_testing::write_at;
use quality_adapter::parsers::pmd::parse_pmd;
use quality_finding::common::FileFinding;
use quality_parsers_markup::eslint::parse_eslint;
use std::path::Path;

use quality_adapter::place_finding;
use quality_commands::commands::{self, Invocation};
use quality_commands::launch::ResolvedTool;
use quality_finding::ColumnEncoding;
use serde_json::Value;

struct Run {
    code: Option<i32>,
    combined: String,
    stdout: String,
}

fn run(invocation: &Invocation, cwd: &Path) -> Run {
    let (program, args) = dx_testing::must(
        invocation.argv.split_first().ok_or("empty argv"),
        "invocation",
    );
    let program = Path::new(program);
    let mut command = std::process::Command::new(program);
    let _unused = command.args(args).current_dir(cwd).env("BAZEL_BINDIR", ".");
    let mut own = program.as_os_str().to_owned();
    own.push(".runfiles");
    if Path::new(&own).is_dir() {
        let _unused_removed = command.env_remove("RUNFILES_MANIFEST_FILE");
        let _unused_set = command.env("RUNFILES_DIR", &own);
    }
    let output = dx_testing::must(command.run_output(), "run tool");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    Run {
        combined: format!("{stdout}{stderr}"),
        code: output.status.code(),
        stdout,
    }
}

fn placed(findings: &[FileFinding], rule: &str, text: &str, context: &str) -> (u64, Option<u64>) {
    let found = dx_testing::must(
        findings
            .iter()
            .find(|found| found.finding.rule_id.ends_with(rule))
            .ok_or_else(|| format!("no {rule} finding ({context}): {findings:#?}")),
        "finding",
    );
    let placed = dx_testing::must(
        place_finding(&found.finding, "fixture", text)
            .map_err(|err| format!("{rule} did not place ({context}): {err}: {found:#?}")),
        "placed",
    );
    (
        dx_testing::must(placed.start_byte.ok_or("absent"), "start byte"),
        placed
            .end_byte
            .filter(|end| Some(*end) != placed.start_byte),
    )
}

fn byte_of(text: &str, marker: &str) -> u64 {
    dx_testing::must(text.find(marker).ok_or(marker), "marker in fixture") as u64
}

fn sarif_facts(stdout: &str) -> (String, Option<String>) {
    let log: Value = dx_testing::must(serde_json::from_str(stdout), "SARIF output");
    let version = log
        .pointer("/runs/0/tool/driver/version")
        .and_then(Value::as_str)
        .or_else(|| {
            log.pointer("/runs/0/tool/driver/semanticVersion")
                .and_then(Value::as_str)
        })
        .unwrap_or("unknown")
        .to_owned();
    let kind = log
        .pointer("/runs/0/columnKind")
        .and_then(Value::as_str)
        .map(str::to_owned);
    (version, kind)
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
    let mut found: Vec<&FileFinding> = findings
        .iter()
        .filter(|found| found.finding.rule_id.ends_with(rule))
        .collect();
    found.sort_by_key(|found| found.finding.start.line);
    assert_eq!(found.len(), markers.len(), "{context}: {stdout}");
    let expected = match kind.as_deref() {
        Some("unicodeCodePoints") => Ok(ColumnEncoding::Scalars),
        Some("utf16CodeUnits") => Ok(ColumnEncoding::Utf16),
        None => Ok(absent),
        Some(other) => Err(format!("unexpected columnKind {other} ({context})")),
    };
    let expected = dx_testing::must(expected, "columnKind");
    for (hit, marker) in found.into_iter().zip(markers) {
        let encoding = match hit.finding.encoding {
            ColumnEncoding::ScalarsTabs { width: _width } => ColumnEncoding::Scalars,
            other @ (ColumnEncoding::Scalars
            | ColumnEncoding::ScalarsAcrossLines
            | ColumnEncoding::Utf16
            | ColumnEncoding::Utf8) => other,
        };
        assert_eq!(encoding, expected, "{context}");
        let placed = dx_testing::must(
            place_finding(&hit.finding, "fixture", text)
                .map_err(|err| format!("{rule} did not place ({context}): {err}: {stdout}")),
            "placed",
        );
        let line = dx_testing::must(
            usize::try_from(hit.finding.start.line),
            "line fits in usize",
        );
        let line_start = text
            .split_inclusive('\n')
            .take(line - 1)
            .map(str::len)
            .sum::<usize>();
        let rest = dx_testing::must(
            text.get(line_start..).ok_or("line start"),
            "string slice within bounds",
        );
        let want = line_start + dx_testing::must(rest.find(marker).ok_or(marker), "marker on line");
        assert_eq!(
            placed.start_byte,
            Some(want as u64),
            "{context} {marker:?}: {stdout}"
        );
    }
}

#[test]
fn eslint_columns_are_utf16_units() {
    let dir_guard = dx_test_scratch::tempdir("eslint");
    let dir = dir_guard.path();
    let text = "const s = \"\u{1F600}\u{e9}\"; missing();\n";
    let file = write_at(dir, "a.js", text);
    let config = write_at(
        dir,
        "eslint.config.mjs",
        "export default [{ rules: { \"no-undef\": \"error\" } }];\n",
    );
    let launch = ResolvedTool::direct("eslint", &env_file("DX_ESLINT"));
    let invocation =
        commands::eslint_check(&launch, &[file.as_path()], Some(&config)).expect("argv");
    let out = run(&invocation, dir);
    let name = file.to_str().expect("utf-8 path");
    let findings = parse_eslint(out.stdout.as_bytes(), out.code, &[name], None)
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
fn pmd_checks_a_file_with_lone_surrogates() {
    let dir_guard = dx_test_scratch::tempdir("pmd");
    let dir = dir_guard.path();
    let text =
        "class C {\n  String s = \"\\uD834\\uD834\";\n  char c = '\\uDD1E';\n  int i = (1);\n}\n";
    let file = write_at(dir, "C.java", text);
    let ruleset = write_at(
        dir,
        "ruleset.xml",
        "<?xml version=\"1.0\"?>\n<ruleset name=\"t\" xmlns=\"http://pmd.sourceforge.net/ruleset/2.0.0\">\n  <description>t</description>\n  <rule ref=\"category/java/codestyle.xml/UselessParentheses\"/>\n  <rule ref=\"category/java/errorprone.xml/DoNotHardCodeSDCard\"/>\n</ruleset>\n",
    );
    let invocation = commands::pmd_check(&env_file("DX_PMD"), &[file.as_path()], &ruleset);
    let out = run(&invocation, dir);
    let name = file.to_str().expect("utf-8 path");
    let findings = parse_pmd(out.stdout.as_bytes(), out.code, &[name])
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

#[test]
fn pmd_sarif_columns_land_after_an_emoji() {
    let dir_guard = dx_test_scratch::tempdir("pmd");
    let dir = dir_guard.path();
    let text = "class B {\n  void f() { String s = \"\u{1F600}\u{e9}\"; int unused = (1) + s.length(); }\n}\n";
    let file = write_at(dir, "B.java", text);
    let ruleset = write_at(
        dir,
        "ruleset.xml",
        "<?xml version=\"1.0\"?>\n<ruleset name=\"t\" xmlns=\"http://pmd.sourceforge.net/ruleset/2.0.0\">\n  <description>t</description>\n  <rule ref=\"category/java/codestyle.xml/UselessParentheses\"/>\n</ruleset>\n",
    );
    let invocation = commands::pmd_check(&env_file("DX_PMD"), &[file.as_path()], &ruleset);
    let out = run(&invocation, dir);
    let name = file.to_str().expect("utf-8 path");
    let findings = parse_pmd(out.stdout.as_bytes(), out.code, &[name])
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
