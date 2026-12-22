use crate::real::has_extension;
use crate::real::real_fixtures::{
    assert_hermetic, backend_for, bound_tool, json_escape, last_file, plain_tool, single,
};
use crate::real::{PathTool, RealTool};
use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use quality_commands::exec::ChildOutput;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

fn erlfmt_rewrites(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(erlfmt_rewrites_output(argv, env))
}

fn erlfmt_rewrites_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    use std::fs;
    assert_hermetic(env);
    let file = last_file(argv);
    let broken = fs::read_to_string(&file)
        .expect("read staged file")
        .contains("broken");
    assert_eq!(argv[1], OsString::from("--write"));
    fs::write(&file, "-module(a).\n").expect("fix writes back");
    ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: if broken {
            format!("{file}:2:12: syntax error before: '.'\n").into_bytes()
        } else {
            Vec::new()
        },
    }
}

#[test]
pub(super) fn erlfmt_fix_keeps_a_file_it_reported_an_error_for() {
    let backend = backend_for("erlfmt", plain_tool(), erlfmt_rewrites);
    let fixed = backend
        .apply_fix("erlfmt", "a.erl", "-module( a ).\n", "format")
        .expect("fix round");
    assert_eq!(fixed, "-module(a).\n");
    let broken = "-module( a ).\nbroken(X) -> X +.\n";
    let kept = backend
        .apply_fix("erlfmt", "a.erl", broken, "format")
        .expect("fix round");
    assert_eq!(kept, broken);
}

fn jsonnet_lint_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(jsonnet_lint_behavior_output(argv, env))
}

fn jsonnet_lint_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    use std::fs;
    assert_hermetic(env);
    let file = last_file(argv);
    let text = fs::read_to_string(&file).expect("read staged file");
    let (code, stderr) = if text.contains("crash") {
        (1i32, "ERROR: boom\n".to_owned())
    } else if text.contains("unused") {
        (
            2i32,
            format!("{file}:1:7-17 Unused variable: x\n\nlocal x = 1;\n\n\nProblems found!\n"),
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
pub(super) fn jsonnet_lint_reports_problems_and_never_trusts_a_failed_run() {
    let backend = backend_for("jsonnet_lint", plain_tool(), jsonnet_lint_behavior);
    let lint = |text: &str| backend.diagnose("jsonnet_lint", "lint", &single("a.jsonnet", text));
    assert_eq!(lint("{}\n").expect("check"), []);
    let warned = lint("local x = 1; unused\n").expect("check");
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].message, "Unused variable: x");
    let _unused = lint("crash\n").unwrap_err();
}

fn fortitude_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(fortitude_behavior_output(argv, env))
}

fn fortitude_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stdout) = if text.contains("crash") {
        (2i32, "error: boom\n".to_owned())
    } else if text.contains("implicit") {
        (
            1i32,
            format!(
                r#"[{{"code":"C001","severity":"error","filename":"{file}","location":{{"column":1,"row":1}},"end_location":{{"column":1,"row":2}},"message":"program uses implicit typing"}}]"#,
                file = json_escape(&file)
            ),
        )
    } else {
        (0i32, "[]".to_owned())
    };
    ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    }
}

#[test]
pub(super) fn fortitude_reports_findings_skips_fixed_form_and_never_trusts_a_failed_run() {
    let backend = backend_for("fortitude", plain_tool(), fortitude_behavior);
    let lint = |name: &str, text: &str| backend.diagnose("fortitude", "lint", &single(name, text));
    assert_eq!(lint("a.f90", "program p\n").expect("check"), []);
    let warned = lint("a.f90", "program implicit\n").expect("check");
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].rule_id, "C001");
    assert_eq!(lint("a.f", "crash\n").expect("check"), []);
    let _unused = lint("a.f90", "crash\n").unwrap_err();
}

fn zanuda_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(zanuda_behavior_output(argv, env))
}

