use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

thread_local! {
    static TERRAFORM_CALLS: RefCell<Vec<Vec<String>>> =
        const { RefCell::new(Vec::new()) };
}

fn cue_vet_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let flags: Vec<String> = argv[1..4]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(flags == ["vet", "-c=false", "-E"], &format!("{flags:?}"))?;
    fake_check(cwd.ends_with("app"), &format!("{cwd:?}"))?;
    let get = |key: &str| {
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
    let scratch = cwd
        .parent()
        .ok_or_else(|| io::Error::other("cue cwd has no scratch root"))?;
    let cache =
        get("CUE_CACHE_DIR").ok_or_else(|| io::Error::other("CUE_CACHE_DIR is not pinned"))?;
    fake_check(
        cache.starts_with(scratch),
        "CUE_CACHE_DIR is outside scratch",
    )?;
    let config =
        get("CUE_CONFIG_DIR").ok_or_else(|| io::Error::other("CUE_CONFIG_DIR is not pinned"))?;
    fake_check(
        config.starts_with(scratch),
        "CUE_CONFIG_DIR is outside scratch",
    )?;
    for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        fake_check(
            !quality_exec::env_key::has(env, key),
            &format!("{key} never reaches cue"),
        )?;
    }
    let targets: Vec<String> = argv[4..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        targets.len() == 1,
        &format!("one package per spawn: {targets:?}"),
    )?;
    fake_check(
        targets[0] == ".:app" || targets[0] == "./lib:lib",
        &format!("vetted by import path with package: {targets:?}"),
    )?;
    let (dir, _) = targets[0]
        .split_once(':')
        .ok_or_else(|| io::Error::other("cue target has no package"))?;
    fake_check(dir == "." || dir.starts_with("./"), &format!("{targets:?}"))?;
    let read = |rel: &str| std::fs::read_to_string(cwd.join(rel)).unwrap_or_default();
    let broken = |stderr: &str| ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    };
    if !read("cue.mod/module.cue").contains("language") {
        return Ok(broken(
            "no language version declared in module.cue; run 'cue mod fix'\n",
        ));
    }
    if dir == "." && read("main.cue").contains("BAD") {
        return Ok(broken(
            "name: conflicting values 1 and string:\n    ./main.cue:1:1\n",
        ));
    }
    if dir == "./lib" && read("lib/g.cue").contains("#T") {
        return Ok(broken("#T.l: structural cycle\n"));
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn pkl_eval_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(words[0] == "eval", &format!("{words:?}"))?;
    for flag in ["--no-cache", "--no-project", "--root-dir"] {
        fake_check(
            words.iter().any(|arg| arg == flag),
            &format!("{flag} in {words:?}"),
        )?;
    }
    let root_dir = words
        .iter()
        .position(|arg| arg == "--root-dir")
        .ok_or_else(|| io::Error::other("pkl argv has no --root-dir"))?;
    let modules = &words[root_dir + 2..];
    let load_only = words.iter().any(|arg| arg == "-x");
    let module = PathBuf::from(
        words
            .last()
            .ok_or_else(|| io::Error::other("pkl argv has no module"))?,
    );
    fake_check(
        module.is_absolute() && module.extension().is_some_and(|ext| ext == "pkl"),
        "pkl evaluates an absolute .pkl module",
    )?;
    fake_check(
        modules.len() == if load_only { 3 } else { 1 },
        &format!("{words:?}"),
    )?;
    for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        fake_check(
            !quality_exec::env_key::has(env, key),
            &format!("{key} never reaches pkl"),
        )?;
    }
    let text = std::fs::read_to_string(&module).unwrap_or_default();
    if text.contains("abstract module") {
        fake_check(load_only, "abstract modules are only loaded")?;
    }
    let located = |file: &Path| {
        format!(
            "\u{2013}\u{2013} Pkl Error \u{2013}\u{2013}\nBoom.\n\n1 | x\n    ^\nat m#x (file://{}, line 1)\n",
            file.display()
        )
        .into_bytes()
    };
    if text.contains("DEPBAD") {
        let dep = module
            .parent()
            .ok_or_else(|| io::Error::other("pkl module has no parent"))?
            .join("lib/dep.pkl");
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: located(&dep),
        });
    }
    if text.contains("BAD") {
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: located(&module),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"x = 1\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn pkl_modules(main: &str) -> BTreeMap<String, String> {
    let mut files = single("app/main.pkl", main);
    let _unused_48 = files.insert("app/lib/dep.pkl".to_owned(), "y = 1\n".to_owned());
    files
}

