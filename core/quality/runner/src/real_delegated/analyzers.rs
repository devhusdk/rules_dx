use crate::real::RealTool;
use crate::real::real_fixtures::{
    assert_hermetic, backend_for, bound_tool, json_escape, last_file, plain_tool, single,
};
use alloc::collections::BTreeMap;
use quality_commands::exec::ChildOutput;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

const PERLCRITIC_PROFILE: &str = "core/quality/configs/perlcritic/config.perlcriticrc";

fn dart_analyze_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(dart_analyze_behavior_output(argv, env))
}

fn dart_analyze_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert!(argv.len() > 5);
    assert_eq!(argv[2], OsString::from("analyze"));
    assert_eq!(argv[3], OsString::from("--format=json"));
    assert!(argv[4].to_string_lossy().starts_with("--cache="));
    let options = argv[5].to_string_lossy().into_owned();
    let (code, report) = dart_report(&options, &last_file(argv));
    ChildOutput {
        code: Some(code),
        stdout: report.into_bytes(),
        stderr: Vec::new(),
    }
}

fn dart_report(options: &str, file: &str) -> (i32, String) {
    assert!(options.ends_with("analysis_options.yaml"));
    let text = std::fs::read_to_string(file).expect("read staged file");
    let diagnostic = |path: &str, code: &str, severity: &str, kind: &str| {
        format!(
            r#"{{"code":"{code}","severity":"{severity}","type":"{kind}","location":{{"file":"{path}","range":{{"start":{{"offset":0,"line":1,"column":1}},"end":{{"offset":1,"line":1,"column":2}}}}}},"problemMessage":"msg."}}"#,
            path = json_escape(path)
        )
    };
    let (code, diagnostics) = if text.contains("badoptions") {
        (
            3i32,
            vec![diagnostic(
                options,
                "undefined_lint",
                "ERROR",
                "COMPILE_TIME_ERROR",
            )],
        )
    } else if text.contains("mismatch") {
        (
            0i32,
            vec![diagnostic(file, "unused_import", "WARNING", "HINT")],
        )
    } else if text.contains("both") {
        (
            3i32,
            vec![
                diagnostic(file, "unused_import", "WARNING", "HINT"),
                diagnostic(file, "invalid_assignment", "ERROR", "COMPILE_TIME_ERROR"),
            ],
        )
    } else {
        (0i32, Vec::new())
    };
    (
        code,
        format!(
            r#"{{"version":1,"diagnostics":[{}]}}"#,
            diagnostics.join(",")
        ),
    )
}

const SUMMARY_ANALYZER: &str = "/fake/bin/summary_analyzer";

fn summary_tool() -> RealTool {
    let mut tool = plain_tool();
    tool.search_paths = vec![
        PathBuf::from("/sums/sdk.sum"),
        PathBuf::from("/sums/flutter.sum"),
        PathBuf::from("/sums/meta.sum"),
    ];
    tool.args = vec![SUMMARY_ANALYZER.to_owned()];
    tool
}

