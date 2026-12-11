use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const DIALYZER_SRC: &str = "-module(a).\n\nf() -> ok.\ng() ->\n    foo:bar(1), ok.\n";

fn dialyzer_listed_beams(text: &[String]) -> Vec<String> {
    assert!(!text.iter().any(|arg| arg == "--"), "{text:?}");
    let flag = text
        .iter()
        .position(|arg| arg == "--input_list_file")
        .expect("input list flag");
    assert_eq!(flag + 2, text.len(), "{text:?}");
    std::fs::read_to_string(&text[flag + 1])
        .expect("input list written before the spawn")
        .lines()
        .map(str::to_owned)
        .collect()
}

fn dialyzer_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let plts = text
        .iter()
        .position(|arg| arg == "--plts")
        .ok_or_else(|| io::Error::other("dialyzer got no --plts flag"))?;
    fake_check(
        text[plts + 1].ends_with("dx-dialyzer/plt/000-core.plt"),
        &format!("{text:?}"),
    )?;
    fake_check(
        text[plts + 2].ends_with("dx-dialyzer/plt/001-ext.plt"),
        &format!("{text:?}"),
    )?;
    fake_check(
        text[plts + 3] == "--no_check_plt",
        "dialyzer must skip the PLT check",
    )?;
    let beams = dialyzer_listed_beams(&text);
    let [owned, aux] = beams.as_slice() else {
        return Err(io::Error::other(format!("{beams:?}")));
    };
    fake_check(
        owned.contains("dx-dialyzer/owned/") && owned.ends_with("/a.beam"),
        "dialyzer owned beam is listed",
    )?;
    fake_check(
        aux.contains("dx-dialyzer/aux/") && aux.ends_with("/dep.beam"),
        "dialyzer aux beam is listed",
    )?;
    Ok(ChildOutput {
        code: Some(2),
        stdout: b"  Proceeding with analysis...\na.erl:3:2: Function f/0 has no local return\ndep.erl:9:1: Function x/0 has no local return\nUnknown functions:\n  foo:bar/1 (a.erl:5:5)\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn dialyzer_tool() -> RealTool {
    RealTool {
        tool_files: vec![
            ("dx-dialyzer/plt/001-ext.plt".to_owned(), b"e".to_vec()),
            ("dx-dialyzer/plt/000-core.plt".to_owned(), b"c".to_vec()),
            ("dx-dialyzer/aux/0/dep.beam".to_owned(), b"d".to_vec()),
            ("dx-dialyzer/owned/0/a.beam".to_owned(), b"a".to_vec()),
        ],
        ..plain_tool()
    }
}

#[test]
fn dialyzer_orders_plts_keeps_owned_findings_and_maps_basenames() {
    let backend = backend_for("dialyzer", dialyzer_tool(), dialyzer_report);
    let findings = backend
        .diagnose(
            "dialyzer",
            "typecheck",
            &single("lib/src/a.erl", DIALYZER_SRC),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("lib/src/a.erl", "no_return"),
            ("lib/src/a.erl", "unknown_function")
        ]
    );
}