fn zanuda_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert!(argv.len() > 4);
    let lib = env
        .iter()
        .find(|entry| &entry.0 == "OCAMLLIB")
        .map(|entry| PathBuf::from(&entry.1))
        .expect("OCAMLLIB is set");
    assert!(lib.is_absolute(), "OCAMLLIB must be absolute: {lib:?}");
    assert!(lib.ends_with("external/ocaml/lib/ocaml"), "{lib:?}");
    assert_eq!(argv[1], OsString::from("-cmt-list"));
    assert_eq!(argv[3], OsString::from("-no-top_file_license"));
    assert_eq!(argv[4], OsString::from("-no-check-filesystem"));
    let out = argv.len() - 2;
    assert_eq!(argv[out], OsString::from("-ordjsonl"));
    let off = |lint: &str| argv.contains(&OsString::from(format!("-no-{lint}")));
    assert!(!off("camel_cased_types") && !off("exc_error_swallowing"));
    let list = std::fs::read_to_string(&argv[2]).expect("read the list");
    let mut report = String::new();
    let mut crash = false;
    for line in list.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "{line}");
        assert!(Path::new(fields[1]).is_absolute(), "{line}");
        let cmt = Path::new(fields[2]);
        assert!(cmt.is_absolute() && cmt.exists(), "{line}");
        assert_eq!(
            fields[0],
            if has_extension(fields[1], "mli") {
                "intf"
            } else {
                "impl"
            }
        );
        let text = std::fs::read_to_string(fields[1]).expect("read staged source");
        crash |= text.contains("crash");
        if text.contains("smells") {
            write!(report, r#"{{"message":"smells bad\n","location":{{"path":"{}","range":{{"start":{{"line":2,"column":1}}}}}},"severity":"INFO","code":{{"value":"if_bool","url":"u"}}}}"#,
                json_escape(fields[1])).unwrap();
            report.push('\n');
        }
    }
    std::fs::write(&argv[out + 1], report).expect("write report");
    ChildOutput {
        code: Some(i32::from(crash)),
        stdout: Vec::new(),
        stderr: if crash {
            b"cannot read cmt\n".to_vec()
        } else {
            Vec::new()
        },
    }
}

fn zanuda_tool(entries: &[&str]) -> RealTool {
    let mut tool = plain_tool();
    tool.extra_env = vec![("OCAMLLIB".to_owned(), "external/ocaml/lib/ocaml".to_owned())];
    tool.tool_files = entries
        .iter()
        .map(|rel| ((*rel).to_owned(), b"cmt".to_vec()))
        .collect();
    tool
}

#[test]
pub(super) fn zanuda_reads_the_staged_typed_trees_and_never_trusts_a_failed_run() {
    let entries = [
        "dx-zanuda/impl/pkg/a.ml.cmt",
        "dx-zanuda/intf/pkg/a.mli.cmti",
        "dx-zanuda/impl/pkg/other.ml.cmt",
    ];
    let backend = backend_for("zanuda", zanuda_tool(&entries), zanuda_behavior);
    let lint = |files: &[(&str, &str)]| {
        let mut map = BTreeMap::new();
        for &(name, text) in files {
            let _unused = map.insert((*name).to_owned(), (*text).to_owned());
        }
        backend.diagnose("zanuda", "lint", &map)
    };
    assert_eq!(lint(&[("pkg/a.ml", "let x = 1\n")]).expect("check"), []);
    let warned = lint(&[
        ("pkg/a.ml", "let x = 1\nsmells\n"),
        ("pkg/a.mli", "val x : int\n"),
    ])
    .expect("check");
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].rule_id, "if_bool");
    assert!(warned[0].path.ends_with("pkg/a.ml"), "{}", warned[0].path);
    let err = lint(&[("pkg/a.ml", "crash\n")]).expect_err("crash fails closed");
    assert!(err.to_string().contains("cannot read cmt"), "{err}");
    let missing = lint(&[("pkg/missing.ml", "let y = 2\n")]).expect_err("missing cmt");
    assert!(missing.to_string().contains("-no-bin-annot"), "{missing}");
}

#[test]
pub(super) fn zanuda_skips_entries_outside_the_batch() {
    let entries = ["dx-zanuda/impl/pkg/a.ml.cmt", "dx-zanuda/impl/pkg/b.ml.cmt"];
    let backend = backend_for("zanuda", zanuda_tool(&entries), zanuda_behavior);
    let found = backend
        .diagnose("zanuda", "lint", &single("pkg/a.ml", "smells\n"))
        .expect("check");
    assert_eq!(found.len(), 1);
}

fn hlint_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(hlint_behavior_output(argv, env))
}