fn summary_analyzer_behavior(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let words: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let at = |index: usize| words.get(index).map_or("", String::as_str);
    assert_eq!(
        Path::new(at(0)),
        std::env::current_dir()?.join(SUMMARY_ANALYZER)
    );
    assert_eq!([at(1), at(2)], ["analyze", "--project"]);
    assert_eq!(Path::new(at(3)), cwd);
    let listed = at(4)
        .strip_prefix('@')
        .map(std::fs::read_to_string)
        .transpose()?
        .unwrap_or_default();
    assert_eq!(
        listed.lines().collect::<Vec<_>>(),
        [
            "--sdk-summary",
            "/sums/sdk.sum",
            "--summary",
            "/sums/flutter.sum",
            "--summary",
            "/sums/meta.sum",
        ]
    );
    assert_eq!([at(5), at(7), at(8)], ["--json", "--no-plugins", "--"]);
    let file = last_file(argv);
    if std::fs::read_to_string(&file)?.contains("refused") {
        return Ok(ChildOutput {
            code: Some(4),
            stdout: Vec::new(),
            stderr: b"analyzer refused the project".to_vec(),
        });
    }
    let (code, report) = dart_report(at(9), &file);
    std::fs::write(at(6), report)?;
    Ok(ChildOutput {
        code: Some(code),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
pub(super) fn dart_analyzes_against_its_summaries_and_reads_the_json_report() {
    let backend = backend_for("dart", summary_tool(), summary_analyzer_behavior);
    let run = |capability: &str, text: &str| {
        backend.diagnose("dart", capability, &single("a.dart", text))
    };
    assert_eq!(run("typecheck", "ok\n").expect("typecheck"), []);
    let lint = run("lint", "both\n").expect("lint");
    let types = run("typecheck", "both\n").expect("typecheck");
    assert_eq!(lint.len(), 1);
    assert_eq!(lint[0].rule_id, "unused_import");
    assert_eq!(types.len(), 1);
    assert_eq!(types[0].rule_id, "invalid_assignment");
    assert_eq!(types[0].path, "a.dart");
    let options = run("lint", "badoptions\n").unwrap_err().to_string();
    assert!(
        options.contains("analysis_options.yaml is unusable: undefined_lint"),
        "{options}"
    );
    let refused = run("typecheck", "refused\n").unwrap_err().to_string();
    assert!(
        refused.contains("exit Some(4)") && refused.contains("analyzer refused the project"),
        "{refused}"
    );
}

#[test]
pub(super) fn dart_analyze_splits_lint_from_typecheck_and_never_trusts_a_bad_run() {
    let backend = backend_for("dart", plain_tool(), dart_analyze_behavior);
    let run = |capability: &str, text: &str| {
        backend.diagnose("dart", capability, &single("a.dart", text))
    };
    assert_eq!(run("lint", "ok\n").expect("lint"), []);
    let lint = run("lint", "both\n").expect("lint");
    let types = run("typecheck", "both\n").expect("typecheck");
    assert_eq!(lint.len(), 1);
    assert_eq!(lint[0].rule_id, "unused_import");
    assert_eq!(types.len(), 1);
    assert_eq!(types[0].rule_id, "invalid_assignment");
    let hidden = run("lint", "// ignore_for_file: avoid_print\n").expect("lint");
    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0].rule_id, "guard/ignore_for_file");
    assert_eq!(hidden[0].path, "a.dart");
    let _unused = run("lint", "badoptions\n").unwrap_err();
    let _unused_2 = run("typecheck", "mismatch\n").unwrap_err();
    let kept = backend
        .apply_fix("dart", "a.dart", "both\n", "lint")
        .expect("fix round");
    assert_eq!(kept, "both\n");
}

fn xml_check_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let mut stdout = String::new();
    let mut stderr = String::new();
    let code = quality_xml_check::run_cli(
        &words,
        &|path| {
            let bytes = std::fs::read(path)?;
            if bytes.starts_with(b"crash") {
                return Err(io::Error::other("boom"));
            }
            Ok(bytes)
        },
        &mut |line| {
            stdout.push_str(line);
            stdout.push('\n');
        },
        &mut |line| {
            stderr.push_str(line);
            stderr.push('\n');
        },
    );
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

#[test]
pub(super) fn xml_check_reports_parse_errors_and_never_trusts_a_failed_run() {
    let backend = backend_for("xml_check", plain_tool(), xml_check_behavior);
    let lint = |text: &str| backend.diagnose("xml_check", "lint", &single("a.xml", text));
    assert_eq!(lint("<a/>\n").expect("check"), []);
    let broken = lint("<a/><b/>\n").expect("check");
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].rule_id, "syntax");
    let _unused = lint("crash\n").unwrap_err();
}

fn tinymist_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(tinymist_behavior_output(argv, env))
}

fn tinymist_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stderr) = if text.contains("crash") {
        (2i32, "error: boom\n".to_owned())
    } else if text.contains("broken") {
        (
            1i32,
            format!("{file}:1:1: error: unknown variable: broken\n"),
        )
    } else {
        (0i32, String::new())
    };
    ChildOutput {
        code: Some(code),
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    }
}

#[test]
pub(super) fn tinymist_lints_each_file_and_never_trusts_a_failed_run() {
    let backend = backend_for("tinymist", plain_tool(), tinymist_behavior);
    let lint = |text: &str| backend.diagnose("tinymist", "lint", &single("a.typ", text));
    assert_eq!(lint("= Title\n").expect("check"), []);
    let found = lint("#broken\n").expect("check");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule_id, "tinymist/lint");
    let _unused = lint("crash\n").unwrap_err();
}

fn asciidoctor_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(asciidoctor_behavior_output(argv, env))
}

