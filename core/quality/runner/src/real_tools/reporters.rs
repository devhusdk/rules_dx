use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

fn phpcs_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        text.contains(&"--standard=PSR12".to_owned()),
        &format!("{text:?}"),
    )?;
    let sep = text
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("argv has no -- separator"))?;
    let paths = &text[sep + 1..];
    let [path] = paths else {
        return Err(io::Error::other(format!("{paths:?}")));
    };
    let clean = path.ends_with("clean.php");
    let body = if clean {
        r#"{"totals":{"errors":0,"warnings":0,"fixable":0},"files":{}}"#.to_owned()
    } else {
        format!(
            r#"{{"totals":{{"errors":1,"warnings":0,"fixable":1}},"files":{{"{0}":{{"errors":1,"warnings":0,"messages":[{{"message":"Header blocks must be separated by a single blank line","source":"PSR12.Files.FileHeader.SpacingAfterTagBlock","severity":5,"fixable":true,"type":"ERROR","line":2,"column":1}}]}}}}}}"#,
            json_escape(path)
        )
    };
    Ok(ChildOutput {
        code: Some(i32::from(!clean)),
        stdout: body.into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn phpcs_passes_the_default_standard_and_maps_paths_back() {
    let backend = backend_for("phpcs", plain_tool(), phpcs_report);
    let findings = backend
        .diagnose("phpcs", "lint", &single("lib/bad.php", "<?php\n$x = 1;\n"))
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(
        seen,
        vec![(
            "lib/bad.php",
            "phpcs/PSR12.Files.FileHeader.SpacingAfterTagBlock"
        )]
    );
    assert_eq!(
        backend
            .diagnose("phpcs", "lint", &single("lib/clean.php", "<?php\n"))
            .expect("clean"),
        []
    );
}

#[test]
fn phpcs_is_check_only() {
    let backend = backend_for("phpcs", plain_tool(), phpcs_report);
    assert_eq!(
        backend
            .apply_fix("phpcs", "lib/a.php", "<?php\n", "lint")
            .expect("check-only"),
        "<?php\n"
    );
}

fn luals_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let flag = |name: &str| {
        text.iter()
            .find_map(|arg| arg.strip_prefix(name))
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other(format!("luals got no {name} flag")))
    };
    let root = flag("--check=")?;
    let luarc = std::fs::read_to_string(flag("--configpath=")?)?;
    fake_check(luarc.contains("dx-luals/mod"), &luarc)?;
    fake_check(luarc.contains("\"Lua 5.4\""), &luarc)?;
    fake_check(
        flag("--logpath=")?.contains(".dx-luals"),
        "luals logs outside dx-luals",
    )?;
    fake_check(
        flag("--metapath=")?.contains(".dx-luals"),
        "luals meta path is outside dx-luals",
    )?;
    let body = format!(
        r#"{{"file://{root}/lib/bad.lua":[{{"code":"param-type-mismatch","message":"Cannot assign","range":{{"start":{{"line":2,"character":4}}}},"severity":2}}],"file://{root}/dx-luals/mod/dep.lua":[{{"code":"x","message":"dep","range":{{"start":{{"line":0,"character":0}}}},"severity":2}}]}}"#,
        root = json_escape(&root)
    );
    std::fs::write(flag("--check_out_path=")?, body)?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn luals_tool() -> RealTool {
    RealTool {
        config_rel: Some("cfg/luarc.json".to_owned()),
        tool_files: vec![
            ("cfg/luarc.json".to_owned(), b"{}".to_vec()),
            ("dx-luals/mod/dep.lua".to_owned(), b"return {}\n".to_vec()),
        ],
        ..plain_tool()
    }
}

#[test]
fn luals_writes_its_config_keeps_owned_findings_and_maps_paths_back() {
    let backend = backend_for("luals", luals_tool(), luals_report);
    let findings = backend
        .diagnose(
            "luals",
            "typecheck",
            &single("lib/bad.lua", "local x = 1\nlocal y = 2\nf('a')\n"),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.lua", "luals/param-type-mismatch")]);
}

#[test]
fn luals_without_a_report_fails_the_run() {
    fn crash(
        _argv: &[OsString],
        _cwd: &Path,
        _env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: b"boom".to_vec(),
        })
    }
    let backend = backend_for("luals", luals_tool(), crash);
    let _unused_45 = backend
        .diagnose("luals", "typecheck", &single("lib/a.lua", "return 1\n"))
        .unwrap_err();
}

