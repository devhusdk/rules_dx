use super::*;
use alloc::collections::BTreeSet;
use quality_exec::schema::{Command, FILES, Runfiles, SCRATCH};
use quality_exec::{expanded, launcher, wrapper};
use std::sync::{Mutex, PoisonError};

type Spawned = (Vec<OsString>, PathBuf, Vec<(OsString, OsString)>);

static SPAWNED: Mutex<Vec<Spawned>> = Mutex::new(Vec::new());

static WRAPPERS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

static CLEAN_RUN: Mutex<CleanRun> = Mutex::new(nothing);

fn recorded(argv: &[OsString], cwd: &Path, env: &[(OsString, OsString)]) -> io::Result<ChildOutput> {
    let (stdout, stderr) = (*CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner))(argv);
    let tools_dir = env
        .iter()
        .find(|pair| pair.0 == "PATH")
        .map(|pair| PathBuf::from(&pair.1))
        .filter(|dir| dir.ends_with(wrapper::PATH_TOOLS_DIR));
    if let Some(dir) = tools_dir {
        let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
            .expect("wrapper dir")
            .map(|entry| {
                let path = entry.expect("wrapper entry").path();
                (
                    text_of(path.file_name().expect("name")),
                    std::fs::read_to_string(&path).expect("wrapper"),
                )
            })
            .collect();
        files.sort();
        *WRAPPERS.lock().unwrap_or_else(PoisonError::into_inner) = files;
    }
    SPAWNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((argv.to_vec(), cwd.to_owned(), env.to_vec()));
    Ok(ChildOutput {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn full_runner_spawn(tool_id: &str, tool: RealTool, capability: &str, file: &str) -> Spawned {
    let binary = tool.binary.clone();
    let backend = backend_for(tool_id, tool, recorded);
    backend
        .diagnose(tool_id, capability, &single(file, ""))
        .expect("clean check");
    let mut spawned = SPAWNED.lock().unwrap_or_else(PoisonError::into_inner);
    let at = spawned
        .iter()
        .position(|run| Path::new(&run.0[0]).ends_with(&binary))
        .expect("the full runner spawned the tool");
    spawned.remove(at)
}

fn planned_check(tool_id: &str, tool: RealTool, capability: &str, file: &str) -> Command {
    let backend = backend_for(tool_id, tool, recorded);
    let known = BTreeSet::from([file.to_owned()]);
    split_stage(&backend, tool_id, capability, vec![file.to_owned()], Vec::new(), &known)
        .expect("split plan")
        .check
        .expect("check command")
}

fn text_of(value: &OsStr) -> String {
    value.to_str().expect("UTF-8").to_owned()
}

/// What a tool prints to stdout and stderr for a clean run of the given argv, so the full runner's parse accepts it.
type CleanRun = fn(&[OsString]) -> (String, String);

fn nothing(_argv: &[OsString]) -> (String, String) {
    (String::new(), String::new())
}

fn no_findings(_argv: &[OsString]) -> (String, String) {
    ("[]".to_owned(), String::new())
}

fn pmd_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"PMD"}},"results":[]}]}"#.to_owned(),
        String::new(),
    )
}

fn biome_clean(argv: &[OsString]) -> (String, String) {
    let command = if argv.iter().any(|arg| arg == "format") {
        "format"
    } else {
        "lint"
    };
    (
        serde_json::json!({ "command": command, "diagnostics": [] }).to_string(),
        String::new(),
    )
}

fn djlint_clean(_argv: &[OsString]) -> (String, String) {
    ("0 files would be updated.\n".to_owned(), String::new())
}

fn docstrfmt_clean(_argv: &[OsString]) -> (String, String) {
    ("1 file was checked.\nDone! \u{1f389}\n".to_owned(), String::new())
}

fn checkmake_clean(argv: &[OsString]) -> (String, String) {
    let config = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .find(|arg| arg.ends_with("checkmake.ini"))
        .map(|arg| arg.rsplit('=').next().unwrap_or(arg))
        .unwrap_or_default();
    (
        String::new(),
        format!("Using configuration file: {config:?}\n"),
    )
}

fn vale_clean(_argv: &[OsString]) -> (String, String) {
    ("{}".to_owned(), String::new())
}

