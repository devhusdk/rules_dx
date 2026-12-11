use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const LATEX_DIRTY: &str = "\\begin{itemize}\n\\item one\n\\end{itemize}\n";
const LATEX_CLEAN: &str = "\\begin{itemize}\n\t\\item one\n\\end{itemize}\n";

const CHKTEX_DIRTY: &str = "See \\ref{a}.\n";
const CHKTEX_WARNING: &str = ":1:5:5:Warning:2:Non-breaking space (`~') should have been used.\n";

#[test]
fn latexindent_crlf_settles_to_the_source_line_ending() {
    let crlf = "a\r\n\tb\r\n";
    let lf = RealBackend::settle("latexindent", "a.tex", "a\nb\n", crlf.to_owned());
    assert_eq!(lf.expect("lf"), "a\n\tb\n");
    let kept = RealBackend::settle("latexindent", "a.tex", "a\r\nb\r\n", crlf.to_owned());
    assert_eq!(kept.expect("crlf"), crlf);
}

fn latexindent_tool(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic_scratch_home(env);
    for name in ["HOME", "USERPROFILE"] {
        let home = env
            .iter()
            .find(|entry| {
                let key = &entry.0;
                key == name
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
            .ok_or_else(|| io::Error::other(format!("{name} names the scratch home")))?;
        fake_check(home.is_dir(), &format!("{name} {home:?} exists"))?;
    }
    let write = argv.iter().any(|arg| arg == "-w");
    fake_check(
        write || argv.iter().any(|arg| arg == "-k"),
        "latexindent must write or keep backups",
    )?;
    let flag = |prefix: &str| {
        argv.iter()
            .find_map(|arg| arg.to_str()?.strip_prefix(prefix).map(PathBuf::from))
    };
    let log = flag("-g=").ok_or_else(|| io::Error::other("latexindent log has no file"))?;
    let cruft =
        flag("-c=").ok_or_else(|| io::Error::other("latexindent backups have no directory"))?;
    fake_check(
        log.starts_with(cwd),
        &format!("log {log:?} stays in the scratch tree"),
    )?;
    fake_check(
        cruft.starts_with(cwd),
        &format!("cruft {cruft:?} stays in the scratch tree"),
    )?;
    fake_check(cruft.is_dir(), "the cruft directory exists")?;
    fake_check(
        argv.iter().all(|arg| arg != "-l"),
        "a bare -l would auto-load settings from the source directory",
    )?;
    let path = Path::new(
        argv.last()
            .ok_or_else(|| io::Error::other("latexindent got no file argument"))?,
    );
    let body = std::fs::read_to_string(path)?;
    let formatted = body.replace("\n\\item", "\n\t\\item");
    let mut code = 0;
    let mut stdout = String::new();
    if write {
        std::fs::write(path, &formatted)?;
    } else if formatted != body {
        stdout = formatted;
        code = 1;
    } else {
        stdout = body;
    }
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn latexindent_with_config(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(
        argv.iter()
            .any(|arg| arg.to_str().is_some_and(|arg| arg.starts_with("-l="))),
        "a bound config is passed as -l=<file>",
    )?;
    latexindent_tool(argv, cwd, env)
}

fn latexindent_unknown_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(7),
        stdout: LATEX_CLEAN.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

fn latexindent_fatal(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(3),
        stdout: b"FATAL: I couldn't find a.tex, are you sure it exists?\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn latexindent_junk_stderr(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: LATEX_CLEAN.as_bytes().to_vec(),
        stderr: b"Can't locate YAML/Tiny.pm\n".to_vec(),
    })
}

#[test]
fn latexindent_check_reports_dirty_files_by_workspace_path() {
    let backend = backend_for("latexindent", plain_tool(), latexindent_tool);
    let mut files = single("docs/a.tex", LATEX_DIRTY);
    let _unused_36 = files.insert("docs/b.tex".to_owned(), LATEX_CLEAN.to_owned());
    let findings = backend
        .diagnose("latexindent", "format", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "latexindent");
    assert_eq!(findings[0].path, "docs/a.tex");
    assert_eq!(
        backend
            .diagnose("latexindent", "format", &single("docs/b.tex", LATEX_CLEAN))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn latexindent_apply_rewrites_the_owned_file_and_the_recheck_is_clean() {
    let backend = backend_for("latexindent", plain_tool(), latexindent_tool);
    let fixed = backend
        .apply_fix("latexindent", "docs/a.tex", LATEX_DIRTY, "format")
        .expect("fixed");
    assert_eq!(fixed, LATEX_CLEAN);
    assert_eq!(
        backend
            .diagnose("latexindent", "format", &single("docs/a.tex", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn latexindent_passes_the_bound_config_and_keeps_log_and_backups_in_scratch() {
    let tool = RealTool {
        config_rel: Some("cfg/localSettings.yaml".to_owned()),
        ..plain_tool()
    };
    let backend = backend_for("latexindent", tool, latexindent_with_config);
    let mut files = single("docs/a.tex", LATEX_DIRTY);
    let _unused_37 = files.insert(
        "cfg/localSettings.yaml".to_owned(),
        "defaultIndent: \"  \"\n".to_owned(),
    );
    let findings = backend
        .diagnose("latexindent", "format", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
fn latexindent_unknown_exit_fatal_and_stderr_are_never_clean() {
    let spawns: [Spawn; 3] = [
        latexindent_unknown_exit,
        latexindent_fatal,
        latexindent_junk_stderr,
    ];
    for tool in spawns {
        let backend = backend_for("latexindent", plain_tool(), tool);
        let _unused_38 = backend
            .diagnose("latexindent", "format", &single("a.tex", LATEX_CLEAN))
            .expect_err("malformed output is never clean");
    }
}

fn chktex_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let texmfcnf: Vec<PathBuf> = env
        .iter()
        .filter(|entry| {
            let key = &entry.0;
            key == "TEXMFCNF"
        })
        .map(|entry| {
            let value = &entry.1;
            PathBuf::from(value)
        })
        .collect();
    let binary = Path::new(
        argv.first()
            .ok_or_else(|| io::Error::other("chktex got no binary"))?,
    );
    let root = binary
        .ancestors()
        .nth(3)
        .ok_or_else(|| io::Error::other("chktex binary is not in a TeX Live tree"))?;
    fake_check(
        texmfcnf == [root.join("texmf-dist").join("web2c")],
        "chktex TEXMFCNF points outside the TeX Live tree",
    )?;
    let flag = |name: &str| argv.iter().position(|arg| arg == name);
    fake_check(
        flag("-q").is_some() && flag("-I0").is_some(),
        "chktex must run quietly with -I0",
    )?;
    let format_at = flag("-f").ok_or_else(|| io::Error::other("chktex got no -f flag"))?;
    fake_check(
        argv[format_at + 1] == commands::CHKTEX_FORMAT,
        "chktex format argument is wrong",
    )?;
    let file = PathBuf::from(
        argv.last()
            .ok_or_else(|| io::Error::other("chktex got no file"))?,
    );
    let dirty = std::fs::read_to_string(&file)?.contains("\\ref");
    if !dirty {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(2),
        stdout: format!("{}{CHKTEX_WARNING}", file.display()).into_bytes(),
        stderr: Vec::new(),
    })
}

fn chktex_error_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(3),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn chktex_unknown_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(7),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn chktex_junk_output(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not a diagnostic\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn chktex_in_tree() -> RealTool {
    RealTool {
        binary: PathBuf::from("texlive/bin/arch/chktex"),
        ..plain_tool()
    }
}

#[test]
fn chktex_reports_findings_by_workspace_path_per_file() {
    let backend = backend_for("chktex", chktex_in_tree(), chktex_tool);
    let mut files = single("docs/a.tex", CHKTEX_DIRTY);
    let _unused_39 = files.insert("docs/b.tex".to_owned(), LATEX_CLEAN.to_owned());
    let findings = backend
        .diagnose("chktex", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "chktex");
    assert_eq!(findings[0].path, "docs/a.tex");
}

#[test]
fn chktex_clean_file_has_no_findings() {
    let backend = backend_for("chktex", chktex_in_tree(), chktex_tool);
    assert_eq!(
        backend
            .diagnose("chktex", "lint", &single("docs/b.tex", LATEX_CLEAN))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn chktex_error_exit_unknown_exit_and_junk_are_never_clean() {
    let spawns: [Spawn; 3] = [chktex_error_exit, chktex_unknown_exit, chktex_junk_output];
    for tool in spawns {
        let backend = backend_for("chktex", plain_tool(), tool);
        let _unused_40 = backend
            .diagnose("chktex", "lint", &single("a.tex", LATEX_CLEAN))
            .expect_err("never clean");
    }
}
