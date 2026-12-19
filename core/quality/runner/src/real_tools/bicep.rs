use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const BICEP_CLEAN: &str = "param name string\noutput value string = name\n";
const BICEP_DIRTY: &str = "param  name  string\noutput value string = name\n";
const BICEP_UNUSED: &str = "param unused string\n";
const BICEP_REGISTRY: &str = "module m 'br:mcr.microsoft.com/bicep/avm/res/foo:1.0' = {}\n";

fn bicep_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("cfg/bicepconfig.json".to_owned()),
        tool_files: vec![(
            "cfg/bicepconfig.json".to_owned(),
            config.as_bytes().to_vec(),
        )],
        ..plain_tool()
    }
}

fn bicep_sarif(file: &str, rule: &str, level: &str, line: u64, column: u64) -> String {
    let text = if rule == "BCP190" {
        "The module is not valid: has not been restored".to_owned()
    } else {
        format!("message {rule}")
    };
    let level = if level.is_empty() {
        String::new()
    } else {
        format!(r#""level":"{level}","#)
    };
    format!(
        r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"bicep"}}}},"results":[{{"ruleId":"{rule}",{level}"message":{{"text":"{text}"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"file://{file}"}},"region":{{"startLine":{line},"charOffset":{column}}}}}}}]}}],"columnKind":"utf16CodeUnits"}}]}}"#,
        file = json_escape(file)
    )
}

fn bicep_scratch(env: &[(OsString, OsString)]) -> PathBuf {
    assert_hermetic_scratch_home(env);
    let value = |key: &str| {
        env.iter()
            .find(|entry| {
                let known = &entry.0;
                known == key
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
    };
    let home = value("HOME").expect("HOME is pinned");
    assert!(home.is_dir(), "HOME exists");
    assert_eq!(value("USERPROFILE"), Some(home.clone()));
    assert_eq!(
        std::fs::read_dir(&home).expect("home").count(),
        0,
        "the module cache starts empty"
    );
    let root = home.parent().and_then(Path::parent).expect("scratch root");
    assert_eq!(
        Some(root.to_path_buf()),
        value("TMPDIR"),
        "HOME lives in scratch"
    );
    let extract = value("DOTNET_BUNDLE_EXTRACT_BASE_DIR").expect("extract dir is pinned");
    assert!(extract.starts_with(root));
    for (key, want) in [
        ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
        ("DOTNET_NOLOGO", "1"),
        ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"),
    ] {
        assert_eq!(value(key), Some(PathBuf::from(want)), "{key}");
    }
    root.to_path_buf()
}

fn bicep_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let root = bicep_scratch(env);
    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("bicepconfig.json"))?)?;
    let cache = config["cacheRootDirectory"].as_str().unwrap_or_default();
    fake_check(
        Path::new(cache).starts_with(&root),
        &format!("bicep's module cache is outside scratch: {config}"),
    )?;
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let file = words
        .last()
        .ok_or_else(|| io::Error::other("bicep got no file"))?
        .clone();
    fake_check(Path::new(&file).starts_with(&root), "file in scratch")?;
    let text = std::fs::read_to_string(&file)?;
    let ok = |stdout: String| {
        Ok(ChildOutput {
            code: Some(0),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    };
    match words[0].as_str() {
        "format" => {
            let formatted = text.replace("  ", " ");
            if words.iter().any(|arg| arg == "--stdout") {
                ok(formatted)
            } else {
                std::fs::write(&file, formatted)?;
                ok(String::new())
            }
        }
        "lint" => {
            fake_check(
                words[..4] == ["lint", "--no-restore", "--diagnostics-format", "sarif"],
                "bicep lint argv has the wrong shape",
            )?;
            if text.contains("= \n") {
                Ok(ChildOutput {
                    code: Some(1),
                    stdout: bicep_sarif(&file, "BCP009", "error", 1, 20).into_bytes(),
                    stderr: Vec::new(),
                })
            } else if text.contains("br:") {
                Ok(ChildOutput {
                    code: Some(1),
                    stdout: bicep_sarif(&file, "BCP190", "error", 1, 10).into_bytes(),
                    stderr: Vec::new(),
                })
            } else if text.contains("unused") {
                ok(bicep_sarif(&file, "no-unused-params", "", 1, 7))
            } else {
                ok(r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#.to_owned())
            }
        }
        other => Err(io::Error::other(format!(
            "unexpected bicep command {other}"
        ))),
    }
}

fn bicep_clean_sarif_exit_one(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout:
            br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#
                .to_vec(),
        stderr: Vec::new(),
    })
}

fn bicep_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn bicep_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"Unhandled exception".to_vec(),
        stderr: Vec::new(),
    })
}