fn asciidoctor_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let name = Path::new(&file).file_name().expect("file name").display();
    let (code, stderr) = if text.contains("crash") {
        (1i32, "Error: boom\n".to_owned())
    } else if text.contains("broken") {
        (
            1i32,
            format!("asciidoctor: WARNING: {name}: line 1: unterminated listing block\n"),
        )
    } else {
        (0i32, String::new())
    };
    ChildOutput {
        code: Some(code),
        stdout: b"<p>converted</p>".to_vec(),
        stderr: stderr.into_bytes(),
    }
}

#[test]
fn asciidoctor_lints_each_document_and_never_trusts_a_crash() {
    let backend = backend_for("asciidoctor", plain_tool(), asciidoctor_behavior);
    let lint = |text: &str| backend.diagnose("asciidoctor", "lint", &single("a.adoc", text));
    assert_eq!(lint("= Title\n").expect("check"), []);
    let found = lint("broken\n").expect("check");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].message, "unterminated listing block");
    let _unused = lint("crash\n").unwrap_err();
}

fn perltidy_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(perltidy_behavior_output(argv, env))
}

fn perltidy_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert_eq!(argv[1], OsString::from("--noprofile"));
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let inplace = argv.contains(&OsString::from("-b"));
    if text.contains("broken") {
        return ChildOutput {
            code: Some(2),
            stdout: if inplace {
                Vec::new()
            } else {
                text.into_bytes()
            },
            stderr: format!("{file}:1: final indentation level: 1\n").into_bytes(),
        };
    }
    let formatted = text.replace("f{", "f {");
    if inplace {
        std::fs::write(&file, &formatted).expect("fix writes back");
        return ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
    }
    ChildOutput {
        code: Some(0),
        stdout: formatted.into_bytes(),
        stderr: Vec::new(),
    }
}

#[test]
pub(super) fn perltidy_checks_one_file_at_a_time_and_reports_a_syntax_error() {
    let backend = backend_for("perltidy", plain_tool(), perltidy_behavior);
    let clean = backend
        .diagnose("perltidy", "format", &single("a.pm", "sub f {}\n"))
        .expect("check");
    assert_eq!(clean, []);
    let dirty = backend
        .diagnose("perltidy", "format", &single("a.pm", "sub f{}\n"))
        .expect("check");
    assert_eq!(dirty.len(), 1);
    let broken = backend
        .diagnose("perltidy", "format", &single("a.pm", "sub f { broken\n"))
        .expect("check");
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].rule_id, "syntax");
}

#[test]
pub(super) fn perltidy_fix_keeps_a_file_it_could_not_parse() {
    let backend = backend_for("perltidy", plain_tool(), perltidy_behavior);
    let fixed = backend
        .apply_fix("perltidy", "a.pm", "sub f{}\n", "format")
        .expect("fix round");
    assert_eq!(fixed, "sub f {}\n");
    let broken = "sub f { broken\n";
    let kept = backend
        .apply_fix("perltidy", "a.pm", broken, "format")
        .expect("fix round");
    assert_eq!(kept, broken);
}

fn perlcritic_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(perlcritic_behavior_output(argv, env))
}

fn perlcritic_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert!(argv.len() > 2);
    assert_eq!(argv[1], OsString::from("--profile"));
    assert!(
        Path::new(&argv[2]).ends_with(PERLCRITIC_PROFILE),
        "{argv:?}"
    );
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stdout) = if text.contains("silent") {
        (2i32, String::new())
    } else if text.contains("phantom") {
        (0i32, format!("dx\t{file}\t1\t1\t5\tP::Q\tm\n"))
    } else if text.contains("unreadable") {
        (3i32, String::new())
    } else if text.contains("no strict") {
        (
            2i32,
            format!(
                "dx\t{file}\t1\t1\t5\tTestingAndDebugging::RequireUseStrict\tCode before strictures are enabled\n"
            ),
        )
    } else {
        (0i32, String::new())
    };
    ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    }
}

#[test]
pub(super) fn perlcritic_lints_and_never_trusts_an_exit_that_disagrees_with_its_output() {
    let tool = bound_tool(PERLCRITIC_PROFILE, b"severity = 1\n");
    let backend = backend_for("perlcritic", tool, perlcritic_behavior);
    let lint = |text: &str| backend.diagnose("perlcritic", "lint", &single("a.pl", text));
    assert_eq!(lint("use strict;\n").expect("check"), []);
    let found = lint("# no strict\n").expect("check");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule_id, "TestingAndDebugging::RequireUseStrict");
    let _unused = lint("silent\n").unwrap_err();
    let _unused_2 = lint("phantom\n").unwrap_err();
    let _unused_3 = lint("unreadable\n").unwrap_err();
}