fn last_arg(argv: &[OsString]) -> String {
    argv.last().map(|arg| text_of(arg)).unwrap_or_default()
}

fn gplint_clean(argv: &[OsString]) -> (String, String) {
    (serde_json::json!([{ "errors": [], "filePath": last_arg(argv) }]).to_string(), String::new())
}

fn stylelint_clean(argv: &[OsString]) -> (String, String) {
    (serde_json::json!([{ "source": last_arg(argv), "warnings": [] }]).to_string(), String::new())
}

fn graphql_eslint_clean(argv: &[OsString]) -> (String, String) {
    (serde_json::json!([{ "filePath": last_arg(argv), "messages": [] }]).to_string(), String::new())
}

struct Case {
    capability: &'static str,
    clean_run: CleanRun,
    config: Option<&'static str>,
    edition: Option<&'static str>,
    file: &'static str,
    key: &'static str,
    path_tools: &'static [&'static str],
    tool_id: &'static str,
}

const RUNFILES_DIR: &str = "RUNFILES_DIR";
const RUNFILES_MANIFEST_FILE: &str = "RUNFILES_MANIFEST_FILE";

const CASES: &[Case] = &[
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.tex",
        key: "TEXMFCNF",
        tool_id: "chktex",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.typ",
        key: "NO_COLOR",
        tool_id: "typstyle",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "tools/a.sh",
        key: "TMPDIR",
        tool_id: "shellcheck",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: Some(".hadolint.yaml"),
        edition: None,
        file: "docker/Dockerfile",
        key: "TMPDIR",
        tool_id: "hadolint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: checkmake_clean,
        config: Some("checkmake.ini"),
        edition: None,
        file: "build/Makefile",
        key: "TMPDIR",
        tool_id: "checkmake",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: djlint_clean,
        config: None,
        edition: None,
        file: "web/a.html",
        key: RUNFILES_DIR,
        tool_id: "djlint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "web/a.html",
        key: RUNFILES_DIR,
        tool_id: "djlint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: docstrfmt_clean,
        config: Some("pyproject.toml"),
        edition: None,
        file: "docs/a.rst",
        key: RUNFILES_DIR,
        tool_id: "docstrfmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: Some("eslint.config.mjs"),
        edition: None,
        file: "web/a.js",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "eslint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: gplint_clean,
        config: Some(".gplintrc"),
        edition: None,
        file: "features/a.feature",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "gplint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: graphql_eslint_clean,
        config: Some("graphql.config.json"),
        edition: None,
        file: "api/a.graphql",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "graphql_eslint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some("bake.toml"),
        edition: None,
        file: "Makefile",
        key: RUNFILES_DIR,
        tool_id: "mbake",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "web/a.css",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "prettier",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: None,
        edition: None,
        file: "docs/a.md",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "remark",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: stylelint_clean,
        config: Some(".stylelintrc.json"),
        edition: None,
        file: "web/a.css",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "stylelint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: vale_clean,
        config: Some(".vale.ini"),
        edition: None,
        file: "docs/a.rst",
        key: "TMPDIR",
        path_tools: &["rst2html"],
        tool_id: "vale",
    },
    Case {
        capability: "lint",
        clean_run: vale_clean,
        config: Some(".vale.ini"),
        edition: None,
        file: "docs/a.adoc",
        key: "TMPDIR",
        path_tools: &["asciidoctor"],
        tool_id: "vale",
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "config/a.yaml",
        key: RUNFILES_DIR,
        tool_id: "yamllint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a.cs",
        key: "TMPDIR",
        tool_id: "csharpier",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/A.java",
        key: "TMPDIR",
        tool_id: "google_java_format",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.kt",
        key: "TMPDIR",
        tool_id: "ktfmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: pmd_clean,
        config: Some("ruleset.xml"),
        edition: None,
        file: "a/A.java",
        key: "TMPDIR",
        tool_id: "pmd",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some(".scalafmt.conf"),
        edition: None,
        file: "a/A.scala",
        key: "TMPDIR",
        tool_id: "scalafmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.typ",
        key: "TMPDIR",
        tool_id: "tinymist",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.ml",
        key: "TMPDIR",
        tool_id: "topiary",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: biome_clean,
        config: Some("biome.json"),
        edition: None,
        file: "web/a.ts",
        key: "TMPDIR",
        tool_id: "biome",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: biome_clean,
        config: Some("biome.json"),
        edition: None,
        file: "web/a.ts",
        key: "TMPDIR",
        tool_id: "biome",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: Some("go1.26"),
        file: "a/a.go",
        key: "TMPDIR",
        tool_id: "gofumpt",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.jl",
        key: "TMPDIR",
        tool_id: "julia_format",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "go.mod",
        key: "TMPDIR",
        tool_id: "modfmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some(".perlcriticrc"),
        edition: None,
        file: "a/a.pl",
        key: "TMPDIR",
        tool_id: "perlcritic",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some("qmlformat.ini"),
        edition: None,
        file: "a/a.qml",
        key: "TMPDIR",
        tool_id: "qmlformat",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some(".swiftlint.yml"),
        edition: None,
        file: "a/a.swift",
        key: "TMPDIR",
        tool_id: "swift_lint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.zig",
        key: "TMPDIR",
        tool_id: "zig_ast_check",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.zig",
        key: "TMPDIR",
        tool_id: "zig_fmt",
        path_tools: &[],
    },
];