#[test]
fn pkl_typecheck_evals_each_module_sealed_and_offline() {
    let backend = backend_for("pkl", plain_tool(), pkl_eval_fake);
    let clean = backend
        .diagnose("pkl", "typecheck", &pkl_modules("x = 1\n"))
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
    let found = backend
        .diagnose("pkl", "typecheck", &pkl_modules("BAD\n"))
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "app/main.pkl");
}

#[test]
fn pkl_typecheck_only_loads_abstract_modules() {
    let backend = backend_for("pkl", plain_tool(), pkl_eval_fake);
    let clean = backend
        .diagnose(
            "pkl",
            "typecheck",
            &pkl_modules("abstract module m\nname: String\n"),
        )
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
}

#[test]
fn pkl_typecheck_dependency_failure_is_an_execution_error() {
    let backend = backend_for("pkl", plain_tool(), pkl_eval_fake);
    let mut files = pkl_modules("DEPBAD\n");
    let _unused_49 = files.remove("app/lib/dep.pkl");
    let err = backend
        .diagnose("pkl", "typecheck", &files)
        .expect_err("an unlocatable dependency must not be clean");
    assert!(err.to_string().contains("pkl"), "{err}");
}

fn terraform_calls() -> Vec<Vec<String>> {
    TERRAFORM_CALLS.with(|calls| core::mem::take(&mut *calls.borrow_mut()))
}

fn terraform_tool() -> RealTool {
    let mut tool = plain_tool();
    tool.path_tools = vec![PathTool {
        args: vec!["terraform_preflight".to_owned()],
        binary: PathBuf::from("dx"),
        name: "terraform_preflight".to_owned(),
    }];
    tool
}

fn terraform_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    if argv.get(1).is_some_and(|arg| arg == "terraform_preflight") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let words: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    TERRAFORM_CALLS.with(|calls| calls.borrow_mut().push(words.clone()));
    let unpathed: Vec<(OsString, OsString)> = env
        .iter()
        .filter(|pair| !quality_exec::env_key::is(&pair.0, "PATH"))
        .cloned()
        .collect();
    assert_hermetic(&unpathed);
    let value = |key: &str| {
        env.iter()
            .find(|entry| entry.0 == key)
            .map(|entry| PathBuf::from(&entry.1))
    };
    for key in [
        "TF_DATA_DIR",
        "TF_PLUGIN_CACHE_DIR",
        "TF_CLI_ARGS",
        "DX_TERRAFORM_PLUGIN_DIRS",
    ] {
        fake_check(
            value(key).is_none(),
            &format!("{key} never reaches terraform"),
        )?;
    }
    let config =
        value("TF_CLI_CONFIG_FILE").ok_or_else(|| io::Error::other("cli config is pinned"))?;
    fake_check(std::fs::read(&config)?.is_empty(), "cli config is empty")?;
    if cfg!(unix) {
        let tmp = value("TMPDIR").ok_or_else(|| io::Error::other("TMPDIR is pinned"))?;
        fake_check(
            tmp.as_os_str().len() < 48,
            &format!("socket-safe TMPDIR, got {tmp:?}"),
        )?;
    }
    let dir = PathBuf::from(
        words[0]
            .strip_prefix("-chdir=")
            .ok_or_else(|| io::Error::other("chdir comes first"))?,
    );
    let text = std::fs::read_to_string(dir.join("main.tf")).unwrap_or_default();
    let located = |severity: &str, file: &str| {
        format!(
            r#"{{"severity":"{severity}","summary":"Boom","detail":"d","range":{{"filename":"{file}","start":{{"line":2,"column":3,"byte":1}},"end":{{"line":2,"column":6,"byte":4}}}}}}"#,
            file = json_escape(file)
        )
    };
    match words[1].as_str() {
        "init" => {
            fake_check(
                words.iter().any(|arg| arg == "-json"),
                "terraform init runs with -json",
            )?;
            if text.contains("NOPROVIDER") {
                let line = r#"{"type":"diagnostic","diagnostic":{"severity":"error","summary":"Failed to query available provider packages","detail":"d"}}"#;
                return Ok(ChildOutput {
                    code: Some(1),
                    stdout: format!("{line}\n").into_bytes(),
                    stderr: Vec::new(),
                });
            }
            if text.contains("SYNTAX") {
                let line = format!(
                    r#"{{"type":"diagnostic","diagnostic":{}}}"#,
                    located("error", "main.tf")
                );
                return Ok(ChildOutput {
                    code: Some(1),
                    stdout: format!("{line}\n").into_bytes(),
                    stderr: Vec::new(),
                });
            }
            Ok(ChildOutput {
                code: Some(0),
                stdout: br#"{"type":"init_output","@message":"ok"}"#.to_vec(),
                stderr: Vec::new(),
            })
        }
        "validate" => {
            let diags = if text.contains("RANGELESS") {
                r#"{"severity":"error","summary":"No module","detail":"d"}"#.to_owned()
            } else if text.contains("DEPBAD") {
                located("error", "lib/dep.tf")
            } else if text.contains("BAD") {
                located("error", "main.tf")
            } else {
                String::new()
            };
            let count = i32::from(!diags.is_empty());
            let out = format!(
                r#"{{"format_version":"1.0","valid":{},"error_count":{count},"warning_count":0,"diagnostics":[{diags}]}}"#,
                count == 0
            );
            Ok(ChildOutput {
                code: Some(count),
                stdout: out.into_bytes(),
                stderr: Vec::new(),
            })
        }
        other => Err(io::Error::other(format!("unexpected subcommand {other}"))),
    }
}

