use super::real_fixtures::*;
use super::*;
use crate::FileInput;
use core::fmt::Write as _;
use quality_result::encode_validated;
use quality_result::proto::Convergence;
use quality_result::proto::Diagnostic;
use quality_result::proto::FileEdits;
use std::fs;

pub(super) fn markdown_links(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let mut out = String::new();
    let mut index = 0;
    while index < argv.len() {
        if argv[index] == "--source" {
            let mapping = argv[index + 1].to_string_lossy().into_owned();
            let (workspace, absolute) = mapping
                .split_once('=')
                .ok_or_else(|| io::Error::other("--source maps WS=ABS"))?;
            let bytes = fs::read(absolute)?;
            let text = String::from_utf8(bytes).map_err(io::Error::other)?;
            if text.contains("BROKEN") {
                writeln!(out, "{{\"path\":\"{workspace}\",\"line\":2,\"kind\":\"heading-hierarchy\",\"message\":\"link target nope.md does not match a checked source\"}}").map_err(io::Error::other)?;
            }
            index += 1;
        }
        index += 1;
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: out.into_bytes(),
        stderr: Vec::new(),
    })
}

pub(super) fn markdown_broken(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused = last_file(argv);
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"markdown_check: bad usage".to_vec(),
    })
}

pub(super) fn rustfmt_hinted(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let config = argv
        .windows(2)
        .find(|pair| pair[0] == "--config-path")
        .map(|pair| pair[1].clone())
        .expect("rustfmt passes --config-path");
    if !config.to_string_lossy().ends_with("hint.toml") {
        return Err(io::Error::other("hinted config reaches the tool"));
    }
    if !Path::new(&config).is_file() {
        return Err(io::Error::other("hinted config is materialized"));
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn rustfmt_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let config = argv
        .windows(2)
        .find(|pair| pair[0] == "--config-path")
        .map(|pair| pair[1].clone())
        .expect("rustfmt passes --config-path");
    if !Path::new(&config).is_file() {
        return Err(io::Error::other("bound config is materialized"));
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn failing_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused = last_file(argv);
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"syntax error".to_vec(),
    })
}

pub(super) fn deleting_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fs::remove_file(last_file(argv))?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn binary_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fs::write(last_file(argv), b"\xff")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
pub(super) fn real_spawn_reports_missing_binaries() {
    let _unused = quality_spawn::spawn(
        &[OsString::from("/nonexistent-dx-tool-binary")],
        Path::new("/tmp"),
        &[],
    )
    .expect_err("missing binary fails");
}

#[test]
pub(super) fn supports_follows_resolution() {
    let backend = backend_for("rustfmt", plain_tool(), rustfmt_defaults);
    assert!(backend.supports("rustfmt"));
    assert!(!backend.supports("lint-a"));
}

#[test]
pub(super) fn rustfmt_pipeline_fixes_dirty_files_to_stable() {
    let backend = backend_for("rustfmt", rustfmt_tool(), roundtrip_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x  \ny\t")];
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("real pipeline");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.completed_rounds, 2);
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].tool_id, "rustfmt");
    assert_eq!(
        result.initial_diagnostics[0].message,
        "file is not formatted"
    );
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert!(result.initial_diagnostics.iter().all(|item| item.fixable));
    assert_eq!(result.replacements.len(), 1);
    assert_eq!(result.replacements[0].edits[0].start_byte, 1);
    assert_eq!(result.replacements[0].edits[0].end_byte, 6);
    assert_eq!(result.replacements[0].edits[0].replacement, b"\ny");
    let _unused = encode_validated(&result).expect("result encodes");
}

#[test]
pub(super) fn rustfmt_fix_keeps_module_siblings_available() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/lib.rs", "src/child.rs"])];
    let files = vec![
        file("src/lib.rs", "mod child;\npub fn f( ){ }  \n"),
        file("src/child.rs", "pub fn child() {}\n"),
    ];
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("real pipeline");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.replacements.len(), 1);
    assert_eq!(result.replacements[0].path, "src/lib.rs");
}

#[test]
pub(super) fn rustfmt_crate_root_with_unformatted_modules_is_fixable_for_every_producer() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let stages = vec![stage(
        "rustfmt",
        &["rust"],
        &["src/lib.rs", "src/candidate.rs"],
    )];
    let files = vec![
        file("src/lib.rs", "pub mod candidate;\npub fn f( ){ }  \n"),
        file("src/candidate.rs", "pub fn candidate() {}  \n"),
    ];
    let forwarder = run_real_pipeline(
        "//deploy/private/release:x",
        "format",
        &stages,
        &files,
        &backend,
    )
    .expect("forwarder pipeline");
    assert_eq!(forwarder.convergence, i32::from(Convergence::Stable));
    assert_eq!(forwarder.initial_diagnostics.len(), 2);
    assert!(
        forwarder
            .initial_diagnostics
            .iter()
            .all(|item| item.fixable)
    );
    assert_eq!(forwarder.terminal_diagnostics, Vec::<Diagnostic>::new());
    let paths: BTreeSet<&str> = forwarder
        .replacements
        .iter()
        .map(|item| item.path.as_str())
        .collect();
    assert_eq!(paths, BTreeSet::from(["src/candidate.rs", "src/lib.rs"]));
    let upstream = run_real_pipeline(
        "//deploy/private/release:x_upstream",
        "format",
        &stages,
        &files,
        &backend,
    )
    .expect("upstream pipeline");
    assert!(upstream.initial_diagnostics.iter().all(|item| item.fixable));
    assert_eq!(upstream.replacements, forwarder.replacements);
}