#[test]
pub(super) fn perlcritic_without_a_bound_profile_fails() {
    let backend = backend_for("perlcritic", plain_tool(), perlcritic_behavior);
    let err = backend
        .diagnose("perlcritic", "lint", &single("a.pl", "use strict;\n"))
        .expect_err("no profile");
    assert!(err.to_string().contains("needs a profile"), "{err}");
}

fn opa_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(opa_behavior_output(argv, env))
}

fn opa_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert!(argv.len() > 2);
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let done = |code, stdout: &str, stderr: String| ChildOutput {
        code: Some(code),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.into_bytes(),
    };
    if argv[1] == "check" {
        if text.contains("noise") {
            return done(0, "", "warning: noise\n".to_owned());
        }
        if text.contains("missing") {
            let report = format!(
                "{{\"errors\":[{{\"message\":\"undefined function data.lib.missing\",\"code\":\"rego_type_error\",\"location\":{{\"file\":\"{file}\",\"row\":3,\"col\":6}}}}]}}",
                file = json_escape(&file)
            );
            return done(1, "", report);
        }
        return done(0, "", String::new());
    }
    if text.contains(":= :=") {
        return done(
            2,
            "",
            format!(
                "failed to format Rego source file: 1 error occurred:\n{file}:2: rego_parse_error: unexpected assign token\n"
            ),
        );
    }
    let formatted = "package a\n\nx := 1\n";
    if argv[2] == "-w" {
        std::fs::write(&file, formatted).expect("fix writes back");
        return done(0, "", String::new());
    }
    done(0, formatted, String::new())
}

#[test]
pub(super) fn opa_format_reports_unformatted_files_and_parse_errors() {
    let backend = backend_for("opa", plain_tool(), opa_behavior);
    let clean = single("a.rego", "package a\n\nx := 1\n");
    assert_eq!(
        backend.diagnose("opa", "format", &clean).expect("clean"),
        []
    );
    let findings = backend
        .diagnose(
            "opa",
            "format",
            &single("a.rego", "package a\n\nx   := 1\n"),
        )
        .expect("unformatted");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].message, "file is not formatted");
    let broken = single("a.rego", "package a\nx := := 1\n");
    let parse_findings = backend
        .diagnose("opa", "format", &broken)
        .expect("parse error");
    assert_eq!(parse_findings.len(), 1);
    assert_eq!(parse_findings[0].rule_id, "rego_parse_error");
}

#[test]
pub(super) fn opa_fix_rewrites_an_owned_file() {
    let backend = backend_for("opa", plain_tool(), opa_behavior);
    let fixed = backend
        .apply_fix("opa", "a.rego", "package a\n\nx   := 1\n", "format")
        .expect("fix round");
    assert_eq!(fixed, "package a\n\nx := 1\n");
}

#[test]
pub(super) fn opa_typecheck_reports_errors_and_never_counts_noise_as_clean() {
    let backend = backend_for("opa", plain_tool(), opa_behavior);
    let clean = single("a.rego", "package a\n\nx := 1\n");
    assert_eq!(
        backend.diagnose("opa", "typecheck", &clean).expect("clean"),
        []
    );
    let findings = backend
        .diagnose(
            "opa",
            "typecheck",
            &single("a.rego", "package a\n\nx := data.lib.missing(1)\n"),
        )
        .expect("type error");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "rego_type_error");
    assert_eq!(findings[0].path, "a.rego");
    let _unused = backend
        .diagnose("opa", "typecheck", &single("a.rego", "noise\n"))
        .unwrap_err();
}

fn regal_behavior(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(regal_behavior_output(argv, cwd, env))
}