fn bicep_missing_binary(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

#[test]
fn bicep_lint_reports_located_findings_in_a_scratch_home() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    let mut files = single("infra/a.bicep", BICEP_UNUSED);
    let _unused_13 = files.insert("infra/b.bicep".to_owned(), BICEP_CLEAN.to_owned());
    let findings = backend
        .diagnose("bicep", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "infra/a.bicep");
    assert_eq!(findings[0].rule_id, "no-unused-params");
    assert_eq!(findings[0].tool_id, "bicep");
    assert_eq!(
        backend
            .apply_fix("bicep", "infra/a.bicep", BICEP_UNUSED, "lint")
            .expect("check-only"),
        BICEP_UNUSED
    );
}

#[test]
fn bicep_registry_reference_is_an_error_finding_with_a_hint() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    let findings = backend
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_REGISTRY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "BCP190");
    assert!(
        findings[0]
            .message
            .contains("declare the module with bicep.registry_module"),
        "{}",
        findings[0].message
    );
}

#[test]
fn bicep_staged_registry_file_lands_in_the_home_cache() {
    fn cached(
        argv: &[OsString],
        _cwd: &Path,
        env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        let home = env
            .iter()
            .find(|entry| {
                let key = &entry.0;
                key == "HOME"
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
            .ok_or_else(|| io::Error::other("HOME is not pinned"))?;
        let file = home.join(".bicep/br/example/m$/main.json");
        fake_check(
            std::fs::read_to_string(file)? == "{}",
            "bicep registry file has the wrong contents",
        )?;
        fake_check(argv[1] == "lint", "bicep must run lint")?;
        Ok(ChildOutput {
            code: Some(0),
            stdout:
                br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#
                    .to_vec(),
            stderr: Vec::new(),
        })
    }
    let tool = RealTool {
        tool_files: vec![(
            "dx-bicep/home/.bicep/br/example/m$/main.json".to_owned(),
            b"{}".to_vec(),
        )],
        ..bound_tool("cfg/bicepconfig.json", b"{}")
    };
    let findings = backend_for("bicep", tool, cached)
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_CLEAN))
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn bicep_bound_config_is_written_at_the_scratch_root() {
    fn bound(
        argv: &[OsString],
        cwd: &Path,
        env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        let root = bicep_scratch(env);
        let config = std::fs::read_to_string(root.join("bicepconfig.json"))?;
        fake_check(config.contains("bound-marker"), &config)?;
        bicep_fake(argv, cwd, env)
    }
    let backend = backend_for("bicep", bicep_tool("{\"bound-marker\":1}"), bound);
    let findings = backend
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_CLEAN))
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn bicep_format_compares_stdout_and_fix_rewrites_the_file() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    assert_eq!(
        backend
            .diagnose("bicep", "format", &single("infra/a.bicep", BICEP_CLEAN))
            .expect("clean"),
        []
    );
    let findings = backend
        .diagnose("bicep", "format", &single("infra/a.bicep", BICEP_DIRTY))
        .expect("dirty");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "infra/a.bicep");
    assert_eq!(
        backend
            .apply_fix("bicep", "infra/a.bicep", BICEP_DIRTY, "format")
            .expect("fixed"),
        BICEP_CLEAN
    );
}

#[test]
fn bicep_format_fails_on_a_syntax_error_but_not_on_other_lint_errors() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    let err = backend
        .diagnose(
            "bicep",
            "format",
            &single("infra/a.bicep", "param name string = \n"),
        )
        .expect_err("syntax error");
    assert!(
        err.to_string()
            .contains("infra/a.bicep:1:20 does not parse"),
        "{err}"
    );
    assert_eq!(
        backend
            .diagnose("bicep", "format", &single("infra/a.bicep", BICEP_REGISTRY))
            .expect("registry"),
        []
    );
}

#[test]
fn bicep_failures_are_never_clean() {
    let one = single("infra/a.bicep", BICEP_CLEAN);
    let cases: [(Spawn, bool); 4] = [
        (bicep_clean_sarif_exit_one, false),
        (bicep_crash, false),
        (bicep_malformed, true),
        (bicep_missing_binary, false),
    ];
    for (spawn, skip_format) in cases {
        for capability in ["lint", "format"] {
            if capability == "format" && skip_format {
                continue;
            }
            let _unused_14 = backend_for("bicep", plain_tool(), spawn)
                .diagnose("bicep", capability, &one)
                .expect_err("a failed run is an error");
        }
    }
}

#[test]
fn bicep_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..bound_tool("cfg/bicepconfig.json", b"{}")
    };
    let err = backend_for("bicep", tool, bicep_fake)
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_CLEAN))
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}