fn hlint_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert!(argv.len() > 3);
    assert_eq!(argv[1], OsString::from("--json"));
    let config = argv[2].to_string_lossy().into_owned();
    assert!(
        config.starts_with("--hint=")
            && dx_path_core::posix_str(&config).ends_with("cfg/hlint.yaml"),
        "{config}"
    );
    assert_eq!(argv[3], OsString::from("--"));
    let staged = std::fs::read(config.trim_start_matches("--hint=")).expect("staged config");
    assert_eq!(staged, b"");
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stdout) = if text.contains("crash") {
        (1i32, String::new())
    } else if text.contains("redundant") {
        (
            1i32,
            format!(
                r#"[{{"module":[],"decl":[],"severity":"Warning","hint":"Use id","file":"{file}","startLine":1,"startColumn":5,"endLine":1,"endColumn":12,"from":"x","to":"id","note":[],"refactorings":"[]"}}]"#,
                file = json_escape(&file)
            ),
        )
    } else {
        (0i32, "[]".to_owned())
    };
    ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    }
}

#[test]
pub(super) fn hlint_reports_findings_with_the_staged_default_and_never_trusts_a_failed_run() {
    let backend = backend_for("hlint", bound_tool("cfg/hlint.yaml", b""), hlint_behavior);
    let lint = |text: &str| backend.diagnose("hlint", "lint", &single("A.hs", text));
    assert_eq!(lint("main = pure ()\n").expect("check"), []);
    let warned = lint("f = redundant\n").expect("check");
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].rule_id, "Use id");
    let _unused = lint("crash\n").unwrap_err();
}

fn zig_ast_check_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(zig_ast_check_behavior_output(argv, env))
}

fn zig_ast_check_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert_eq!(argv[1], OsString::from("ast-check"));
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stderr) = if text.contains("crash") {
        (
            1i32,
            "error: unable to open file 'x' for ast-check: FileNotFound\n".to_owned(),
        )
    } else if text.contains("unused") {
        (
            1i32,
            format!("{file}:1:1: error: unused local variable\nunused\n^\n"),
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
pub(super) fn zig_ast_check_runs_one_process_per_file_and_never_trusts_a_failed_run() {
    let backend = backend_for("zig_ast_check", plain_tool(), zig_ast_check_behavior);
    let lint = |text: &str| backend.diagnose("zig_ast_check", "lint", &single("a.zig", text));
    assert_eq!(lint("const a = 1;\n").expect("check"), []);
    let warned = lint("unused\n").expect("check");
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].rule_id, "ast_check");
    let _unused = lint("crash\n").unwrap_err();
    let mut two = single("a.zig", "unused\n");
    two.extend(single("b.zig", "unused\n"));
    let both = backend
        .diagnose("zig_ast_check", "lint", &two)
        .expect("check");
    assert_eq!(both.len(), 2);
}

#[test]
pub(super) fn zig_ast_check_runs_the_guard() {
    let banned = "fn f() void {\n    g() catch unreachable;\n}\n";
    let backend = backend_for("zig_ast_check", plain_tool(), zig_ast_check_behavior);
    let found = backend
        .diagnose("zig_ast_check", "lint", &single("a.zig", banned))
        .expect("check");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "catch_unreachable");
    assert_eq!(found[0].path, "a.zig");
    assert_eq!(
        found[0].severity,
        quality_result::proto::Severity::Error as i32
    );
    let clean = "fn f() !void {\n    try g();\n}\n";
    assert_eq!(
        backend
            .diagnose("zig_ast_check", "lint", &single("a.zig", clean))
            .expect("check"),
        []
    );
}

fn julialint_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(julialint_behavior_output(argv, env))
}

fn julialint_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let after = |name: &str| {
        let at = text.iter().position(|item| item == name).expect("flag");
        text[at + 1].clone()
    };
    assert!(after("--scratch").contains(".dx-julialint"));
    let report = after("--report");
    assert!(report.contains(".dx-julialint"));
    let file = last_file(argv);
    let source = std::fs::read_to_string(&file).expect("read staged file");
    let (code, body) = if source.contains("crash") {
        (2i32, String::new())
    } else if source.contains("stray") {
        let line = r#"{"v":1,"file":"/elsewhere/b.jl","line":1,"col":1,"severity":"error","rule":"r","message":"m"}"#;
        (0i32, format!("{line}\n"))
    } else if source.contains("missing") {
        let line = format!(
            r#"{{"v":1,"file":"{file}","line":1,"col":3,"severity":"error","rule":"missing-reference","message":"Missing reference: x"}}"#,
            file = json_escape(&file)
        );
        (0i32, format!("{line}\n"))
    } else {
        (0i32, String::new())
    };
    if code == 0i32 {
        std::fs::write(&report, body).expect("write report");
    }
    ChildOutput {
        code: Some(code),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

#[test]
pub(super) fn julialint_maps_findings_and_never_trusts_a_failed_run() {
    let backend = backend_for("julialint", plain_tool(), julialint_behavior);
    let lint = |text: &str| backend.diagnose("julialint", "lint", &single("a.jl", text));
    assert_eq!(lint("x = 1\n").expect("check"), []);
    let found = lint("f() = missing\n").expect("check");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "a.jl");
    assert_eq!(found[0].rule_id, "julialint/missing-reference");
    let _unused = lint("crash\n").unwrap_err();
    let _unused_2 = lint("stray\n").unwrap_err();
    assert_eq!(
        backend
            .apply_fix("julialint", "a.jl", "x = 1\n", "lint")
            .expect("check-only"),
        "x = 1\n"
    );
}