fn regal_behavior_output(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> ChildOutput {
    assert_hermetic(env);
    assert!(cwd.join(".regal").is_dir(), "regal config dir is staged");
    let config = argv
        .iter()
        .position(|arg| arg == "--config-file")
        .map(|index| PathBuf::from(&argv[index + 1]))
        .expect("regal is always given a config file");
    assert!(config.is_file(), "the config file exists");
    let file = last_file(argv);
    assert!(
        Path::new(&file).is_relative(),
        "paths are workspace-relative"
    );
    let text = std::fs::read_to_string(cwd.join(&file)).expect("read staged file");
    let report = |level: &str, count: u64| {
        format!(
            "{{\"violations\":[{{\"title\":\"use-assignment-operator\",\"description\":\"Prefer :=\",\"category\":\"style\",\"level\":\"{level}\",\"location\":{{\"file\":\"{file}\",\"row\":3,\"col\":3}}}}],\"summary\":{{\"files_scanned\":1,\"files_failed\":1,\"rules_skipped\":0,\"num_violations\":{count}}}}}"
        )
    };
    let done = |code: i32, stdout: String, stderr: &str| ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: stderr.as_bytes().to_vec(),
    };
    if text.contains("errors") {
        return done(3, report("error", 1), "");
    }
    if text.contains("warnings") {
        return done(2, report("warning", 1), "");
    }
    if text.contains("exit0") {
        return done(0, report("error", 1), "");
    }
    if text.contains("garbage") {
        return done(0, "not json".to_owned(), "");
    }
    if text.contains("crash") {
        return done(1, "{\"errors\":[\"parse failure\"]}".to_owned(), "boom\n");
    }
    done(
        0,
        "{\"violations\":[],\"summary\":{\"files_scanned\":1,\"files_failed\":0,\"rules_skipped\":0,\"num_violations\":0}}"
            .to_owned(),
        "",
    )
}

#[test]
pub(super) fn regal_lint_reports_errors_and_warnings_and_never_counts_noise_as_clean() {
    let mut tool = bound_tool(".regal/config.yaml", b"");
    tool.extra_env = vec![("REGAL_DISABLE_VERSION_CHECK".to_owned(), "1".to_owned())];
    let backend = backend_for("regal", tool, regal_behavior);
    assert_eq!(
        backend
            .diagnose("regal", "lint", &single("p/a.rego", "package p\n"))
            .expect("clean"),
        []
    );
    let findings = backend
        .diagnose(
            "regal",
            "lint",
            &single("p/a.rego", "package p\n\nerrors = 1\n"),
        )
        .expect("errors");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "style/use-assignment-operator");
    assert_eq!(findings[0].path, "p/a.rego");
    let warned = backend
        .diagnose(
            "regal",
            "lint",
            &single("p/a.rego", "package p\n\nwarnings = 1\n"),
        )
        .expect("warnings are findings");
    assert_eq!(warned.len(), 1);
    for body in ["package p\n\nexit0 = 1\n", "garbage\n", "crash\n"] {
        assert!(
            backend
                .diagnose("regal", "lint", &single("p/a.rego", body))
                .is_err(),
            "{body}"
        );
    }
}

#[test]
pub(super) fn regal_lint_refuses_url_capabilities_before_spawning() {
    let tool = bound_tool(
        ".regal/config.yaml",
        b"capabilities:\n  from:\n    url: https://example.com/caps.json\n",
    );
    let backend = backend_for("regal", tool, |_, _, _| {
        Err(io::Error::other("regal must not be spawned"))
    });
    let err = backend
        .diagnose("regal", "lint", &single("p/a.rego", "package p\n"))
        .expect_err("url capabilities are refused");
    assert!(err.to_string().contains("capabilities.from.url"), "{err}");
}

#[test]
pub(super) fn regal_lint_with_a_missing_binary_is_an_error() {
    let backend = backend_for("regal", plain_tool(), |_, _, _| {
        Err(io::Error::new(io::ErrorKind::NotFound, "no regal"))
    });
    let _unused = backend
        .diagnose("regal", "lint", &single("a.rego", "package a\n"))
        .unwrap_err();
}

fn opa_dependency_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(opa_dependency_behavior_output(argv, env))
}

fn opa_dependency_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    let mut errors = Vec::new();
    for arg in &argv[2..] {
        let file = arg.to_string_lossy().into_owned();
        if !Path::new(&file).is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("read staged file");
        if text.contains("broken") {
            errors.push(format!(
                "{{\"message\":\"unexpected token\",\"code\":\"rego_parse_error\",\"location\":{{\"file\":\"{file}\",\"row\":2,\"col\":1}}}}",
                file = json_escape(&file)
            ));
        }
    }
    let (code, stderr) = if errors.is_empty() {
        (0i32, String::new())
    } else {
        (1i32, format!("{{\"errors\":[{}]}}", errors.join(",")))
    };
    ChildOutput {
        code: Some(code),
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    }
}