#[test]
fn luals_is_check_only() {
    let backend = backend_for("luals", luals_tool(), luals_report);
    assert_eq!(
        backend
            .apply_fix("luals", "lib/a.lua", "return 1\n", "typecheck")
            .expect("check-only"),
        "return 1\n"
    );
}

fn jet_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let after = |name: &str| -> io::Result<String> {
        let at = text
            .iter()
            .position(|item| item == name)
            .ok_or_else(|| io::Error::other(format!("jet got no {name} flag")))?;
        Ok(text[at + 1].clone())
    };
    let root = after("--scratch")?;
    let config = std::fs::read_to_string(after("--config")?)?;
    fake_check(config.contains("roots"), &config)?;
    fake_check(
        after("--report")?.contains(".dx-jet"),
        "jet report lands in .dx-jet",
    )?;
    let body = format!(
        concat!(
            r#"{{"v":1,"kind":"UndefVarError","message":"x is not defined","frames":[{{"file":"{0}","line":3}}]}}"#,
            "\n",
            r#"{{"v":1,"kind":"MethodError","message":"dep","frames":[{{"file":"{1}","line":1}}]}}"#,
            "\n"
        ),
        json_escape(
            &Path::new(&root)
                .join("lib")
                .join("bad.jl")
                .to_string_lossy()
        ),
        json_escape(
            &Path::new(&root)
                .join("dx-jet")
                .join("rf")
                .join("_main")
                .join("dep.jl")
                .to_string_lossy()
        )
    );
    std::fs::write(after("--report")?, body)?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn jet_tool() -> RealTool {
    RealTool {
        tool_files: vec![
            (
                "dx-jet/config.toml".to_owned(),
                b"includes = []\nroots = [\"lib/bad.jl\"]\n".to_vec(),
            ),
            ("dx-jet/rf/_main/dep.jl".to_owned(), b"x = 1\n".to_vec()),
        ],
        ..plain_tool()
    }
}

#[test]
fn jet_keeps_owned_findings_and_maps_paths_back() {
    let backend = backend_for("jet", jet_tool(), jet_report);
    let findings = backend
        .diagnose("jet", "typecheck", &single("lib/bad.jl", "f() = x\n\n\n"))
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.jl", "jet/UndefVarError")]);
}

#[test]
fn jet_without_a_report_fails_the_run() {
    fn crash(
        _argv: &[OsString],
        _cwd: &Path,
        _env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        Ok(ChildOutput {
            code: Some(2),
            stdout: Vec::new(),
            stderr: b"boom".to_vec(),
        })
    }
    let backend = backend_for("jet", jet_tool(), crash);
    let _unused_46 = backend
        .diagnose("jet", "typecheck", &single("lib/a.jl", "x = 1\n"))
        .expect_err("diagnosis is an error");
}

#[test]
fn jet_is_check_only() {
    let backend = backend_for("jet", jet_tool(), jet_report);
    assert_eq!(
        backend
            .apply_fix("jet", "lib/a.jl", "x = 1\n", "typecheck")
            .expect("check-only"),
        "x = 1\n"
    );
}

fn sorbet_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        text.contains(&"--no-config".to_owned()),
        &format!("{text:?}"),
    )?;
    fake_check(
        !text.iter().any(|arg| arg.contains("cache-dir")),
        &format!("{text:?}"),
    )?;
    let separator = text
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sorbet argv has no -- separator"))?;
    let paths = &text[separator + 1..];
    let owned = paths
        .iter()
        .find(|path| path.replace('\\', "/").ends_with("lib/bad.rb"))
        .ok_or_else(|| io::Error::other("sorbet got no owned source"))?;
    let dep = paths
        .iter()
        .find(|path| {
            let path = path.replace('\\', "/");
            path.contains("dx-sorbet/dep/") && path.ends_with("dep.rb")
        })
        .ok_or_else(|| io::Error::other("sorbet got no staged dependency"))?;
    let body = format!(
        "{owned}:3: Method `g` does not exist on `A` https://srb.help/7003\n     3 |A.new.g\n\n{dep}:1: dep https://srb.help/5002\n     1 |x\n\nErrors: 2\n"
    );
    Ok(ChildOutput {
        code: Some(100),
        stdout: Vec::new(),
        stderr: body.into_bytes(),
    })
}