#[test]
pub(super) fn rustfmt_supporting_modules_resolve_but_are_never_owned() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/lib.rs"])];
    let files = vec![file("src/lib.rs", "mod child;  \n")];
    let siblings = vec![
        file("src/child.rs", "mod grand;  \n"),
        file("src/child/grand.rs", "pub fn g() {}  \n"),
    ];
    let result = run_real_pipeline_with_siblings(
        "//core/quality:test",
        "format",
        &stages,
        &files,
        &siblings,
        &backend,
    )
    .expect("real pipeline");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].path, "src/lib.rs");
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.replacements.len(), 1);
    assert_eq!(result.replacements[0].path, "src/lib.rs");
}

#[test]
pub(super) fn rustfmt_missing_module_fails_with_rustfmt_stderr() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/lib.rs"])];
    let files = vec![file("src/lib.rs", "mod child;\n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("missing module fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    let text = err.to_string();
    let head = format!(
        "tool execution failed for rustfmt: rustfmt failed with exit 1: Error writing files: \
         failed to resolve mod `child`: {} does not exist",
        Path::new("src").join("child.rs").display()
    );
    assert!(text.starts_with(&head), "{text}");
    assert!(
        text.strip_prefix(head.as_str())
            .is_some_and(|rest| rest.starts_with(" (config rustfmt.toml): Error writing files")),
        "{text}"
    );
}

#[test]
pub(super) fn rustfmt_fix_without_context_reports_the_missing_module() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let err = backend
        .apply_fix("rustfmt", "src/lib.rs", "mod child;  \n", "format")
        .expect_err("missing module is not a no-op fix");
    let missing = format!(
        "failed to resolve mod `child`: {} does not exist",
        Path::new("src").join("child.rs").display()
    );
    assert!(err.to_string().contains(&missing), "{err}");
}

#[test]
pub(super) fn rustfmt_fix_formats_the_passed_text_of_the_fixed_file() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let known = BTreeSet::from(["src/lib.rs".to_owned(), "src/child.rs".to_owned()]);
    let fixed = backend
        .apply_fix_in_context("rustfmt", "src/lib.rs", "mod child;  \n", "format", &known)
        .expect("passed text wins");
    assert_eq!(fixed, "mod child;\n");
}

#[test]
pub(super) fn rustfmt_fix_stages_child_modules_as_empty_placeholders() {
    let backend = backend_for("rustfmt", rustfmt_tool(), placeholder_children_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/lib.rs", "src/child.rs"])];
    let files = vec![
        file("src/lib.rs", "mod child;  \n"),
        file("src/child.rs", "pub fn c() {}  \n"),
    ];
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("lib.rs is fixed against a placeholder child");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    let paths: Vec<&str> = result
        .replacements
        .iter()
        .map(|replacement| replacement.path.as_str())
        .collect();
    assert_eq!(paths, ["src/child.rs", "src/lib.rs"]);
}

#[test]
pub(super) fn placeholders_cover_the_other_known_files_with_the_extensions() {
    let known: BTreeSet<String> = [
        "src/lib.rs",
        "src/child.rs",
        "src/nested/mod.rs",
        "README.md",
        "app.py",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(
        real_fix::placeholders("src/lib.rs", &known, &["rs"]),
        BTreeMap::from([
            ("src/child.rs".to_owned(), String::new()),
            ("src/nested/mod.rs".to_owned(), String::new()),
        ])
    );
}

#[test]
pub(super) fn rustfmt_parent_relative_path_module_is_formatted() {
    let backend = backend_for("rustfmt", rustfmt_tool(), module_rustfmt);
    let stages = vec![stage(
        "rustfmt",
        &["rust"],
        &["src/lib.rs", "shared/util.rs"],
    )];
    let files = vec![
        file("src/lib.rs", "#[path = \"../shared/util.rs\"]\nmod util;\n"),
        file("shared/util.rs", "pub fn u() {}  \n"),
    ];
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("path module is matched");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    let paths: Vec<&str> = result
        .replacements
        .iter()
        .map(|replacement| replacement.path.as_str())
        .collect();
    assert_eq!(paths, ["shared/util.rs"]);
}

#[test]
pub(super) fn rustfmt_syntax_errors_keep_the_input_and_stay_diagnostics() {
    let backend = backend_for("rustfmt", rustfmt_tool(), unclosed_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/lib.rs", "src/child.rs"])];
    let files = vec![
        file("src/lib.rs", "mod child;  \n"),
        file("src/child.rs", "fn f( {\n"),
    ];
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("syntax errors are diagnostics");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    let paths: Vec<&str> = result
        .replacements
        .iter()
        .map(|replacement| replacement.path.as_str())
        .collect();
    assert_eq!(paths, ["src/lib.rs"]);
    assert_eq!(result.terminal_diagnostics.len(), 1);
    assert!(
        result
            .terminal_diagnostics
            .iter()
            .all(|diagnostic| diagnostic.path == "src/child.rs"
                && diagnostic.message.contains("unclosed delimiter"))
    );
}

#[test]
pub(super) fn rustfmt_unparsable_supporting_module_fails_the_check() {
    let backend = backend_for("rustfmt", rustfmt_tool(), unclosed_rustfmt);
    let stages = vec![stage("rustfmt", &["rust"], &["src/lib.rs"])];
    let files = vec![file("src/lib.rs", "mod child;\n")];
    let siblings = vec![file("src/child.rs", "fn f( {\n")];
    let err = run_real_pipeline_with_siblings(
        "//core/quality:test",
        "format",
        &stages,
        &files,
        &siblings,
        &backend,
    )
    .expect_err("supporting syntax errors are not hidden");
    assert!(
        err.to_string()
            .contains("rustfmt cannot parse supporting file src/child.rs"),
        "{err}"
    );
}

#[test]
pub(super) fn vale_pipeline_reports_without_rewriting() {
    let tool = RealTool {
        config_rel: Some("vdir/.vale.ini".to_owned()),
        tool_files: vec![(
            "vdir/.vale.ini".to_owned(),
            b"StylesPath = styles\n".to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("vale", tool, vale_hinted);
    let stages = vec![stage("vale", &["markdown"], &["doc.md"])];
    let files = vec![file("doc.md", "aaa cotton bbb\n")];
    let result = run_real_pipeline("//core/quality:test", "lint", &stages, &files, &backend)
        .expect("real pipeline");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.completed_rounds, 1);
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].rule_id, "Test.Cotton");
    assert_eq!(
        (
            result.initial_diagnostics[0].start_byte,
            result.initial_diagnostics[0].end_byte
        ),
        (Some(4), Some(10))
    );
    assert!(!result.initial_diagnostics[0].fixable);
    assert_eq!(result.terminal_diagnostics.len(), 1);
    assert_eq!(result.replacements, Vec::<FileEdits>::new());
    let _unused = encode_validated(&result).expect("result encodes");
}

#[test]
pub(super) fn markdown_check_reports_workspace_keyed_findings() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let mut inputs = BTreeMap::new();
    let _guide = inputs.insert("doc/guide.md".to_owned(), "# Guide\n\nBROKEN\n".to_owned());
    let _readme = inputs.insert("README.md".to_owned(), "# Readme\n".to_owned());
    let findings = backend
        .diagnose("markdown_check", "lint", &inputs)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "markdown_check");
    assert_eq!(findings[0].rule_id, "heading-hierarchy");
    assert_eq!(findings[0].path, "doc/guide.md");
    assert_eq!(findings[0].start_byte, Some(8));
    assert_eq!(findings[0].end_byte, Some(8));
    assert!(!findings[0].fixable);
}

#[test]
pub(super) fn markdown_check_pipeline_is_stable_without_rewriting() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let stages = vec![stage("markdown_check", &["markdown"], &["doc/guide.md"])];
    let files = vec![file("doc/guide.md", "# Guide\n\nBROKEN\n")];
    let result = run_real_pipeline("//core/quality:test", "lint", &stages, &files, &backend)
        .expect("real pipeline");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.completed_rounds, 1);
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].tool_id, "markdown_check");
    assert_eq!(result.terminal_diagnostics.len(), 1);
    assert_eq!(result.replacements, Vec::<FileEdits>::new());
    let _unused = encode_validated(&result).expect("result encodes");
}