fn pkl_lsp_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(pkl_lsp_behavior_output(argv, env))
}

fn pkl_lsp_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    let profile = ["USERPROFILE", "APPDATA", "LOCALAPPDATA"];
    for name in profile {
        let pinned = env
            .iter()
            .find(|entry| entry.0 == name)
            .map(|entry| &entry.1);
        let value = pinned.unwrap_or_else(|| panic!("{name} is pinned"));
        assert!(
            value.to_string_lossy().contains(".dx-pkl-lsp"),
            "{name} stays in the scratch home"
        );
    }
    if let Some(path) = env
        .iter()
        .find(|entry| &entry.0 == "PATH")
        .map(|entry| &entry.1)
    {
        assert_eq!(
            std::env::split_paths(path).count(),
            1,
            "PATH names one directory"
        );
    }
    let rest: Vec<(OsString, OsString)> = env
        .iter()
        .filter(|entry| !profile.iter().any(|name| &entry.0 == name) && &entry.0 != "PATH")
        .cloned()
        .collect();
    assert_hermetic(&rest);
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let dashes = text
        .iter()
        .position(|arg| arg == "--")
        .expect("java separator");
    assert_eq!(text[dashes + 1], "/fake/jdk/bin/java");
    assert!(text[dashes + 2].starts_with("-Duser.home="));
    assert!(text[dashes + 2].contains(".dx-pkl-lsp"));
    assert_eq!(text[dashes + 3], "-XX:+UseSerialGC");
    assert_eq!(text[dashes + 4], "-XX:TieredStopAtLevel=1");
    assert_eq!(text[dashes + 5], "--enable-native-access=ALL-UNNAMED");
    assert_eq!(text[dashes + 6], "-cp");
    let classpath = std::env::join_paths(["/fake/pkl-lsp.jar", "/fake/natives.jar"])
        .expect("classpath entries hold no separator");
    assert_eq!(text[dashes + 7], classpath.to_string_lossy());
    assert_eq!(text[dashes + 8], "org.pkl.lsp.cli.Main");
    let file = last_file(argv);
    let source = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stdout) = if source.contains("crash") {
        (2i32, String::new())
    } else if source.contains("unused") {
        let line = format!(
            r#"{{"file":"{file}","line":1,"col":7,"severity":2,"code":"unused","message":"Unused local"}}"#,
            file = json_escape(&file)
        );
        (1i32, format!("{line}\n"))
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
pub(super) fn pkl_lsp_maps_findings_and_needs_every_companion() {
    let companions: Vec<PathTool> = [
        ("java", "/fake/jdk/bin/java"),
        ("pkl-lsp.jar", "/fake/pkl-lsp.jar"),
        ("pkl-lsp-natives.jar", "/fake/natives.jar"),
    ]
    .into_iter()
    .map(|(name, binary)| PathTool {
        name: name.to_owned(),
        binary: PathBuf::from(binary),
        args: Vec::new(),
    })
    .collect();
    let tool = RealTool {
        path_tools: companions.clone(),
        ..plain_tool()
    };
    let backend = backend_for("pkl_lsp", tool, pkl_lsp_behavior);
    let lint = |text: &str| backend.diagnose("pkl_lsp", "lint", &single("a.pkl", text));
    assert_eq!(lint("x = 1\n").expect("check"), []);
    let found = lint("local unused = 1\n").expect("check");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "a.pkl");
    assert_eq!(found[0].rule_id, "unused");
    let _unused = lint("crash\n").unwrap_err();
    for companion in &companions {
        let partial = RealTool {
            path_tools: vec![companion.clone()],
            ..plain_tool()
        };
        let partial_backend = backend_for("pkl_lsp", partial, pkl_lsp_behavior);
        let _unused_partial = partial_backend
            .diagnose("pkl_lsp", "lint", &single("a.pkl", "x = 1\n"))
            .unwrap_err();
    }
    assert_eq!(
        backend
            .apply_fix("pkl_lsp", "a.pkl", "x = 1\n", "lint")
            .expect("check-only"),
        "x = 1\n"
    );
}