/// A path tool with its own runfiles laid out beside it, for the mode the shared table gives it.
fn helper_tool(root: &Path, name: &str) -> PathTool {
    let dir = root.join("path-tools").join(name);
    std::fs::create_dir_all(&dir).expect("path tool dir");
    let binary = dir.join(name);
    if super::super::tool_env::runfiles(name) == Runfiles::Own {
        std::fs::create_dir_all(dir.join(format!("{name}.runfiles"))).expect("runfiles tree");
    } else {
        std::fs::write(dir.join(format!("{name}.runfiles_manifest")), "").expect("manifest");
    }
    PathTool {
        args: vec!["lead".to_owned()],
        binary,
        name: name.to_owned(),
    }
}

/// The tool a case runs: toolchain tools keep their relative paths, and every runfiles case gets an absolute binary with its own runfiles laid out beside it.
fn case_tool(case: &Case, root: &Path) -> (RealTool, Option<PathBuf>) {
    let configured = RealTool {
        edition: case.edition.map(str::to_owned),
        ..case
            .config
            .map_or_else(plain_tool, |rel| bound_tool(rel, b"{}\n"))
    };
    let (binary, runfiles) = match case.key {
        RUNFILES_DIR => {
            let binary = root.join(case.tool_id).join(case.tool_id);
            let tree = root.join(case.tool_id).join(format!("{}.runfiles", case.tool_id));
            std::fs::create_dir_all(&tree).expect("runfiles tree");
            (binary, Some(tree))
        }
        RUNFILES_MANIFEST_FILE => {
            let binary = root.join(case.tool_id).join(case.tool_id);
            let manifest = root
                .join(case.tool_id)
                .join(format!("{}.runfiles_manifest", case.tool_id));
            std::fs::create_dir_all(root.join(case.tool_id)).expect("tool dir");
            std::fs::write(&manifest, "").expect("runfiles manifest");
            (binary, Some(manifest))
        }
        _ if case.tool_id == "chktex" => (
            PathBuf::from("external/texlive/bin/x86_64-linux/chktex"),
            None,
        ),
        _ => (PathBuf::from(format!("external/{0}/{0}", case.tool_id)), None),
    };
    let path_tools = case
        .path_tools
        .iter()
        .map(|&name| helper_tool(root, name))
        .collect();
    (
        RealTool {
            binary,
            path_tools,
            ..configured
        },
        runfiles,
    )
}