pub(super) fn markdown_without_sibling_flag(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    if argv.iter().any(|arg| arg == "--sibling") {
        return Ok(ChildOutput {
            code: Some(2),
            stdout: Vec::new(),
            stderr: b"unknown argument: --sibling\n".to_vec(),
        });
    }
    markdown_links(argv, cwd, env)
}

#[test]
pub(super) fn markdown_siblings_stay_off_the_checker_invocation() {
    let backend = backend_for(
        "markdown_check",
        plain_tool(),
        markdown_without_sibling_flag,
    );
    let mut siblings = BTreeMap::new();
    let _unused = siblings.insert("LICENSE".to_owned(), "license text\n".to_owned());
    let found = backend
        .diagnose_with_siblings(
            "markdown_check",
            "lint",
            &single("doc/guide.md", "# Guide\n\nBROKEN\n"),
            &siblings,
        )
        .expect("diagnosed");
    assert_eq!(found.len(), 1);
}

#[test]
pub(super) fn markdown_siblings_stay_out_of_snapshots_and_stages() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let stages = vec![stage("markdown_check", &["markdown"], &["doc/guide.md"])];
    let files = vec![file("doc/guide.md", "# Guide\n")];
    let siblings = vec![file("LICENSE", "license text\n")];
    let result = run_real_pipeline_with_siblings(
        "//core/quality:test",
        "lint",
        &stages,
        &files,
        &siblings,
        &backend,
    )
    .expect("real pipeline");
    assert_eq!(result.initial_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.original_snapshot.len(), 1);
    assert_eq!(result.original_snapshot[0].path, "doc/guide.md");
    assert_eq!(result.terminal_snapshot.len(), 1);
    assert_eq!(result.replacements, Vec::<FileEdits>::new());
    let _unused = encode_validated(&result).expect("result encodes");
}