fn dialyzer_many_aux_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        dialyzer_listed_beams(&text).len() == 602,
        "dialyzer must list 602 beams",
    )?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"  Proceeding with analysis... done in 0m0.1s\ndone (passed successfully)\n"
            .to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn dialyzer_many_aux_beams_fit_one_windows_spawn() {
    let mut tool = dialyzer_tool();
    tool.tool_files.extend((0_usize..600).map(|n| {
        (
            format!("dx-dialyzer/aux/{n}/{}{n:04}.beam", "m".repeat(55)),
            b"d".to_vec(),
        )
    }));
    let backend = backend_for("dialyzer", tool, dialyzer_many_aux_report);
    let findings = backend
        .diagnose(
            "dialyzer",
            "typecheck",
            &single("lib/src/a.erl", DIALYZER_SRC),
        )
        .expect("one spawn analyses every aux beam");
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn dialyzer_shared_basenames_resolve_to_the_first_sorted_path() {
    let backend = backend_for("dialyzer", dialyzer_tool(), dialyzer_report);
    let mut files = single("z/src/a.erl", DIALYZER_SRC);
    let _unused_43 = files.insert("b/src/a.erl".to_owned(), DIALYZER_SRC.to_owned());
    let findings = backend
        .diagnose("dialyzer", "typecheck", &files)
        .expect("diagnosed");
    assert!(
        findings.iter().all(|item| item.path == "b/src/a.erl"),
        "{findings:?}"
    );
}

fn dialyzer_elixir_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let pa = text
        .iter()
        .position(|arg| arg == "-pa")
        .ok_or_else(|| io::Error::other("dialyzer got no code path flag"))?;
    fake_check(
        text[pa + 1].ends_with("dx-dialyzer/pa"),
        &format!("{text:?}"),
    )?;
    fake_check(
        text.iter().any(|arg| arg == "--fullpath"),
        &format!("{text:?}"),
    )?;
    let beams = dialyzer_listed_beams(&text);
    fake_check(beams.len() == 2, &format!("{beams:?}"))?;
    fake_check(
        beams.iter().all(|item| has_extension(item, "beam")),
        &format!("only beams are analysed: {beams:?}"),
    )?;
    Ok(ChildOutput {
        code: Some(2),
        stdout: b"  Proceeding with analysis...\n/sandbox/pkg/lib/b/w.ex:3:2: Function f/0 has no local return\npkg/lib/a/w.ex:4:1: Function g/0 has no local return\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn dialyzer_stages_owned_directories_and_reports_each_source_path() {
    let tool = RealTool {
        tool_files: vec![
            ("dx-dialyzer/plt/000-core.plt".to_owned(), b"c".to_vec()),
            ("dx-dialyzer/pa/elixir_erl.beam".to_owned(), b"p".to_vec()),
            (
                "dx-dialyzer/owned/0/ebin/Elixir.A.beam".to_owned(),
                b"a".to_vec(),
            ),
            ("dx-dialyzer/owned/0/ebin/a.app".to_owned(), b"app".to_vec()),
            (
                "dx-dialyzer/owned/0/ebin/Elixir.B.beam".to_owned(),
                b"b".to_vec(),
            ),
        ],
        ..plain_tool()
    };
    let backend = backend_for("dialyzer", tool, dialyzer_elixir_report);
    let mut files = single(
        "pkg/lib/a/w.ex",
        "defmodule A do\n\n\n  def g, do: 1\nend\n",
    );
    let _unused_44 = files.insert(
        "pkg/lib/b/w.ex".to_owned(),
        "defmodule B do\n\n  def f, do: 1\nend\n".to_owned(),
    );
    let findings = backend
        .diagnose("dialyzer", "typecheck", &files)
        .expect("diagnosed");
    let seen: Vec<&str> = findings.iter().map(|item| item.path.as_str()).collect();
    assert_eq!(seen, vec!["pkg/lib/a/w.ex", "pkg/lib/b/w.ex"]);
}

#[test]
fn dialyzer_skips_an_app_without_beams() {
    let tool = RealTool {
        tool_files: vec![
            ("dx-dialyzer/plt/000-core.plt".to_owned(), b"c".to_vec()),
            ("dx-dialyzer/owned/0/ebin/a.app".to_owned(), b"app".to_vec()),
        ],
        ..plain_tool()
    };
    let backend = backend_for("dialyzer", tool, |_, _, _| {
        panic!("dialyzer must not run without beams")
    });
    let findings = backend
        .diagnose("dialyzer", "typecheck", &single("lib/a.ex", "x\n"))
        .expect("skipped");
    assert_eq!(findings, []);
}

#[test]
fn dialyzer_is_check_only() {
    let backend = backend_for("dialyzer", dialyzer_tool(), dialyzer_report);
    assert_eq!(
        backend
            .apply_fix("dialyzer", "lib/src/a.erl", DIALYZER_SRC, "typecheck")
            .expect("check-only"),
        DIALYZER_SRC
    );
}