fn terraform_files(main: &str) -> BTreeMap<String, String> {
    let mut files = single("app/main.tf", main);
    let _unused_50 = files.insert("app/lib/dep.tf".to_owned(), "# dep\n".to_owned());
    files
}

#[test]
fn terraform_typecheck_clean_runs_init_then_validate_with_an_empty_mirror() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let _unused_51 = terraform_calls();
    let clean = backend
        .diagnose("terraform", "typecheck", &single("app/main.tf", "# ok\n"))
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
    let calls = terraform_calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0][1], "init");
    assert_eq!(calls[1][1], "validate");
    let mirrors: Vec<&String> = calls[0]
        .iter()
        .filter(|arg| arg.starts_with("-plugin-dir="))
        .collect();
    assert_eq!(
        mirrors.len(),
        1,
        "an empty mirror still pins init offline: {calls:?}"
    );
    assert!(
        mirrors[0].ends_with("dx-terraform/empty-mirror"),
        "{mirrors:?}"
    );
}

#[test]
fn terraform_typecheck_maps_a_finding_to_the_owned_file() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let found = backend
        .diagnose(
            "terraform",
            "typecheck",
            &terraform_files("BAD\nxxxxxxx\ny\n"),
        )
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "app/main.tf");
    assert_eq!(found[0].tool_id, "terraform");
    assert_eq!(found[0].rule_id, "validate");
}

#[test]
fn terraform_typecheck_passes_each_mirror_root_absolute_and_in_order() {
    let mut tool = terraform_tool();
    tool.extra_env = vec![(
        "DX_TERRAFORM_PLUGIN_DIRS".to_owned(),
        "mirrors/b|mirrors/a".to_owned(),
    )];
    let backend = backend_for("terraform", tool, terraform_fake);
    let _unused_52 = terraform_calls();
    let _unused_53 = backend
        .diagnose("terraform", "typecheck", &single("app/main.tf", "# ok\n"))
        .expect("diagnosed");
    let calls = terraform_calls();
    let cwd = std::env::current_dir().expect("cwd");
    let mirrors: Vec<String> = calls[0]
        .iter()
        .filter_map(|arg| arg.strip_prefix("-plugin-dir=").map(str::to_owned))
        .collect();
    assert_eq!(
        mirrors,
        vec![
            cwd.join("mirrors/b").to_string_lossy().into_owned(),
            cwd.join("mirrors/a").to_string_lossy().into_owned()
        ]
    );
}