#[test]
fn resolve_inputs_are_staged_but_never_become_quality_sources() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let stages = vec![stage("markdown_check", &["markdown"], &["doc/guide.md"])];
    let files = vec![file("doc/guide.md", "# Guide\n")];
    let siblings = vec![file("LICENSE", "license\n")];
    let resolve = vec![file("doc/target.md", "# Target\n")];
    let result = run_real_pipeline_with_resolve(
        "//core/quality:test",
        "lint",
        &stages,
        &files,
        &siblings,
        &resolve,
        &backend,
    )
    .expect("resolve pipeline");
    assert_eq!(result.original_snapshot.len(), 1);
    assert_eq!(result.original_snapshot[0].path, "doc/guide.md");
    assert_eq!(result.initial_diagnostics, Vec::<Diagnostic>::new());
    for duplicate in [
        vec![file("doc/guide.md", "duplicate")],
        vec![file("LICENSE", "duplicate")],
        vec![
            file("doc/target.md", "first"),
            file("doc/target.md", "second"),
        ],
    ] {
        assert!(matches!(
            run_real_pipeline_with_resolve(
                "//core/quality:test",
                "lint",
                &stages,
                &files,
                &siblings,
                &duplicate,
                &backend
            ),
            Err(RunnerError::DuplicateFile { .. })
        ));
    }
    let invalid = vec![FileInput {
        path: "doc/target.md".to_owned(),
        bytes: vec![0xff],
    }];
    assert_eq!(
        run_real_pipeline_with_resolve(
            "//core/quality:test",
            "lint",
            &stages,
            &files,
            &siblings,
            &invalid,
            &backend
        ),
        Err(RunnerError::InvalidUtf8 {
            path: "doc/target.md".to_owned(),
            reason: "invalid utf-8 sequence of 1 bytes from index 0".to_owned(),
        })
    );
}

#[test]
pub(super) fn sibling_colliding_with_a_source_fails() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let stages = vec![stage("markdown_check", &["markdown"], &["doc/guide.md"])];
    let files = vec![file("doc/guide.md", "# Guide\n")];
    let siblings = vec![file("doc/guide.md", "other\n")];
    assert_eq!(
        run_real_pipeline_with_siblings(
            "//core/quality:test",
            "lint",
            &stages,
            &files,
            &siblings,
            &backend
        ),
        Err(RunnerError::DuplicateFile {
            path: "doc/guide.md".to_owned(),
        })
    );
}

#[test]
pub(super) fn sibling_non_utf8_fails() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let stages = vec![stage("markdown_check", &["markdown"], &["doc/guide.md"])];
    let files = vec![file("doc/guide.md", "# Guide\n")];
    let siblings = vec![FileInput {
        path: "LICENSE".to_owned(),
        bytes: vec![0xff],
    }];
    assert_eq!(
        run_real_pipeline_with_siblings(
            "//core/quality:test",
            "lint",
            &stages,
            &files,
            &siblings,
            &backend
        ),
        Err(RunnerError::InvalidUtf8 {
            path: "LICENSE".to_owned(),
            reason: "invalid utf-8 sequence of 1 bytes from index 0".to_owned(),
        })
    );
}

#[test]
pub(super) fn stage_naming_a_sibling_fails_missing_file() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_links);
    let stages = vec![stage(
        "markdown_check",
        &["markdown"],
        &["doc/guide.md", "LICENSE"],
    )];
    let files = vec![file("doc/guide.md", "# Guide\n")];
    let siblings = vec![file("LICENSE", "license text\n")];
    assert_eq!(
        run_real_pipeline_with_siblings(
            "//core/quality:test",
            "lint",
            &stages,
            &files,
            &siblings,
            &backend
        ),
        Err(RunnerError::MissingFile {
            path: "LICENSE".to_owned(),
        })
    );
}

#[test]
pub(super) fn markdown_check_failure_fails_the_action() {
    let backend = backend_for("markdown_check", plain_tool(), markdown_broken);
    let err = backend
        .diagnose(
            "markdown_check",
            "lint",
            &single("doc/guide.md", "# Guide\n"),
        )
        .expect_err("exit 2 fails");
    assert!(matches!(err, RunnerError::ToolOutput { .. }));
    assert!(err.to_string().contains("findings exist only on exit 0"));
}