fn sorbet_tool() -> RealTool {
    RealTool {
        tool_files: vec![("dx-sorbet/dep/lib/dep.rb".to_owned(), b"X = 1\n".to_vec())],
        ..plain_tool()
    }
}

#[test]
fn sorbet_checks_dependencies_too_but_keeps_only_owned_findings() {
    let backend = backend_for("sorbet", sorbet_tool(), sorbet_report);
    let findings = backend
        .diagnose(
            "sorbet",
            "typecheck",
            &single("lib/bad.rb", "# typed: true\nA.new\nA.new.g\n"),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.rb", "sorbet/7003")]);
}

#[test]
fn sorbet_with_unparsable_output_fails_the_run() {
    fn crash(
        _argv: &[OsString],
        _cwd: &Path,
        _env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        Ok(ChildOutput {
            code: Some(100),
            stdout: Vec::new(),
            stderr: b"boom".to_vec(),
        })
    }
    let backend = backend_for("sorbet", sorbet_tool(), crash);
    let _unused_47 = backend
        .diagnose("sorbet", "typecheck", &single("lib/a.rb", "puts 1\n"))
        .expect_err("diagnosis is an error");
}

#[test]
fn sorbet_is_check_only() {
    let backend = backend_for("sorbet", sorbet_tool(), sorbet_report);
    assert_eq!(
        backend
            .apply_fix("sorbet", "lib/a.rb", "puts 1\n", "typecheck")
            .expect("check-only"),
        "puts 1\n"
    );
}

fn phpstan_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let config = text
        .iter()
        .position(|arg| arg == "-c")
        .ok_or_else(|| io::Error::other("phpstan got no -c flag"))?;
    let neon = std::fs::read_to_string(&text[config + 1])?;
    for needle in [
        "maximumNumberOfProcesses: 1",
        "tmpDir",
        "dx-phpstan/scan",
        "dx-phpstan/pkg",
        "level: 5",
    ] {
        fake_check(
            neon.contains(needle),
            &format!("missing {needle} in {neon}"),
        )?;
    }
    let sep = text
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("argv has no -- separator"))?;
    let paths = &text[sep + 1..];
    let [path] = paths else {
        return Err(io::Error::other(format!("{paths:?}")));
    };
    let clean = path.ends_with("clean.php");
    let body = if clean {
        r#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#.to_owned()
    } else {
        format!(
            r#"{{"totals":{{"errors":0,"file_errors":2}},"files":{{"{0}":{{"errors":1,"messages":[{{"message":"Method f() should return int.","line":3,"ignorable":true,"identifier":"return.type"}}]}},"/elsewhere/dep.php":{{"errors":1,"messages":[{{"message":"x","line":1,"ignorable":true}}]}}}},"errors":[]}}"#,
            json_escape(path)
        )
    };
    Ok(ChildOutput {
        code: Some(i32::from(!clean)),
        stdout: body.into_bytes(),
        stderr: Vec::new(),
    })
}

fn phpstan_tool() -> RealTool {
    RealTool {
        tool_files: vec![
            (
                "dx-phpstan/scan/lib/Dep.php".to_owned(),
                b"<?php\n".to_vec(),
            ),
            (
                "dx-phpstan/pkg/vendor/x/X.php".to_owned(),
                b"<?php\n".to_vec(),
            ),
        ],
        ..plain_tool()
    }
}

#[test]
fn phpstan_writes_its_config_keeps_owned_findings_and_maps_paths_back() {
    let backend = backend_for("phpstan", phpstan_tool(), phpstan_report);
    let findings = backend
        .diagnose(
            "phpstan",
            "typecheck",
            &single("lib/bad.php", "<?php\nfunction f(): int { return 'a'; }\n"),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.php", "phpstan/return.type")]);
    assert_eq!(
        backend
            .diagnose("phpstan", "typecheck", &single("lib/clean.php", "<?php\n"))
            .expect("clean"),
        []
    );
}

#[test]
fn phpstan_is_check_only() {
    let backend = backend_for("phpstan", phpstan_tool(), phpstan_report);
    assert_eq!(
        backend
            .apply_fix("phpstan", "lib/a.php", "<?php\n", "typecheck")
            .expect("check-only"),
        "<?php\n"
    );
}