fn pkl_lsp_starts_java_by_its_real_path(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let java = argv
        .iter()
        .skip_while(|arg| *arg != "--")
        .nth(1)
        .expect("java launcher");
    let real = dx_path_core::without_verbatim(&std::fs::canonicalize(java)?);
    assert_eq!(Path::new(java), real);
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
pub(super) fn pkl_lsp_starts_a_linked_java_by_its_real_path() {
    let root = dx_test_scratch::tempdir("pkl-lsp-java");
    let home = root.path().join("jdk");
    std::fs::create_dir_all(&home).expect("JDK dir");
    std::fs::write(home.join("java"), "").expect("java");
    let link = root.path().join("linked");
    dx_os_sys_core::fs::link_dir(&home, &link).expect("dir link");
    let tool = RealTool {
        path_tools: [
            ("java", link.join("java")),
            ("pkl-lsp.jar", PathBuf::from("/fake/pkl-lsp.jar")),
            ("pkl-lsp-natives.jar", PathBuf::from("/fake/natives.jar")),
        ]
        .into_iter()
        .map(|(name, binary)| PathTool {
            args: Vec::new(),
            binary,
            name: name.to_owned(),
        })
        .collect(),
        ..plain_tool()
    };
    let backend = backend_for("pkl_lsp", tool, pkl_lsp_starts_java_by_its_real_path);
    assert_eq!(
        backend
            .diagnose("pkl_lsp", "lint", &single("a.pkl", "x = 1\n"))
            .expect("check"),
        []
    );
}

fn dart_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(dart_behavior_output(argv, env))
}

fn dart_behavior_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    assert!(argv.len() > 3);
    assert_eq!(argv[1], OsString::from("--suppress-analytics"));
    assert_eq!(argv[2], OsString::from("format"));
    let value = |key: &str| {
        env.iter()
            .find(|entry| entry.0 == key)
            .map(|entry| entry.1.clone())
    };
    assert_eq!(
        value("DART_SUPPRESS_ANALYTICS"),
        Some(OsString::from("true"))
    );
    assert!(value("HOME").is_none(), "dart format needs no HOME");
    let writing = argv[3] == "--output=write";
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file).expect("read staged file");
    let (code, stdout, stderr) = if text.contains("broken") {
        (
            65i32,
            "Formatted no files in 0.00 seconds.\n".to_owned(),
            format!(
                "Could not format because the source could not be parsed:\n\nline 2, column 1 of {file}: Expected an identifier.\n"
            ),
        )
    } else if text.contains("silent") {
        (
            1i32,
            "Formatted 1 file (0 changed) in 0.00 seconds.\n".to_owned(),
            String::new(),
        )
    } else if text.contains("{ }") && writing {
        std::fs::write(&file, text.replace("{ }", "{}")).expect("rewrite staged file");
        (
            0i32,
            "Formatted 1 file (1 changed) in 0.00 seconds.\n".to_owned(),
            String::new(),
        )
    } else if text.contains("{ }") {
        (
            1i32,
            format!("Changed {file}\nFormatted 1 file (1 changed) in 0.00 seconds.\n"),
            String::new(),
        )
    } else {
        (
            0i32,
            "Formatted 1 file (0 changed) in 0.00 seconds.\n".to_owned(),
            String::new(),
        )
    };
    ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    }
}

#[test]
pub(super) fn dart_formats_without_a_home_and_never_trusts_a_silent_exit() {
    let backend = backend_for("dart", plain_tool(), dart_behavior);
    let check = |text: &str| backend.diagnose("dart", "format", &single("a.dart", text));
    assert_eq!(check("void main() {}\n").expect("check"), []);
    let dirty = check("void main() { }\n").expect("check");
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].message, "file is not formatted");
    let broken = check("broken\n").expect("check");
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].rule_id, "syntax");
    let _unused = check("silent\n").unwrap_err();
    let fixed = backend
        .apply_fix("dart", "a.dart", "void main() { }\n", "format")
        .expect("fix round");
    assert_eq!(fixed, "void main() {}\n");
    let kept = backend
        .apply_fix("dart", "a.dart", "broken\n", "format")
        .expect("fix round");
    assert_eq!(kept, "broken\n");
}