#[test]
pub(super) fn unknown_stage_tool_fails_real_validation() {
    let backend = backend_for("rustfmt", plain_tool(), rustfmt_defaults);
    let stages = vec![stage("nope", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x\n")];
    assert_eq!(
        run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend),
        Err(RunnerError::UnknownTool {
            tool_id: "nope".to_owned(),
        })
    );
}

#[test]
pub(super) fn buildifier_lint_keeps_only_categorized_warnings() {
    let backend = backend_for("buildifier", plain_tool(), buildifier_plain);
    let findings = backend
        .diagnose("buildifier", "lint", &single("a.bzl", "x = 1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "module-docstring");
    assert_eq!(findings[0].start_byte, Some(0));
}

#[test]
pub(super) fn buildifier_format_keeps_only_format_findings() {
    let backend = backend_for("buildifier", plain_tool(), buildifier_plain);
    let findings = backend
        .diagnose("buildifier", "format", &single("a.bzl", "x = 1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "");
    assert_eq!(findings[0].message, "file is not formatted");
}

#[test]
pub(super) fn buildifier_syntax_errors_survive_both_capabilities() {
    for capability in ["lint", "format"] {
        let backend = backend_for("buildifier", plain_tool(), buildifier_invalid);
        let findings = backend
            .diagnose("buildifier", capability, &single("BUILD.bazel", "load(\n"))
            .expect("diagnosed");
        assert_eq!(findings.len(), 1, "{capability}");
        assert!(findings[0].message.contains("syntax error"), "{capability}");
        assert_eq!(findings[0].start_byte, Some(5), "{capability}");
    }
}

#[test]
pub(super) fn buildifier_finds_the_workspace_root_above_staged_files() {
    let backend = backend_for("buildifier", plain_tool(), buildifier_in_workspace);
    let findings = backend
        .diagnose("buildifier", "lint", &single("pkg/a.bzl", "x = 1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
pub(super) fn buildifier_hint_runs_from_the_config_dir() {
    let tool = RealTool {
        config_rel: Some("cfg/.buildifier.json".to_owned()),
        tool_files: vec![("cfg/.buildifier.json".to_owned(), b"{}".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("buildifier", tool, buildifier_hinted);
    let findings = backend
        .diagnose("buildifier", "lint", &single("a.bzl", "x = 1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
pub(super) fn taplo_lint_reports_syntax_blocks() {
    let backend = backend_for("taplo", plain_tool(), taplo_either);
    let findings = backend
        .diagnose("taplo", "lint", &single("a.toml", "a = 1\nb = \n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "taplo");
}

#[test]
pub(super) fn taplo_format_reports_unformatted_files() {
    let tool = RealTool {
        config_rel: Some("taplo.toml".to_owned()),
        tool_files: vec![("taplo.toml".to_owned(), b"".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("taplo", tool, taplo_either);
    let findings = backend
        .diagnose("taplo", "format", &single("a.toml", "a=1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].message, "file is not formatted");
}

#[test]
pub(super) fn taplo_config_that_is_a_source_uses_pipeline_text() {
    let tool = RealTool {
        config_rel: Some(".taplo.toml".to_owned()),
        tool_files: vec![(".taplo.toml".to_owned(), b"a = 1\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("taplo", tool, taplo_reads_disk);
    let findings = backend
        .diagnose("taplo", "format", &single(".taplo.toml", "a=1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
pub(super) fn taplo_fix_of_a_config_source_uses_pipeline_text() {
    let tool = RealTool {
        config_rel: Some(".taplo.toml".to_owned()),
        tool_files: vec![(".taplo.toml".to_owned(), b"b=2\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("taplo", tool, taplo_reads_disk);
    let fixed = backend
        .apply_fix("taplo", ".taplo.toml", "a=1\n", "format")
        .expect("fixed");
    assert_eq!(fixed, "a = 1\n");
}

#[test]
pub(super) fn taplo_pipeline_formats_a_config_source_to_stable() {
    let tool = RealTool {
        config_rel: Some(".taplo.toml".to_owned()),
        tool_files: vec![(".taplo.toml".to_owned(), b"a = 1\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("taplo", tool, taplo_reads_disk);
    let stages = vec![stage("taplo", &["format"], &[".taplo.toml"])];
    let files = vec![file(".taplo.toml", "a=1\n")];
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("real pipeline");
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert!(result.initial_diagnostics.iter().all(|item| item.fixable));
    assert_eq!(result.replacements.len(), 1);
    let _unused = encode_validated(&result).expect("result encodes");
}

#[test]
pub(super) fn rustfmt_hinted_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("hint.toml".to_owned()),
        edition: Some("2021".to_owned()),
        tool_files: vec![("hint.toml".to_owned(), b"".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("rustfmt", tool, rustfmt_hinted);
    let findings = backend
        .diagnose(
            "rustfmt",
            "format",
            &single("src/main.rs", "fn main() {}\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings, Vec::<Diagnostic>::new());
}

#[test]
pub(super) fn rustfmt_without_a_bound_config_fails_the_action() {
    let tool = RealTool {
        config_rel: None,
        ..rustfmt_tool()
    };
    let backend = backend_for("rustfmt", tool, rustfmt_defaults);
    let err = backend
        .diagnose(
            "rustfmt",
            "format",
            &single("src/main.rs", "fn main() {}\n"),
        )
        .expect_err("no config fails");
    assert!(err.to_string().contains("no bound config"));
}

pub(super) fn rustfmt_edition_passthrough(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let edition = argv
        .windows(2)
        .find(|pair| pair[0] == "--edition")
        .map(|pair| pair[1].clone())
        .expect("rustfmt passes --edition");
    if edition != "2018" {
        return Err(io::Error::other("caller edition reaches the tool"));
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
pub(super) fn rustfmt_caller_edition_reaches_the_tool() {
    let tool = RealTool {
        edition: Some("2018".to_owned()),
        ..bound_tool("rustfmt.toml", b"")
    };
    let backend = backend_for("rustfmt", tool, rustfmt_edition_passthrough);
    let findings = backend
        .diagnose(
            "rustfmt",
            "format",
            &single("src/main.rs", "fn main() {}\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings, Vec::<Diagnostic>::new());
}

#[test]
pub(super) fn rustfmt_without_edition_fails_the_action() {
    let backend = backend_for("rustfmt", bound_tool("rustfmt.toml", b""), rustfmt_defaults);
    let err = backend
        .diagnose(
            "rustfmt",
            "format",
            &single("src/main.rs", "fn main() {}\n"),
        )
        .expect_err("missing edition fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("request tool edition"));
    let fix_err = backend
        .apply_fix("rustfmt", "src/main.rs", "fn main() {}\n", "format")
        .expect_err("missing edition fails");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
    assert!(fix_err.to_string().contains("request tool edition"));
}

pub(super) fn gofumpt_lang_passthrough(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    if argv.get(1) != Some(&OsString::from("-lang=go1.26")) {
        return Err(io::Error::other(
            "the aspect's Go language version reaches gofumpt",
        ));
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
pub(super) fn gofumpt_check_and_fix_share_the_caller_lang() {
    let backend = backend_for("gofumpt", gofumpt_tool(), gofumpt_lang_passthrough);
    let findings = backend
        .diagnose("gofumpt", "format", &single("a.go", "package a\n"))
        .expect("diagnosed");
    assert_eq!(findings, Vec::<Diagnostic>::new());
    let _unused = backend
        .apply_fix("gofumpt", "a.go", "package a\n", "format")
        .expect("fixed");
}

#[test]
pub(super) fn gofumpt_without_lang_fails_the_action() {
    let backend = backend_for("gofumpt", plain_tool(), gofumpt_lang_passthrough);
    let err = backend
        .diagnose("gofumpt", "format", &single("a.go", "package a\n"))
        .expect_err("missing lang fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("--tool-edition"));
    let fix_err = backend
        .apply_fix("gofumpt", "a.go", "package a\n", "format")
        .expect_err("missing lang fails");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
    assert!(fix_err.to_string().contains("--tool-edition"));
}

pub(super) fn no_spawn(
    _: &[OsString],
    _: &Path,
    _: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    panic!("delegated check must not spawn")
}

#[test]
pub(super) fn clippy_delegated_parses_upstream_file_without_spawning() {
    let fixture = upstream_file("warn", DELEGATED_CLIPPY_WARN);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("clippy", delegated_tool(path.clone()), no_spawn);
    let findings = backend
        .diagnose(
            "clippy",
            "lint",
            &single("src/main.rs", "let y = v.len() == 0;\n"),
        )
        .expect("diagnosed");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "clippy::len_zero");
    assert_eq!(
        (findings[0].start_byte, findings[0].end_byte),
        (Some(8), Some(20))
    );
    assert_eq!(findings[0].path, "src/main.rs");
    assert!(!findings[0].fixable);
}

#[test]
pub(super) fn clippy_delegated_related_context_resolves_against_declared_files() {
    let report = concat!(
        r#"{"$message_type":"diagnostic","message":"mismatched types","code":{"code":"E0308","explanation":null},"level":"warning","spans":["#,
        r#"{"file_name":"src/a.rs","byte_start":0,"byte_end":1,"line_start":1,"line_end":1,"column_start":1,"column_end":2,"is_primary":true,"text":[],"label":"expected `i32`","suggested_replacement":null,"suggestion_applicability":null,"expansion":null},"#,
        r#"{"file_name":"src/b.rs","byte_start":0,"byte_end":1,"line_start":2,"line_end":2,"column_start":2,"column_end":3,"is_primary":false,"text":[],"label":"defined here","suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"#,
        r#""children":[{"message":"see std","code":null,"level":"note","spans":[{"file_name":"/rustc/x/core.rs","byte_start":0,"byte_end":1,"line_start":1,"line_end":1,"column_start":1,"column_end":2,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}],"rendered":null}"#
    );
    let fixture = upstream_file("related", report);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("clippy", delegated_tool(path.clone()), no_spawn);
    let mut files = single("src/a.rs", "let x;\n");
    let _unused = files.insert("src/b.rs".to_owned(), "a\r\n\u{e9}y\n".to_owned());
    let findings = backend
        .diagnose("clippy", "lint", &files)
        .expect("diagnosed");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(findings.len(), 1);
    let related = &findings[0].related;
    assert_eq!(related.len(), 3);
    assert_eq!(related[0].path, "src/a.rs");
    assert_eq!(related[1].path, "src/b.rs");
    assert_eq!(
        (related[1].start_byte, related[1].end_byte),
        (Some(5), Some(6))
    );
    assert_eq!(related[2].path, "");
    assert_eq!(related[2].message, "see std");
    assert!(!findings[0].fixable);
}

#[test]
pub(super) fn clippy_delegated_fix_applies_machine_applicable_suggestions() {
    let fixture = upstream_file("fix", DELEGATED_CLIPPY_WARN);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("clippy", delegated_tool(path.clone()), no_spawn);
    let stages = vec![stage("clippy", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "let y = v.len() == 0;\n")];
    let result = run_real_pipeline("//core/quality:test", "lint", &stages, &files, &backend)
        .expect("machine applicable suggestion applies");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(result.replacements.len(), 1);
    assert_eq!(
        result.replacements[0].edits[0].replacement,
        b"!v.is_empty()"
    );
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert!(result.initial_diagnostics[0].fixable);
    assert_eq!(result.initial_diagnostics[0].unfixable_reason, "");
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
}

#[test]
pub(super) fn clippy_delegated_fix_places_remaining_findings_on_the_fixed_text() {
    let body = [
        r#"{"$message_type":"diagnostic","message":"this match could be replaced by its body itself","code":{"code":"clippy::match_single_binding","explanation":null},"level":"warning","spans":[{"file_name":"src/main.rs","byte_start":0,"byte_end":23,"line_start":1,"line_end":3,"column_start":1,"column_end":2,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"consider using the match body instead","code":null,"level":"help","spans":[{"file_name":"src/main.rs","byte_start":0,"byte_end":23,"line_start":1,"line_end":3,"column_start":1,"column_end":2,"is_primary":true,"text":[],"label":null,"suggested_replacement":"{}","suggestion_applicability":"MachineApplicable","expansion":null}],"children":[],"rendered":null}],"rendered":null}"#,
        r#"{"$message_type":"diagnostic","message":"length comparison to zero","code":{"code":"clippy::len_zero","explanation":null},"level":"warning","spans":[{"file_name":"src/main.rs","byte_start":32,"byte_end":44,"line_start":4,"line_end":4,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}"#,
        r#"{"$message_type":"diagnostic","message":"wildcard match arm","code":{"code":"clippy::wildcard_in_or_patterns","explanation":null},"level":"warning","spans":[{"file_name":"src/main.rs","byte_start":14,"byte_end":21,"line_start":2,"line_end":2,"column_start":5,"column_end":12,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}"#,
    ]
    .join("\n");
    let fixture = upstream_file("shift", &body);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("clippy", delegated_tool(path.clone()), no_spawn);
    let stages = vec![stage("clippy", &["rust"], &["src/main.rs"])];
    let files = vec![file(
        "src/main.rs",
        "match x {\n    _ => {}\n}\nlet y = v.len() == 0;\n",
    )];
    let result = run_real_pipeline("//core/quality:test", "lint", &stages, &files, &backend)
        .expect("a fix that removes lines keeps later findings placeable");
    fs::remove_file(&path).expect("remove upstream fixture");
    let fixed = "{}\nlet y = v.len() == 0;\n";
    let start = fixed
        .find("v.len() == 0")
        .expect("finding text survives the fix");
    let placed: BTreeSet<_> = result
        .terminal_diagnostics
        .iter()
        .map(|item| (item.rule_id.as_str(), item.start_byte, item.end_byte))
        .collect();
    assert_eq!(
        placed,
        BTreeSet::from([
            (
                "clippy::len_zero",
                u64::try_from(start).ok(),
                u64::try_from(start + "v.len() == 0".len()).ok()
            ),
            (
                "clippy::wildcard_in_or_patterns",
                Some(0),
                u64::try_from("{}".len()).ok()
            ),
        ]),
        "a finding after the fix moves with its text; one inside it covers the replacement"
    );
}

#[test]
pub(super) fn clippy_delegated_fix_applies_maybe_incorrect_only_with_unsafe() {
    let body = DELEGATED_CLIPPY_WARN.replace("MachineApplicable", "MaybeIncorrect");
    let fixture = upstream_file("unsafe", &body);
    let path = fixture.path().to_path_buf();
    let source = "let y = v.len() == 0;\n";
    let stages = vec![stage("clippy", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", source)];
    let safe = run_real_pipeline(
        "//core/quality:test",
        "lint",
        &stages,
        &files,
        &backend_for("clippy", delegated_tool(path.clone()), no_spawn),
    )
    .expect("safe run keeps the unsafe suggestion out");
    let risky = run_real_pipeline(
        "//core/quality:test",
        "lint",
        &stages,
        &files,
        &backend_for("clippy", delegated_tool(path.clone()), no_spawn).with_unsafe_fixes(true),
    )
    .expect("unsafe run applies the suggestion");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(safe.replacements, Vec::new());
    assert_eq!(safe.terminal_diagnostics.len(), 1);
    assert!(!safe.initial_diagnostics[0].fixable);
    assert_eq!(safe.initial_diagnostics[0].unfixable_reason, "no_change");
    assert_eq!(risky.replacements[0].edits[0].replacement, b"!v.is_empty()");
    assert!(risky.initial_diagnostics[0].fixable);
    assert_eq!(risky.terminal_diagnostics, Vec::<Diagnostic>::new());
}

#[test]
pub(super) fn clippy_delegated_missing_file_fails_the_action() {
    let scratch = dx_test_scratch::tempdir("dx-delegated-clippy-");
    let missing = scratch.path().join("absent");
    let backend = backend_for("clippy", delegated_tool(missing), no_spawn);
    let _unused = backend
        .diagnose(
            "clippy",
            "lint",
            &single("src/main.rs", "let y = v.len() == 0;\n"),
        )
        .expect_err("missing upstream diagnostics fail");
}

#[test]
pub(super) fn clippy_delegated_empty_file_reports_no_findings() {
    let fixture = upstream_file("empty", "");
    let path = fixture.path().to_path_buf();
    let backend = backend_for("clippy", delegated_tool(path.clone()), no_spawn);
    let findings = backend
        .diagnose(
            "clippy",
            "lint",
            &single("src/main.rs", "let y = v.len() == 0;\n"),
        )
        .expect("diagnosed");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(findings, Vec::<Diagnostic>::new());
}

#[test]
pub(super) fn rustc_delegated_parses_upstream_file_without_spawning() {
    let fixture = upstream_file("rustc-warn", DELEGATED_RUSTC_WARN);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("rustc", delegated_tool(path.clone()), no_spawn);
    let findings = backend
        .diagnose(
            "rustc",
            "typecheck",
            &single("src/main.rs", "fn f(x: i32) {}\nfn g() { f(\"oops\"); }\n"),
        )
        .expect("diagnosed");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "E0308");
    assert_eq!(
        (findings[0].start_byte, findings[0].end_byte),
        (Some(28), Some(32))
    );
    assert_eq!(findings[0].path, "src/main.rs");
    assert!(!findings[0].fixable);
}

#[test]
pub(super) fn rustc_delegated_fix_is_check_only() {
    let fixture = upstream_file("rustc-fix", DELEGATED_RUSTC_WARN);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("rustc", delegated_tool(path.clone()), no_spawn);
    let text = "fn f(x: i32) {}\nfn g() { f(\"oops\"); }\n";
    let patched = backend
        .apply_fix("rustc", "src/main.rs", text, "typecheck")
        .expect("check-only keeps input");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(patched, text);
}

#[test]
pub(super) fn clang_tidy_without_upstream_context_fails_closed() {
    let backend = backend_for("clang_tidy", plain_tool(), no_spawn);
    let error = backend
        .diagnose(
            "clang_tidy",
            "lint",
            &single("a.c", "int check(int value) {\n  return value;\n}\n"),
        )
        .expect_err("direct clang-tidy without compilation context");
    assert_eq!(
        error,
        RunnerError::ToolExecution {
            tool_id: "clang_tidy".to_owned(),
            detail: "clang_tidy requires upstream diagnostics from a declared delegated action: direct execution without the authoritative compilation context is rejected"
                .to_owned(),
        }
    );
}

#[test]
pub(super) fn xml_check_without_a_declared_binary_fails_closed() {
    let scratch = dx_test_scratch::tempdir("dx-xml-check-missing-");
    let tool = RealTool {
        binary: scratch.path().join("quality_xml"),
        ..plain_tool()
    };
    let backend = backend_for("xml_check", tool, quality_spawn::spawn);
    let error = backend
        .diagnose("xml_check", "lint", &single("a.xml", "<a/>\n"))
        .expect_err("xml_check without a binary is rejected");
    assert!(
        matches!(error, RunnerError::ToolExecution { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("xml_check"), "{error}");
}

#[test]
pub(super) fn rustc_delegated_missing_file_fails_the_action() {
    let scratch = dx_test_scratch::tempdir("dx-delegated-rustc-");
    let missing = scratch.path().join("absent");
    let backend = backend_for("rustc", delegated_tool(missing), no_spawn);
    let _unused = backend
        .diagnose(
            "rustc",
            "typecheck",
            &single("src/main.rs", "fn f(x: i32) {}\nfn g() { f(\"oops\"); }\n"),
        )
        .expect_err("missing upstream diagnostics fail");
}

#[test]
pub(super) fn rustc_delegated_empty_file_reports_no_findings() {
    let fixture = upstream_file("rustc-empty", "");
    let path = fixture.path().to_path_buf();
    let backend = backend_for("rustc", delegated_tool(path.clone()), no_spawn);
    let findings = backend
        .diagnose(
            "rustc",
            "typecheck",
            &single("src/main.rs", "fn f(x: i32) {}\nfn g() { f(\"oops\"); }\n"),
        )
        .expect("diagnosed");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(findings, Vec::<Diagnostic>::new());
}

#[test]
pub(super) fn rustc_apply_is_check_only() {
    let fixture = upstream_file("rustc-check-only", DELEGATED_RUSTC_WARN);
    let path = fixture.path().to_path_buf();
    let backend = backend_for("rustc", delegated_tool(path.clone()), no_spawn);
    let text = "fn f(x: i32) {}\nfn g() { f(\"oops\"); }\n";
    let patched = backend
        .apply_fix("rustc", "src/main.rs", text, "typecheck")
        .expect("unchanged");
    fs::remove_file(&path).expect("remove upstream fixture");
    assert_eq!(patched, text);
}

#[test]
pub(super) fn diagnose_unknown_tool_fails() {
    let backend = backend_for("rustfmt", plain_tool(), rustfmt_defaults);
    assert_eq!(
        backend.diagnose("nope", "format", &single("src/main.rs", "x\n")),
        Err(RunnerError::UnknownTool {
            tool_id: "nope".to_owned(),
        })
    );
    assert_eq!(
        backend.apply_fix("nope", "src/main.rs", "x\n", "lint"),
        Err(RunnerError::UnknownTool {
            tool_id: "nope".to_owned(),
        })
    );
}

#[test]
pub(super) fn custom_tool_ids_have_no_dispatch() {
    let backend = backend_for("custom", plain_tool(), rustfmt_defaults);
    let err = backend
        .diagnose("custom", "format", &single("src/main.rs", "x\n"))
        .expect_err("no dispatch");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("unsupported real tool"));
    let fix_err = backend
        .apply_fix("custom", "src/main.rs", "x\n", "lint")
        .expect_err("no dispatch");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
}

#[test]
pub(super) fn spawn_failure_fails_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), missing_spawn);
    let err = backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("spawn fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
pub(super) fn grammar_failure_fails_the_action() {
    let backend = backend_for("buildifier", plain_tool(), garbage_stdout);
    let err = backend
        .diagnose("buildifier", "lint", &single("a.bzl", "x = 1\n"))
        .expect_err("grammar fails");
    assert!(matches!(err, RunnerError::ToolOutput { .. }));
}

#[test]
pub(super) fn taplo_grammar_failure_fails_the_action() {
    let backend = backend_for("taplo", plain_tool(), taplo_garbage);
    let err = backend
        .diagnose("taplo", "lint", &single("a.toml", "a = 1\n"))
        .expect_err("grammar fails");
    assert!(matches!(err, RunnerError::ToolOutput { .. }));
    let fix_err = backend
        .apply_fix("clippy", "src/main.rs", "x\n", "lint")
        .expect_err("clippy without resolution fails");
    assert!(matches!(fix_err, RunnerError::UnknownTool { .. }));
}

#[test]
pub(super) fn unplaceable_findings_fail_the_action() {
    let backend = backend_for("buildifier", plain_tool(), buildifier_far);
    let err = backend
        .diagnose("buildifier", "lint", &single("a.bzl", "x = 1\n"))
        .expect_err("placement fails");
    assert!(matches!(err, RunnerError::UnplaceableFinding { .. }));
}

#[test]
pub(super) fn vale_without_config_fails_fast() {
    let backend = backend_for("vale", plain_tool(), vale_hinted);
    let err = backend
        .diagnose("vale", "lint", &single("doc.md", "cotton\n"))
        .expect_err("vale needs a config");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("invariant"));
}