#[test]
fn split_commands_spawn_what_the_full_runner_spawns() {
    let exec_root = std::env::current_dir().expect("exec root");
    let exec_root_text = text_of(exec_root.as_os_str());
    let root = dx_test_scratch::scratch("split-spawns").expect("scratch");
    for case in CASES {
        WRAPPERS.lock().unwrap_or_else(PoisonError::into_inner).clear();
        let tool_id = case.tool_id;
        let label = format!("{tool_id} {}", case.capability);
        let (planned_tool, runfiles) = case_tool(case, root.path());
        let command = planned_check(tool_id, planned_tool, case.capability, case.file);
        let (spawned_tool, _) = case_tool(case, root.path());
        *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = case.clean_run;
        let (argv, cwd, env) = full_runner_spawn(tool_id, spawned_tool, case.capability, case.file);
        let scratch: PathBuf = cwd
            .ancestors()
            .find(|dir| dir.join(&command.cwd) == cwd)
            .expect("cwd under the scratch root")
            .components()
            .collect();
        let scratch_text = text_of(scratch.as_os_str());
        let expand = |template: &str| expanded(template, &scratch_text, &exec_root_text);
        let program = exec_root.join(expand(&command.argv[0]));
        let mut planned_argv = vec![text_of(program.as_os_str())];
        for arg in command.argv.iter().skip(1) {
            if arg == FILES {
                planned_argv.push(expand(&text_of(
                    Path::new(SCRATCH).join(case.file).as_os_str(),
                )));
            } else {
                planned_argv.push(expand(arg));
            }
        }
        let spawned_argv: Vec<String> = argv.iter().map(|arg| text_of(arg)).collect();
        assert_eq!(spawned_argv, planned_argv, "{label} argv");
        let mut planned_env: Vec<(String, String)> = command
            .env
            .iter()
            .map(|pair| (pair.0.clone(), expand(&pair.1)))
            .chain(
                launcher::runfiles_env(command.runfiles, &program)
                    .iter()
                    .map(|pair| (text_of(&pair.0), text_of(&pair.1))),
            )
            .collect();
        let mut spawned_env: Vec<(String, String)> = env
            .iter()
            .map(|pair| (text_of(&pair.0), text_of(&pair.1)))
            .filter(|pair| {
                !command
                    .inherit
                    .iter()
                    .any(|key| key.eq_ignore_ascii_case(&pair.0))
            })
            .collect();
        let spawned_path = spawned_env.iter().position(|pair| pair.0 == "PATH");
        if case.path_tools.is_empty() {
            assert_eq!(spawned_path, None, "{label} sets no PATH");
        } else {
            let at = spawned_path.unwrap_or_else(|| panic!("{label} sets PATH"));
            assert!(
                Path::new(&spawned_env.remove(at).1).ends_with(wrapper::PATH_TOOLS_DIR),
                "{label} PATH is the wrapper dir"
            );
            let planned_wrappers = root.path().join("planned").join(format!("{tool_id}-{}", case.path_tools.join("-")));
            std::fs::create_dir_all(&planned_wrappers).expect("planned wrappers");
            assert_eq!(command.path_tools.len(), case.path_tools.len(), "{label} path tools");
            for helper in &command.path_tools {
                let binary = exec_root.join(&helper.binary);
                let vars: Vec<(String, String)> = launcher::runfiles_env(helper.runfiles, &binary)
                    .iter()
                    .map(|pair| (text_of(&pair.0), text_of(&pair.1)))
                    .collect();
                wrapper::write_path_wrapper(
                    &planned_wrappers,
                    &helper.name,
                    &text_of(binary.as_os_str()),
                    &helper.args,
                    &vars,
                )
                .expect("planned wrapper");
            }
            let mut planned_files: Vec<(String, String)> = std::fs::read_dir(&planned_wrappers)
                .expect("planned dir")
                .map(|entry| {
                    let path = entry.expect("entry").path();
                    (
                        text_of(path.file_name().expect("name")),
                        std::fs::read_to_string(&path).expect("wrapper"),
                    )
                })
                .collect();
            planned_files.sort();
            let spawned_files = WRAPPERS.lock().unwrap_or_else(PoisonError::into_inner).clone();
            assert_eq!(spawned_files, planned_files, "{label} path tool wrappers");
        }
        planned_env.sort();
        spawned_env.sort();
        assert_eq!(spawned_env, planned_env, "{label} env");
        let found = planned_env
            .iter()
            .find(|pair| pair.0 == case.key)
            .unwrap_or_else(|| panic!("{label} spawns with {}", case.key));
        if let Some(path) = runfiles {
            assert_eq!(found.1, text_of(path.as_os_str()), "{label} runfiles");
        }
    }
}