#[test]
fn terraform_typecheck_init_missing_provider_is_an_execution_error() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let err = backend
        .diagnose(
            "terraform",
            "typecheck",
            &single("app/main.tf", "NOPROVIDER\n"),
        )
        .expect_err("never clean");
    assert!(
        err.to_string()
            .contains("Failed to query available provider"),
        "{err}"
    );
}

#[test]
fn terraform_typecheck_init_syntax_error_is_a_finding_and_skips_validate() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let _unused_54 = terraform_calls();
    let found = backend
        .diagnose(
            "terraform",
            "typecheck",
            &single("app/main.tf", "SYNTAX\nxxxxxxx\ny\n"),
        )
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "init");
    let calls = terraform_calls();
    assert!(calls.iter().all(|call| call[1] == "init"), "{calls:?}");
}

#[test]
fn terraform_typecheck_rangeless_validate_error_is_an_execution_error() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let err = backend
        .diagnose(
            "terraform",
            "typecheck",
            &single("app/main.tf", "RANGELESS\n"),
        )
        .expect_err("never clean");
    assert!(err.to_string().contains("No module"), "{err}");
}

#[test]
fn terraform_typecheck_error_in_an_unowned_file_is_an_execution_error() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let mut files = terraform_files("DEPBAD\n");
    let _unused_55 = files.remove("app/lib/dep.tf");
    let _unused_56 = backend
        .diagnose("terraform", "typecheck", &files)
        .expect_err("an unlocatable dependency must not be clean");
}

#[test]
fn terraform_typecheck_runs_every_directory_and_deduplicates_findings() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let _unused_57 = terraform_calls();
    let mut files = BTreeMap::new();
    let _unused_58 = files.insert("a/main.tf".to_owned(), "BAD\nxxxxxxx\ny\n".to_owned());
    let _unused_59 = files.insert("b/main.tf".to_owned(), "BAD\nxxxxxxx\ny\n".to_owned());
    let _unused_60 = files.insert("b/vars.tf".to_owned(), "# v\n".to_owned());
    let found = backend
        .diagnose("terraform", "typecheck", &files)
        .expect("diagnosed");
    let mut paths: Vec<&str> = found.iter().map(|item| item.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["a/main.tf", "b/main.tf"]);
    assert_eq!(
        terraform_calls().len(),
        4,
        "init and validate for each directory"
    );
}

fn cue_module(module: &str, main: &str, lib: &str) -> BTreeMap<String, String> {
    [
        ("app/cue.mod/module.cue", module),
        ("app/lib/g.cue", lib),
        ("app/main.cue", main),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_owned(), text.to_owned()))
    .collect()
}

#[test]
fn cue_typecheck_vets_per_package_from_the_module_root() {
    const MODULE: &str = "module: \"x.com/app\"\nlanguage: version: \"v0.17.0\"\n";
    const APP: &str = "package app\n";
    const LIB: &str = "package lib\n";
    let backend = backend_for("cue", plain_tool(), cue_vet_fake);
    for (files, expected) in [
        (cue_module(MODULE, APP, LIB), vec![]),
        (
            cue_module(MODULE, "package app\nBAD\n", LIB),
            vec![("app/main.cue", "name: conflicting values 1 and string")],
        ),
        (
            cue_module(MODULE, APP, "package lib\n#T: l: #T\n"),
            vec![("app/lib/g.cue", "#T.l: structural cycle")],
        ),
        (
            cue_module("module: \"x.com/app\"\n", APP, LIB),
            vec![(
                "app/cue.mod/module.cue",
                "no language version declared in module.cue; run 'cue mod fix'",
            )],
        ),
    ] {
        let found = backend
            .diagnose("cue", "typecheck", &files)
            .expect("diagnosed");
        let shown: Vec<(&str, &str)> = found
            .iter()
            .map(|item| (item.path.as_str(), item.message.as_str()))
            .collect();
        assert_eq!(shown, expected);
    }
}