#[test]
pub(super) fn opa_typecheck_never_reports_clean_when_only_a_dependency_is_broken() {
    let backend = backend_for("opa", plain_tool(), opa_dependency_behavior);
    let owned = single("app/app.rego", "package app\n\nx := 1\n");
    let clean = single("lib/base.rego", "package lib\n\ny := 1\n");
    let found = backend
        .diagnose_with_resolve("opa", "typecheck", &owned, &BTreeMap::new(), &clean)
        .expect("clean dependency");
    assert_eq!(found, []);
    let broken = single("lib/base.rego", "package lib\nbroken\n");
    let error = backend
        .diagnose_with_resolve("opa", "typecheck", &owned, &BTreeMap::new(), &broken)
        .expect_err("broken dependency is never clean");
    assert!(error.to_string().contains("lib/base.rego"), "{error}");
    let both = single("app/app.rego", "package app\nbroken\n");
    let owned_error = backend
        .diagnose_with_resolve("opa", "typecheck", &both, &BTreeMap::new(), &broken)
        .expect("owned error");
    assert_eq!(owned_error.len(), 1);
    assert_eq!(owned_error[0].path, "app/app.rego");
}

fn mix_format_behavior(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(mix_format_behavior_output(argv, cwd, env))
}

fn mix_format_behavior_output(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> ChildOutput {
    assert_hermetic(env);
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let relative = Path::new(&file)
        .strip_prefix(cwd)
        .expect("staged under cwd")
        .to_string_lossy()
        .into_owned();
    let check = argv[1] == "--check-formatted";
    if text.contains('*') {
        return ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: format!(
                "mix format failed for file: {relative}\n** (SyntaxError) invalid syntax found on {relative}:2:3:\n    error: syntax error before: '*'\n"
            )
            .into_bytes(),
        };
    }
    if check {
        return ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: format!(
                "** (Mix) mix format failed due to --check-formatted.\nThe following files are not formatted:\n\n\u{1b}[1m\u{1b}[31m{file}\n\u{1b}[0m\n1   -|x=1\n  1 +|x = 1\n"
            )
            .into_bytes(),
        };
    }
    assert_eq!(argv.len(), 2);
    std::fs::write(&file, "x = 1\n").expect("fix writes back");
    ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

fn mix_format_names_bound_config(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(mix_format_names_bound_config_output(argv))
}

fn mix_format_names_bound_config_output(argv: &[OsString]) -> ChildOutput {
    let at = argv
        .iter()
        .position(|arg| arg == "--dot-formatter")
        .expect("mix names its formatter file");
    let config = Path::new(&argv[at + 1]);
    assert!(config.ends_with("core/quality/configs/mix_format/config.exs"));
    assert_eq!(
        std::fs::read(config).expect("staged"),
        b"[line_length: 98]\n"
    );
    ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

#[test]
pub(super) fn mix_format_reads_only_the_bound_formatter_file() {
    let tool = RealTool {
        config_rel: Some("core/quality/configs/mix_format/config.exs".to_owned()),
        tool_files: vec![(
            "core/quality/configs/mix_format/config.exs".to_owned(),
            b"[line_length: 98]\n".to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("mix_format", tool, mix_format_names_bound_config);
    let findings = backend
        .diagnose("mix_format", "format", &single("lib/a.ex", "x = 1\n"))
        .expect("clean");
    assert_eq!(findings, []);
}

#[test]
pub(super) fn mix_format_reports_files_relative_to_its_working_directory() {
    let backend = backend_for("mix_format", plain_tool(), mix_format_behavior);
    let findings = backend
        .diagnose("mix_format", "format", &single("lib/a.ex", "x=1\n"))
        .expect("unformatted");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "lib/a.ex");
    assert_eq!(findings[0].message, "file is not formatted");
    let syntax = backend
        .diagnose("mix_format", "format", &single("lib/a.ex", "x = 1\ny *\n"))
        .expect("syntax error");
    assert_eq!(syntax.len(), 1);
    assert_eq!(syntax[0].path, "lib/a.ex");
    assert_eq!(syntax[0].rule_id, "syntax");
    assert_eq!(syntax[0].message, "syntax error before: '*'");
    assert_eq!(syntax[0].start_byte, Some(8));
}

#[test]
pub(super) fn mix_format_fix_keeps_a_file_it_could_not_parse() {
    let backend = backend_for("mix_format", plain_tool(), mix_format_behavior);
    let fixed = backend
        .apply_fix("mix_format", "a.ex", "x=1\n", "format")
        .expect("fix round");
    assert_eq!(fixed, "x = 1\n");
    let broken = "x = 1\ny *\n";
    let kept = backend
        .apply_fix("mix_format", "a.ex", broken, "format")
        .expect("fix round");
    assert_eq!(kept, broken);
}
