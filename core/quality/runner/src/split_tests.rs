use super::{parse, plan, run_request, tool_paths};
use crate::entry::{RunnerError, SourcePaths};
use crate::request::RequestTool;
use alloc::collections::BTreeMap;
use quality_exec::quoted_parent_dirs;
use quality_exec::schema::{
    Capture, Convergence, EXECROOT, FILE_DIRS, FILES, Plan, Run, Runfiles, SCRATCH,
};
#[cfg(unix)]
use quality_preflight::terraform_preflight::SUBCOMMAND;
use quality_result::decode_validated;
use quality_result::proto::QualityResult;
use serde_json::json;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const TYPOS: Tool = Tool {
    class: "text",
    file: "a.txt",
    id: "typos",
};

const TAPLO: Tool = Tool {
    class: "toml",
    file: "a.toml",
    id: "taplo",
};

const RUFF: Tool = Tool {
    class: "python",
    file: "a/x.py",
    id: "ruff",
};

const ACTIONLINT: Tool = Tool {
    class: "yaml",
    file: ".github/workflows/ci.yml",
    id: "actionlint",
};

const DEADNIX: Tool = Tool {
    class: "nix",
    file: "a.nix",
    id: "deadnix",
};

const SELENE: Tool = Tool {
    class: "lua",
    file: "a.lua",
    id: "selene",
};

const NOTEBOOK_OUTPUTS: Tool = Tool {
    class: "jupyter",
    file: "n.ipynb",
    id: "notebook_outputs",
};

const SORBET: Tool = Tool {
    class: "ruby",
    file: "lib/a.rb",
    id: "sorbet",
};

const TY: Tool = Tool {
    class: "python",
    file: "app/a.py",
    id: "ty",
};

const TY_NOTEBOOK: &str = "{\"cells\": [{\"cell_type\": \"code\", \"execution_count\": null, \"metadata\": {}, \"outputs\": [], \"source\": [\"x = 1\"]}], \"metadata\": {\"language_info\": {\"name\": \"python\"}}, \"nbformat\": 4, \"nbformat_minor\": 5}\n";

const MISSPELLING: &str = concat!("t", "eh");

const FSHARPLINT: Tool = Tool {
    class: "fsharp",
    file: "src/a.fs",
    id: "fsharplint",
};

const FSHARPLINT_CONTEXT: &str = r#"{"defines":["DEBUG"],"langversion":"8.0","refs":["dx-fsharplint/ref/0-lib.dll"],"sources":["src/a.fs"]}"#;

const BUF: Tool = Tool {
    class: "protobuf",
    file: "api/a.proto",
    id: "buf",
};

const FIX_ROUTES: &[FixRoute] = &[
    FixRoute {
        accept: &[0, 2, 8],
        capability: "lint",
        class: "ansible",
        file: "a.yml",
        id: "ansible_lint",
        quiet_stderr: false,
    },
    FixRoute {
        accept: &[0],
        capability: "format",
        class: "erlang",
        file: "a.erl",
        id: "erlfmt",
        quiet_stderr: true,
    },
    FixRoute {
        accept: &[0],
        capability: "format",
        class: "elixir",
        file: "a.ex",
        id: "mix_format",
        quiet_stderr: true,
    },
    FixRoute {
        accept: &[0],
        capability: "format",
        class: "perl",
        file: "a.pl",
        id: "perltidy",
        quiet_stderr: false,
    },
    FixRoute {
        accept: &[0, 1],
        capability: "format",
        class: "ruby",
        file: "a.rb",
        id: "rubocop",
        quiet_stderr: false,
    },
    FixRoute {
        accept: &[0, 1],
        capability: "lint",
        class: "ruby",
        file: "a.rb",
        id: "rubocop",
        quiet_stderr: false,
    },
    FixRoute {
        accept: &[0],
        capability: "format",
        class: "swift",
        file: "a.swift",
        id: "swift_format",
        quiet_stderr: false,
    },
];

const COMPILE_SOURCE: &str = "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij\n";
const ROSLYN_LOG: &str = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CS0029","level":"error","message":{"text":"cannot convert"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/a.cs"},"region":{"startLine":1,"startColumn":1,"endLine":1,"endColumn":2}}}]}]}]}"#;

const UPSTREAM_ONLY: &[Upstream] = &[
    Upstream {
        capability: "typecheck",
        class: "rust",
        file: "src/a.rs",
        id: "rustc",
        log: r#"{"$message_type":"diagnostic","message":"mismatched types","code":{"code":"E0308"},"level":"error","spans":[{"file_name":"src/a.rs","byte_start":11,"byte_end":13,"is_primary":true,"line_start":2,"line_end":2,"column_start":1,"column_end":3,"suggested_replacement":null,"suggestion_applicability":null}],"children":[],"rendered":"error"}"#,
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "csharp",
        file: "src/a.cs",
        id: "roslyn",
        log: ROSLYN_LOG,
        source: COMPILE_SOURCE,
        tool_files: &[("dx-roslyn/up/exit", "1")],
    },
    Upstream {
        capability: "typecheck",
        class: "csharp",
        file: "src/a.cs",
        id: "csc",
        log: ROSLYN_LOG,
        source: COMPILE_SOURCE,
        tool_files: &[("dx-roslyn/up/exit", "1")],
    },
    Upstream {
        capability: "typecheck",
        class: "fsharp",
        file: "src/a.fs",
        id: "fsc",
        log: "/work/root/src/a.fs(2,1): error FS0001: boom\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-fsc/up/exit", "1")],
    },
    Upstream {
        capability: "typecheck",
        class: "erlang",
        file: "src/a.erl",
        id: "erlc",
        log: "src/a.erl:2:9: Warning: variable 'X' is unused\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-erlc/up/exit", "0")],
    },
    Upstream {
        capability: "typecheck",
        class: "elixir",
        file: "lib/a.ex",
        id: "elixirc",
        log: "    warning: variable \"x\" is unused\n    \u{2514}\u{2500} lib/a.ex:2:9: A.f/1\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-elixirc/up/exit", "0")],
    },
    Upstream {
        capability: "typecheck",
        class: "cpp",
        file: "src/a.c",
        id: "clang_syntax",
        log: "src/a.c:1:1: error: unknown type name 'x'\n",
        source: COMPILE_SOURCE,
        tool_files: &[
            ("dx-clang-syntax/up/exit", "1\n"),
            ("dx-clang-syntax/up/driver", "gnu"),
        ],
    },
    Upstream {
        capability: "typecheck",
        class: "cuda",
        file: "src/a.cu",
        id: "nvcc_syntax",
        log: "src/a.cu(1): error: identifier \"x\" is undefined\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-nvcc-syntax/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "fortran",
        file: "src/a.f90",
        id: "flang",
        log: "src/a.f90:3:7: error: No explicit type declared for 'y'\nerror: Semantic errors in src/a.f90\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-compile-check/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "haskell",
        file: "src/A.hs",
        id: "ghc",
        log: "{\"version\":\"1.1\",\"span\":{\"file\":\"src/A.hs\",\"start\":{\"line\":4,\"column\":9},\"end\":{\"line\":4,\"column\":10}},\"severity\":\"Error\",\"code\":88464,\"message\":[\"Variable not in scope: y\"]}\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-compile-check/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "d",
        file: "src/a.d",
        id: "ldc",
        log: "src/a.d:4:9: Error: undefined identifier `y`\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-compile-check/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "ocaml",
        file: "src/a.ml",
        id: "ocaml",
        log: "File \"src/a.ml\", line 4, characters 8-9:\nError: Unbound value y\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-compile-check/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "swift",
        file: "src/a.swift",
        id: "swiftc",
        log: "src/a.swift:4:9: error: cannot find 'y' in scope\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-compile-check/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "zig",
        file: "src/a.zig",
        id: "zig",
        log: "src/a.zig:4:9: error: use of undeclared identifier 'y'\n",
        source: COMPILE_SOURCE,
        tool_files: &[("dx-compile-check/up/exit", "1\n")],
    },
    Upstream {
        capability: "typecheck",
        class: "java",
        file: "j/A.java",
        id: "javac",
        log: r#"{"tool":"javac","exit":1,"diagnostics":[{"file":"j/A.java","line":2,"column":22,"severity":"error","code":"compiler.err.prob.found.req","message":"incompatible types"}]}"#,
        source: "class A {\n  int f() { return \"s\"; }\n}\n",
        tool_files: &[],
    },
    Upstream {
        capability: "typecheck",
        class: "kotlin",
        file: "k/a.kt",
        id: "kotlinc",
        log: r#"{"tool":"kotlinc","exit":1,"diagnostics":[{"file":"k/a.kt","line":2,"column":10,"severity":"error","code":"RETURN_TYPE_MISMATCH","message":"type mismatch"}]}"#,
        source: "fun f(): Int {\n  return \"s\"\n}\n",
        tool_files: &[],
    },
    Upstream {
        capability: "typecheck",
        class: "scala",
        file: "s/A.scala",
        id: "scalac",
        log: r#"{"tool":"scalac","exit":1,"diagnostics":[{"file":"s/A.scala","line":1,"column":24,"severity":"error","code":"scalac","message":"type mismatch"}]}"#,
        source: "object A { val n: Int = \"s\" }\n",
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "go",
        file: "src/a.go",
        id: "errcheck",
        log: r#"{"p":{"errcheck":[{"posn":"src/a.go:1:1","message":"finding"}]}}"#,
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "typecheck",
        class: "go",
        file: "src/a.go",
        id: "gotype",
        log: r#"{"p":{"typecheck":[{"posn":"src/a.go:1:5","message":"undefined: x"}]}}"#,
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "go",
        file: "src/a.go",
        id: "govet",
        log: r#"{"p":{"printf":[{"posn":"src/a.go:1:1","message":"finding"}]}}"#,
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "typecheck",
        class: "typescript",
        file: "src/a.ts",
        id: "tsc",
        log: "src/a.ts(1,14): error TS2322: Type 'string' is not assignable to type 'number'.\n",
        source: "export const n: number = 'x';\n",
        tool_files: &[("dx-tsc/exit/0", "2\n")],
    },
    Upstream {
        capability: "lint",
        class: "cpp",
        file: "src/a.cc",
        id: "clang_tidy",
        log: "1 warning generated.\nsrc/a.cc:1:1: warning: finding [demo-check]\n  x\n  ^\n",
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "go",
        file: "src/a.go",
        id: "staticcheck",
        log: r#"{"p":{"S1000":[{"posn":"src/a.go:1:1","message":"finding"}]}}"#,
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "shell",
        file: "src/a.sh",
        id: "shellcheck",
        log: "src/a.sh:1:1: warning: finding [SC2086]\n",
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "dockerfile",
        file: "src/Dockerfile",
        id: "hadolint",
        log: r#"[{"code":"DL4006","column":1,"file":"src/Dockerfile","level":"warning","line":1,"message":"finding"}]"#,
        source: "FROM scratch\n",
        tool_files: &[],
    },
    Upstream {
        capability: "lint",
        class: "make",
        file: "src/Makefile",
        id: "checkmake",
        log: r#"[{"rule":"minphony","violation":"finding","file_name":"src/Makefile","line_number":1}]"#,
        source: COMPILE_SOURCE,
        tool_files: &[],
    },
];

const CUE: Tool = Tool {
    class: "cue",
    file: "pkg/a.cue",
    id: "cue",
};

struct Fixture {
    _dir: dx_test_scratch::TempDir,
    plan: PathBuf,
    request: PathBuf,
    root: PathBuf,
}

struct Tool {
    class: &'static str,
    file: &'static str,
    id: &'static str,
}

struct FixRoute {
    accept: &'static [i32],
    capability: &'static str,
    class: &'static str,
    file: &'static str,
    id: &'static str,
    quiet_stderr: bool,
}

struct Upstream {
    capability: &'static str,
    class: &'static str,
    file: &'static str,
    id: &'static str,
    log: &'static str,
    source: &'static str,
    tool_files: &'static [(&'static str, &'static str)],
}

fn tool_request(
    tool: &Tool,
    capability: &str,
    text: &str,
) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let dir = dx_test_scratch::scratch("split").unwrap();
    let root = dir.path().to_path_buf();
    let source = root.join(tool.file);
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, text).unwrap();
    let request = root.join("request.json");
    let doc = json!({
        "schema_version": 1i32,
        "producer": "//pkg:src",
        "capability": capability,
        "scratch_parent": root.join("scratch").to_str().unwrap(),
        "stages": [{"tool": tool.id, "classes": [tool.class], "sources": [tool.file]}],
        "sources": [{"workspace": tool.file, "exec": source.to_str().unwrap()}],
        "tools": {tool.id: {"binary": format!("external/{0}/{0}", tool.id), "files": [], "env": [], "upstream": []}},
    });
    fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
    fs::create_dir_all(root.join("scratch")).unwrap();
    (dir, root, request)
}

fn batched_fixture(tool: &Tool, capability: &str, files: &[(&str, &str)]) -> Fixture {
    let (dir, root, request) = tool_request(tool, capability, "");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
    let mut sources = Vec::new();
    for &(rel, text) in files {
        let source = root.join(rel);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, text).unwrap();
        sources.push(json!({"workspace": rel, "exec": source.to_str().unwrap()}));
    }
    doc["sources"] = json!(sources);
    doc["stages"][0]["sources"] = json!(files.iter().map(|pair| pair.0).collect::<Vec<_>>());
    fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
    let plan_path = root.join("plan.json");
    plan(request.to_str().unwrap(), plan_path.to_str().unwrap()).unwrap();
    Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    }
}

fn batch_args(fixture: &Fixture, rels: &[&str]) -> Vec<String> {
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let files: Vec<PathBuf> = rels
        .iter()
        .map(|rel| Path::new(SCRATCH).join(rel))
        .collect();
    let dirs = quoted_parent_dirs(files.iter().map(PathBuf::as_path)).unwrap_or_default();
    let mut args = Vec::new();
    for arg in check_argv(&planned).iter().skip(1) {
        if arg == FILES {
            args.extend(files.iter().map(|file| file.to_str().unwrap().to_owned()));
        } else {
            args.push(arg.replace(FILE_DIRS, &dirs));
        }
    }
    args
}

fn check_argv(planned: &Plan) -> Vec<String> {
    planned.stages[0]
        .checks
        .first()
        .map(|step| step.command.argv.clone())
        .unwrap_or_default()
}

fn edited(request: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(request).unwrap()).unwrap();
    edit(&mut doc);
    fs::write(request, serde_json::to_vec(&doc).unwrap()).unwrap();
}

fn planned_from(root: &Path, request: &Path) -> (PathBuf, Plan) {
    let plan_path = root.join("plan.json");
    plan(request.to_str().unwrap(), plan_path.to_str().unwrap()).unwrap();
    let planned = Plan::from_json(&fs::read(&plan_path).unwrap()).unwrap();
    (plan_path, planned)
}

fn run(args: Vec<String>, code: i32, stderr: Vec<u8>) -> Run {
    let mut captured = Run::default();
    captured.args = args;
    captured.code = Some(code);
    captured.stderr = stderr;
    captured
}

fn capture(runs: Vec<Run>) -> Capture {
    let mut captured = Capture::default();
    captured.runs = runs;
    captured
}

fn fixture(capability: &str, text: &str) -> Fixture {
    tool_fixture(&TAPLO, capability, text)
}

fn tool_fixture(tool: &Tool, capability: &str, text: &str) -> Fixture {
    let (dir, root, request) = tool_request(tool, capability, text);
    let plan_path = root.join("plan.json");
    plan(request.to_str().unwrap(), plan_path.to_str().unwrap()).unwrap();
    Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    }
}

fn staged_args(fixture: &Fixture) -> Vec<String> {
    tool_staged_args(fixture, &TAPLO)
}

fn tool_staged_args(fixture: &Fixture, tool: &Tool) -> Vec<String> {
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let staged = Path::new(SCRATCH)
        .join(tool.file)
        .to_str()
        .unwrap()
        .to_owned();
    check_argv(&planned)
        .iter()
        .skip(1)
        .map(|arg| {
            if arg == FILES {
                staged.clone()
            } else {
                arg.clone()
            }
        })
        .collect()
}

fn parsed(fixture: &Fixture, capture: &Capture) -> Result<QualityResult, String> {
    let utf8 = |path: &Path| path.to_str().map(str::to_owned).ok_or("path is not UTF-8");
    let capture_path = fixture.root.join("capture.json");
    fs::write(&capture_path, capture.to_json()).map_err(|error| error.to_string())?;
    let out = fixture.root.join("result.pb");
    parse(
        &utf8(&fixture.request)?,
        &utf8(&capture_path)?,
        &utf8(&out)?,
        Some("core"),
    )
    .map_err(|error| error.to_string())?;
    let bytes = fs::read(out).map_err(|error| error.to_string())?;
    decode_validated(&bytes).map_err(|error| error.to_string())
}

#[test]
fn plan_holds_no_workspace_scratch_or_version() {
    let fixture = fixture("format", "a=1\n");
    let text = fs::read_to_string(&fixture.plan).unwrap();
    let planned = Plan::from_json(text.as_bytes()).unwrap();
    let root = fixture.root.to_str().unwrap();
    let mut commands: Vec<_> = planned.stages[0]
        .checks
        .iter()
        .map(|step| &step.command)
        .collect();
    commands.extend(planned.stages[0].fix.as_ref().map(|fix| &fix.command));
    for command in commands {
        for arg in command
            .argv
            .iter()
            .chain(command.env.iter().map(|pair| &pair.1))
        {
            assert!(!arg.contains(root), "{arg} holds the test root");
            assert!(!Path::new(arg).is_absolute(), "{arg} is absolute");
        }
    }
    assert!(check_argv(&planned).contains(&FILES.to_owned()));
    let mut keyless = planned;
    keyless.sources = BTreeMap::new();
    let keyed = keyless.to_json();
    assert!(!keyed.contains("scratch\""), "{keyed}");
    assert!(
        !keyed.contains(
            &serde_json::to_string(root)
                .unwrap()
                .trim_matches('"')
                .to_owned()
        ),
        "{keyed}"
    );
    assert!(!text.contains(env!("CARGO_PKG_VERSION")), "{text}");
}

#[test]
fn parse_reports_the_captured_check() {
    let fixture = fixture("format", "a=1\n");
    let staged = Path::new(SCRATCH).join("a.toml");
    let stderr = format!(
        "ERROR taplo:format_files: the file is not properly formatted path=\"{}\"\n",
        staged.display()
    );
    let mut capture = capture(vec![
        run(staged_args(&fixture), 1i32, stderr.into_bytes()),
        run(staged_args(&fixture), 0i32, Vec::new()),
    ]);
    capture.changed = [("a.toml".to_owned(), "a = 1\n".to_owned())].into();
    capture.convergence = Convergence::Stable;
    capture.rounds = 1;
    let result = parsed(&fixture, &capture).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].path, "a.toml");
    assert_eq!(result.terminal_diagnostics, Vec::new());
    assert_eq!(result.replacements.len(), 1);
}

#[test]
fn parse_writes_the_same_result_whatever_the_scratch_root() {
    let fixture = fixture("lint", "a=1\n");
    let stderr = format!(
        "error: cannot resolve {SCRATCH}/a.toml and {SCRATCH}\n  \u{250c}\u{2500} {SCRATCH}/a.toml:1:1\n"
    );
    let mut capture = capture(vec![run(staged_args(&fixture), 1i32, stderr.into_bytes())]);
    capture.convergence = Convergence::Stable;
    let first = parsed(&fixture, &capture).unwrap();
    let again = parsed(&fixture, &capture).unwrap();
    let message = &first.initial_diagnostics[0].message;
    assert!(!message.contains("dx-scratch-"), "{message}");
    assert_eq!(message, "cannot resolve a.toml and .");
    assert_eq!(first, again);
}

#[test]
fn parse_keeps_a_scratch_looking_path_that_is_not_a_recorded_root() {
    let fixture = fixture("lint", "a=1\n");
    let foreign_dir = fixture.root.join("scratch").join("dx-scratch-abc");
    let foreign = foreign_dir.to_str().unwrap();
    let stderr = format!(
        "error: {SCRATCH}/a.toml clashes with {foreign}/a.toml\n  \u{250c}\u{2500} {SCRATCH}/a.toml:1:1\n"
    );
    let mut capture = capture(vec![run(staged_args(&fixture), 1i32, stderr.into_bytes())]);
    capture.convergence = Convergence::Stable;
    let result = parsed(&fixture, &capture).unwrap();
    assert_eq!(
        result.initial_diagnostics[0].message,
        format!("a.toml clashes with {foreign}/a.toml")
    );
}

fn bind_config(root: &Path, request: &Path, tool_id: &str) {
    let bound = root.join("bound.cfg");
    fs::write(&bound, "").unwrap();
    edited(request, |doc| {
        let entry = &mut doc["tools"][tool_id];
        entry["config"] = json!("cfg/bound.cfg");
        entry["files"] = json!([{"mirror_rel": "cfg/bound.cfg", "exec": bound.to_str().unwrap()}]);
    });
}

#[test]
fn single_spawn_tools_plan_and_parse_a_clean_check() {
    let cases = [
        ("jsonnet", "a.jsonnet", "jsonnetfmt", "format", false),
        ("jsonnet", "a.jsonnet", "jsonnet_lint", "lint", false),
        ("typst", "a.typ", "typstyle", "format", false),
        ("xml", "a.xml", "xml_check", "lint", false),
        ("nix", "a.nix", "nixfmt", "format", false),
        ("cpp", "a.cc", "clang_format", "format", false),
        ("shell", "a.sh", "shfmt", "format", false),
        ("lua", "a.lua", "stylua", "format", false),
        ("yaml", "a.yaml", "yamlfmt", "format", false),
        ("yaml", ".github/workflows/ci.yml", "zizmor", "lint", false),
        ("d", "a.d", "dscanner", "lint", true),
        ("cmake", "CMakeLists.txt", "gersemi", "format", true),
        ("haskell", "A.hs", "hlint", "lint", true),
        ("markdown", "a.md", "vale", "lint", true),
    ];
    for (class, file, id, capability, config) in cases {
        let tool = Tool { class, file, id };
        let (dir, root, request) = tool_request(&tool, capability, "{}\n");
        if config {
            bind_config(&root, &request, id);
        }
        let (plan_path, _) = planned_from(&root, &request);
        let fixture = Fixture {
            _dir: dir,
            plan: plan_path,
            request,
            root,
        };
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        assert_eq!(planned.stages.len(), 1, "{id}");
        assert_eq!(planned.stages[0].tool, id);
        let mut ran = run(tool_staged_args(&fixture, &tool), 0i32, Vec::new());
        match id {
            "zizmor" | "hlint" => ran.stdout = b"[]".to_vec(),
            "vale" => ran.stdout = b"{}".to_vec(),
            _ => {}
        }
        let mut clean = capture(vec![ran]);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean).unwrap();
        assert_eq!(result.initial_diagnostics, Vec::new(), "{id}");
        assert_eq!(result.replacements, Vec::new(), "{id}");
    }
}

#[test]
fn config_tools_without_a_bound_config_have_no_plan() {
    for (class, file, id, capability) in [
        ("d", "a.d", "dscanner", "lint"),
        ("cmake", "CMakeLists.txt", "gersemi", "format"),
        ("haskell", "A.hs", "hlint", "lint"),
        ("markdown", "a.md", "vale", "lint"),
    ] {
        let (_dir, root, request) = tool_request(&Tool { class, file, id }, capability, "x\n");
        let output = root.join("plan.json");
        let error = plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap_err();
        assert!(!error.to_string().is_empty(), "{id}");
        assert!(!output.exists(), "{id}");
    }
}

#[test]
fn each_file_tools_spawn_once_per_file() {
    for (class, file, id, capability) in [
        ("latex", "a.tex", "chktex", "lint"),
        ("haskell", "A.hs", "ormolu", "format"),
    ] {
        let tool = Tool { class, file, id };
        let fixture = batched_fixture(&tool, capability, &[(file, "x\n"), ("b/B.hs", "y\n")]);
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        assert_eq!(planned.stages[0].check_budget, Some(0), "{id}");
        let runs: Vec<Run> = [file, "b/B.hs"]
            .iter()
            .map(|rel| run(batch_args(&fixture, &[rel]), 0i32, Vec::new()))
            .collect();
        let mut clean = capture(runs);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean).unwrap();
        assert_eq!(result.initial_diagnostics, Vec::new(), "{id}");
    }
}

#[test]
fn parse_rejects_a_capture_for_other_arguments() {
    let fixture = fixture("lint", "a = 1\n");
    let capture = capture(vec![run(vec!["lint".to_owned()], 0i32, Vec::new())]);
    let error = parsed(&fixture, &capture).unwrap_err();
    assert!(error.contains("where the parser expects"), "{error}");
}

#[test]
fn parse_rejects_an_unparsed_run() {
    let fixture = fixture("lint", "a = 1\n");
    let clean = run(staged_args(&fixture), 0i32, Vec::new());
    let capture = capture(vec![clean.clone(), clean]);
    let error = parsed(&fixture, &capture).unwrap_err();
    assert!(error.contains("was never parsed"), "{error}");
}

#[test]
fn plan_refuses_a_typecheck_shard() {
    let (_dir, root, request) = tool_request(&RUFF, "typecheck", "a = 1\n");
    let output = root.join("plan.json");
    let error = plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap_err();
    assert!(
        error.to_string().contains("ruff has no split plan"),
        "{error}"
    );
    assert!(!output.exists());
}

#[test]
fn split_flags_name_what_is_missing() {
    assert_eq!(
        super::plan_args(&["--request".to_owned()]),
        Err("--request needs a value".to_owned())
    );
    assert_eq!(
        super::parse_args(&["--request".to_owned(), "r".to_owned()]),
        Err("missing --capture".to_owned())
    );
    assert_eq!(
        super::plan_args(&["--bogus".to_owned()]),
        Err("unknown argument --bogus".to_owned())
    );
}

#[test]
fn batched_tools_plan_a_check_budget() {
    let budget = u64::try_from(quality_commands::commands::ARGV_BATCH_BUDGET).unwrap();
    for (id, class, file, capability) in [
        ("buildifier", "starlark", "BUILD.bazel", "format"),
        ("buildifier", "starlark", "BUILD.bazel", "lint"),
        ("keep_sorted", "text", "a.txt", "lint"),
        ("typos", "text", "a.txt", "lint"),
    ] {
        let tool = Tool { class, file, id };
        let fixture = tool_fixture(&tool, capability, "x = 1\n");
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        assert_eq!(planned.stages[0].check_budget, Some(budget), "{id}");
        assert!(check_argv(&planned).contains(&FILES.to_owned()), "{id}");
    }
    let single = fixture("format", "a = 1\n");
    let planned = Plan::from_json(&fs::read(&single.plan).unwrap()).unwrap();
    assert_eq!(planned.stages[0].check_budget, None);
}

#[test]
fn parse_replays_the_batches_exec_ran() {
    let fixture = batched_fixture(
        &TYPOS,
        "lint",
        &[("a.txt", "the\n"), ("b.txt", &format!("{MISSPELLING}\n"))],
    );
    let staged = Path::new(SCRATCH).join("b.txt");
    let typo = json!({
        "type": "typo",
        "path": staged.to_str().unwrap(),
        "line_num": 1i32,
        "byte_offset": 0i32,
        "typo": MISSPELLING,
        "corrections": ["the"],
    });
    let mut second = run(batch_args(&fixture, &["b.txt"]), 2i32, Vec::new());
    second.stdout = format!("{typo}\n").into_bytes();
    let mut split = capture(vec![
        run(batch_args(&fixture, &["a.txt"]), 0i32, Vec::new()),
        second,
    ]);
    split.convergence = Convergence::Stable;
    split.rounds = 1;
    let result = parsed(&fixture, &split).unwrap();
    let paths: Vec<&str> = result
        .initial_diagnostics
        .iter()
        .map(|found| found.path.as_str())
        .collect();
    assert_eq!(paths, vec!["b.txt"]);
    let mut whole = capture(vec![run(
        batch_args(&fixture, &["a.txt", "b.txt"]),
        0i32,
        Vec::new(),
    )]);
    whole.convergence = Convergence::Stable;
    whole.rounds = 1;
    assert_eq!(
        parsed(&fixture, &whole).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn parse_rejects_a_batch_that_checks_none_of_the_files() {
    let fixture = batched_fixture(&TYPOS, "lint", &[("a.txt", "the\n"), ("b.txt", "the\n")]);
    let mut stray = capture(vec![run(
        batch_args(&fixture, &["c.txt"]),
        0i32,
        Vec::new(),
    )]);
    stray.convergence = Convergence::Stable;
    stray.rounds = 1;
    let error = parsed(&fixture, &stray).unwrap_err();
    assert!(error.contains("checks none of the next files"), "{error}");
}

#[test]
fn ruff_plans_first_party_roots_per_spawn_and_parses_a_clean_check() {
    for capability in ["format", "lint"] {
        let fixture = batched_fixture(
            &RUFF,
            capability,
            &[("a/x.py", "x = 1\n"), ("b/y.py", "y = 1\n")],
        );
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        let roots = format!("src = [{FILE_DIRS}]");
        let stage = &planned.stages[0];
        assert!(check_argv(&planned).contains(&roots), "{capability}");
        let fix = stage.fix.as_ref().unwrap();
        assert!(fix.command.argv.contains(&roots), "{capability}");
        assert!(fix.cell_sources, "{capability}");
        assert_eq!(
            fix.accept,
            if capability == "lint" {
                vec![0i32, 1i32]
            } else {
                vec![0i32]
            },
            "{capability}"
        );
        assert_eq!(stage.placeholders, vec!["a/x.py", "b/y.py"], "{capability}");
        assert!(stage.check_budget.is_some(), "{capability}");
        let mut clean = capture(vec![run(
            batch_args(&fixture, &["a/x.py", "b/y.py"]),
            0i32,
            Vec::new(),
        )]);
        clean.runs[0].stdout = b"[]".to_vec();
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean).unwrap();
        assert_eq!(result.initial_diagnostics, Vec::new(), "{capability}");
    }
}

#[test]
fn pydoclint_reads_its_own_runfiles_and_keeps_files() {
    let tool = Tool {
        class: "python",
        file: "a.py",
        id: "pydoclint",
    };
    let fixture = tool_fixture(&tool, "lint", "x = 1\n");
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let stage = &planned.stages[0];
    assert_eq!(stage.checks[0].command.runfiles, Runfiles::Own);
    assert!(stage.fix.is_none());
    let mut clean = capture(vec![run(
        tool_staged_args(&fixture, &tool),
        0i32,
        Vec::new(),
    )]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn rustfmt_plans_one_spawn_with_its_base_and_placeholders() {
    let tool = Tool {
        class: "rust",
        file: "src/lib.rs",
        id: "rustfmt",
    };
    let (_dir, root, request) = tool_request(&tool, "format", "");
    let config = root.join("rustfmt.toml");
    fs::write(&config, "").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["rustfmt"];
        entry["config"] = json!("rustfmt.toml");
        entry["edition"] = json!("2024");
        entry["files"] = json!([{"mirror_rel": "rustfmt.toml", "exec": config.to_str().unwrap()}]);
    });
    let (_plan, planned) = planned_from(&root, &request);
    let stage = &planned.stages[0];
    assert_eq!(stage.check_budget, None);
    assert!(check_argv(&planned).contains(&"--check".to_owned()));
    assert!(check_argv(&planned).contains(&"2024".to_owned()));
    let fix = stage.fix.as_ref().unwrap();
    assert_eq!(fix.accept, vec![0i32]);
    assert!(!fix.cell_sources);
    assert!(!fix.command.argv.contains(&"--check".to_owned()));
    assert_eq!(stage.placeholders, vec!["src/lib.rs"]);
}

#[test]
fn rustfmt_without_its_base_has_no_plan() {
    let tool = Tool {
        class: "rust",
        file: "src/lib.rs",
        id: "rustfmt",
    };
    let (_dir, root, request) = tool_request(&tool, "format", "");
    let output = root.join("plan.json");
    assert!(plan(request.to_str().unwrap(), output.to_str().unwrap()).is_err());
    assert!(!output.exists());
}

#[test]
fn delegated_clippy_spawns_nothing_and_parses_its_upstream_diagnostics() {
    let tool = Tool {
        class: "rust",
        file: "src/lib.rs",
        id: "clippy",
    };
    let (dir, root, request) = tool_request(&tool, "lint", "fn main() {}\n");
    let upstream = root.join("clippy.json");
    fs::write(&upstream, "").unwrap();
    edited(&request, |doc| {
        doc["tools"]["clippy"]["binary"] = serde_json::Value::Null;
        doc["tools"]["clippy"]["upstream"] = json!([upstream.to_str().unwrap()]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let stage = &planned.stages[0];
    assert!(stage.checks.is_empty());
    assert!(stage.fix.is_none());
    assert_eq!(stage.check_budget, None);
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(Vec::new());
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

fn actionlint_with(shellcheck: &str) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let (dir, root, request) = tool_request(&ACTIONLINT, "lint", "on: push\n");
    edited(&request, |doc| {
        doc["tools"]["actionlint"]["path_tools"] =
            json!([{"name": "shellcheck", "binary": shellcheck}]);
    });
    (dir, root, request)
}

#[test]
fn actionlint_puts_shellcheck_on_path_and_parses_a_clean_check() {
    let (dir, root, request) = actionlint_with("external/dx_tools/shellcheck-v0.11.0/shellcheck");
    let (plan_path, planned) = planned_from(&root, &request);
    let check = &planned.stages[0].checks[0].command;
    assert_eq!(check.path_tools.len(), 1);
    assert_eq!(check.path_tools[0].name, "shellcheck");
    assert_eq!(
        check.path_tools[0].binary,
        "external/dx_tools/shellcheck-v0.11.0/shellcheck"
    );
    assert_eq!(check.path_tools[0].runfiles, Runfiles::None);
    assert!(check.env.iter().all(|pair| pair.0 != "PATH"));
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(
        tool_staged_args(&fixture, &ACTIONLINT),
        0i32,
        Vec::new(),
    )]);
    clean.runs[0].stdout = b"[]".to_vec();
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn a_path_tool_keeps_its_binary_name_and_leading_args_in_the_plan() {
    let (_dir, root, request) = tool_request(&ACTIONLINT, "lint", "on: push\n");
    edited(&request, |doc| {
        doc["tools"]["actionlint"]["path_tools"] =
            json!([{"name": "shellcheck", "binary": "external/dx_tools/sc", "args": ["lead"]}]);
    });
    let (_plan, planned) = planned_from(&root, &request);
    let check = &planned.stages[0].checks[0].command;
    assert_eq!(check.path_tools[0].binary, "external/dx_tools/sc");
    assert_eq!(check.path_tools[0].args, vec!["lead"]);
}

fn deadnix_flags(config: Option<&str>) -> Vec<String> {
    let (_dir, root, request) = tool_request(&DEADNIX, "lint", "{ }\n");
    if let Some(text) = config {
        let bound = root.join("deadnix.txt");
        fs::write(&bound, text).unwrap();
        edited(&request, |doc| {
            let entry = &mut doc["tools"]["deadnix"];
            entry["config"] = json!("cfg/deadnix.txt");
            entry["files"] =
                json!([{"mirror_rel": "cfg/deadnix.txt", "exec": bound.to_str().unwrap()}]);
        });
    }
    let (_plan, planned) = planned_from(&root, &request);
    check_argv(&planned)
        .into_iter()
        .filter(|arg| arg.starts_with("--no-lambda"))
        .collect()
}

#[test]
fn deadnix_plans_the_flags_its_bound_config_names() {
    assert_eq!(deadnix_flags(None), Vec::<String>::new());
    assert_eq!(
        deadnix_flags(Some("bindings\nlambda-arg\n")),
        vec!["--no-lambda-pattern-names"]
    );
    assert_eq!(
        deadnix_flags(Some("bindings\n")),
        vec!["--no-lambda-arg", "--no-lambda-pattern-names"]
    );
}

#[test]
fn deadnix_parses_its_capture_with_the_bound_config() {
    let (dir, root, request) = tool_request(&DEADNIX, "lint", "{ }\n");
    let bound = root.join("deadnix.txt");
    fs::write(&bound, "bindings\n").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["deadnix"];
        entry["config"] = json!("cfg/deadnix.txt");
        entry["files"] =
            json!([{"mirror_rel": "cfg/deadnix.txt", "exec": bound.to_str().unwrap()}]);
    });
    let (plan_path, _planned) = planned_from(&root, &request);
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(
        tool_staged_args(&fixture, &DEADNIX),
        0i32,
        Vec::new(),
    )]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

fn selene_tool_files(user_std: Option<&str>) -> Vec<String> {
    let (_dir, root, request) = tool_request(&SELENE, "lint", "local x = 1\n");
    let std = root.join("std.yml");
    fs::write(&std, "").unwrap();
    edited(&request, |doc| {
        let mut files = vec![
            json!({"mirror_rel": "cfg/selene.toml", "exec": std.to_str().unwrap()}),
            json!({"mirror_rel": "dx-selene/lua54.yml", "exec": std.to_str().unwrap()}),
        ];
        if let Some(rel) = user_std {
            files.push(json!({"mirror_rel": rel, "exec": std.to_str().unwrap()}));
        }
        doc["tools"]["selene"]["config"] = json!("cfg/selene.toml");
        doc["tools"]["selene"]["files"] = json!(files);
    });
    let (_plan, planned) = planned_from(&root, &request);
    let exec = std.to_str().unwrap().to_owned();
    planned.stages[0]
        .tool_files
        .iter()
        .map(|pair| {
            assert_eq!(pair.1, exec);
            pair.0.clone()
        })
        .collect()
}

#[test]
fn selene_plans_the_shipped_std_at_the_root_unless_the_user_ships_one() {
    assert_eq!(
        selene_tool_files(None),
        vec!["cfg/selene.toml", "lua54.yml"]
    );
    assert_eq!(
        selene_tool_files(Some("cfg/lua54.toml")),
        vec!["cfg/selene.toml", "cfg/lua54.toml"]
    );
}

#[test]
fn lychee_stages_markdown_siblings_as_context() {
    let tool = Tool {
        class: "markdown",
        file: "docs/a.md",
        id: "lychee",
    };
    let (dir, root, request) = tool_request(&tool, "lint", "[b](b.md)\n");
    let sibling = root.join("b.md");
    fs::write(&sibling, "# b\n").unwrap();
    edited(&request, |doc| {
        doc["siblings"] = json!([{"workspace": "docs/b.md", "exec": sibling.to_str().unwrap()}]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    assert_eq!(
        planned.context,
        BTreeMap::from([("docs/b.md".to_owned(), sibling.to_str().unwrap().to_owned())])
    );
    assert!(check_argv(&planned).contains(&SCRATCH.to_owned()));
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(
        tool_staged_args(&fixture, &tool),
        0i32,
        Vec::new(),
    )]);
    clean.runs[0].stdout = br#"{"fail_map":{}}"#.to_vec();
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn fix_routes_plan_their_exit_codes_and_stderr_rules() {
    for route in FIX_ROUTES {
        let tool = Tool {
            class: route.class,
            file: route.file,
            id: route.id,
        };
        let (_dir, root, request) = tool_request(&tool, route.capability, "");
        let (_plan, planned) = planned_from(&root, &request);
        let fix = planned.stages[0].fix.as_ref().unwrap();
        let label = format!("{} {}", route.id, route.capability);
        assert_eq!(fix.accept, route.accept, "{label} accept");
        assert_eq!(fix.quiet_stderr, route.quiet_stderr, "{label} quiet_stderr");
        assert_eq!(
            !fix.crash.is_empty(),
            route.id == "rubocop",
            "{label} crash"
        );
    }
}

#[test]
fn the_planned_rubocop_crash_patterns_find_what_the_check_parser_finds() {
    let tool = Tool {
        class: "ruby",
        file: "a.rb",
        id: "rubocop",
    };
    let (_dir, root, request) = tool_request(&tool, "format", "");
    let (_plan, planned) = planned_from(&root, &request);
    let crash = &planned.stages[0].fix.as_ref().unwrap().crash;
    let samples: &[&[u8]] = &[
        b"",
        b"warning: nothing wrong\n",
        b"\x1b[1mAn error occurred while Style/Foo cop was inspecting a.rb:3:1.\x1b[0m\n2 errors occurred:\n",
        b"  1 error occurred:  \nAn error occurred while Layout/Bar cop was inspecting b.rb.\n",
        b"3 errors occurred:\n",
        b"x errors occurred:\n10 errors found\n",
        b"An error occurred while loading config\n",
    ];
    for sample in samples {
        assert_eq!(
            quality_exec::crash_line(crash, sample),
            quality_finding::common::rubocop_crash(sample),
            "{}",
            String::from_utf8_lossy(sample)
        );
    }
}

#[test]
fn notebook_outputs_plans_an_outputs_only_fix_and_parses_a_clean_check() {
    let clean_notebook =
        "{\"cells\": [], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 5}\n";
    let fixture = batched_fixture(&NOTEBOOK_OUTPUTS, "lint", &[("n.ipynb", clean_notebook)]);
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let fix = planned.stages[0].fix.as_ref().unwrap();
    assert!(fix.outputs_only);
    assert!(!fix.cell_sources);
    assert_eq!(fix.accept, vec![0i32]);
    let mut clean = capture(vec![run(
        batch_args(&fixture, &["n.ipynb"]),
        0i32,
        Vec::new(),
    )]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

fn upstream_request(case: &Upstream) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let tool = Tool {
        class: case.class,
        file: case.file,
        id: case.id,
    };
    let (dir, root, request) = tool_request(&tool, case.capability, case.source);
    let log = root.join("up.log");
    fs::write(&log, case.log).unwrap();
    let mut files = Vec::new();
    for (index, &(rel, text)) in case.tool_files.iter().enumerate() {
        let staged = root.join(format!("tool-file-{index}"));
        fs::write(&staged, text).unwrap();
        files.push(json!({"mirror_rel": rel, "exec": staged.to_str().unwrap()}));
    }
    edited(&request, |doc| {
        let entry = &mut doc["tools"][case.id];
        entry["binary"] = serde_json::Value::Null;
        entry["upstream"] = json!([log.to_str().unwrap()]);
        entry["files"] = json!(files);
    });
    (dir, root, request)
}

fn full_runner_result(root: &Path, request: &Path) -> QualityResult {
    let out = root.join("full.pb");
    crate::entry::run_request(
        request.to_str().unwrap(),
        out.to_str().unwrap(),
        Some("core"),
    )
    .unwrap();
    decode_validated(&fs::read(out).unwrap()).unwrap()
}

#[test]
fn upstream_rows_plan_no_command_and_parse_what_the_full_runner_reports() {
    for case in UPSTREAM_ONLY {
        let (dir, root, request) = upstream_request(case);
        let (plan_path, planned) = planned_from(&root, &request);
        let stage = &planned.stages[0];
        assert!(stage.checks.is_empty(), "{}", case.id);
        assert!(stage.fix.is_none(), "{}", case.id);
        assert!(stage.tool_files.is_empty(), "{}", case.id);
        let fixture = Fixture {
            _dir: dir,
            plan: plan_path,
            request,
            root,
        };
        let mut replay = capture(Vec::new());
        replay.convergence = Convergence::Stable;
        replay.rounds = 1;
        let split =
            parsed(&fixture, &replay).unwrap_or_else(|error| panic!("{}: {error}", case.id));
        let full = full_runner_result(&fixture.root, &fixture.request);
        assert!(
            !full.initial_diagnostics.is_empty(),
            "{} reports nothing",
            case.id
        );
        assert_eq!(
            split.initial_diagnostics, full.initial_diagnostics,
            "{}",
            case.id
        );
        assert_eq!(
            split.terminal_diagnostics, full.terminal_diagnostics,
            "{}",
            case.id
        );
    }
}

#[test]
fn dep_lists_stage_through_the_plan_and_name_the_parsed_spawn() {
    let (dir, root, request) = tool_request(&SORBET, "typecheck", "# typed: true\n");
    let dep = root.join("dep.rb");
    fs::write(&dep, "# typed: true\n").unwrap();
    let other = root.join("other.rb");
    fs::write(&other, "# typed: true\n").unwrap();
    let list = root.join("deps.txt");
    fs::write(
        &list,
        format!(
            "dx-sorbet/dep/b.rb\t{}\nlib/a.rb\t{}\ndx-sorbet/dep/a.rb\t{}\ndx-sorbet/dep/dup.rb\t{}\n",
            other.to_str().unwrap(),
            other.to_str().unwrap(),
            dep.to_str().unwrap(),
            dep.to_str().unwrap(),
        ),
    )
    .unwrap();
    edited(&request, |doc| {
        doc["tools"]["sorbet"]["dep_lists"] = json!([list.to_str().unwrap()]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let staged: Vec<(&str, &str)> = planned.stages[0]
        .tool_files
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    assert_eq!(
        staged,
        [
            ("dx-sorbet/dep/b.rb", other.to_str().unwrap()),
            ("dx-sorbet/dep/a.rb", dep.to_str().unwrap()),
        ]
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let args = tool_staged_args(&fixture, &SORBET);
    let tail: Vec<&str> = args
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(String::as_str)
        .collect();
    let scratch = Path::new(SCRATCH);
    let dep_a = scratch.join("dx-sorbet/dep/a.rb");
    let dep_b = scratch.join("dx-sorbet/dep/b.rb");
    assert_eq!(
        tail,
        [
            scratch.join("lib/a.rb").to_str().unwrap(),
            dep_a.to_str().unwrap(),
            dep_b.to_str().unwrap(),
        ]
    );
    let mut replay = capture(vec![run(args, 0, Vec::new())]);
    replay.convergence = Convergence::Stable;
    replay.rounds = 1;
    let result = parsed(&fixture, &replay).unwrap();
    assert!(result.initial_diagnostics.is_empty(), "{result:?}");
}

#[test]
fn every_tool_has_a_split_row() {
    let split: Vec<&str> = crate::real::split_tool_ids().collect();
    for &id in crate::real::REAL_TOOLS {
        assert!(split.contains(&id), "{id} has no split row");
    }
}

#[test]
fn no_two_modules_register_the_same_split_tool() {
    let mut seen = std::collections::BTreeSet::new();
    for id in crate::real::split_tool_ids() {
        assert!(
            seen.insert(id),
            "{id} has a split row in more than one module"
        );
    }
    assert!(!seen.is_empty(), "no split rows are registered");
}

fn with_tool_files(request: &Path, tool_id: &str, files: &[(&str, &Path)]) {
    edited(request, |doc| {
        doc["tools"][tool_id]["files"] = json!(
            files
                .iter()
                .map(|item| {
                    let rel = &item.0;
                    let exec = &item.1;
                    json!({"mirror_rel": rel, "exec": exec.to_str().unwrap()})
                })
                .collect::<Vec<_>>()
        );
    });
}

#[test]
fn taplo_pins_the_local_stand_in_for_a_remote_schema_in_plan_and_parse() {
    let (dir, root, request) = tool_request(
        &TAPLO,
        "typecheck",
        "#:schema https://example.com/s.json\na = 1\n",
    );
    let schemas = root.join("schemas.json");
    fs::write(
        &schemas,
        r#"{"schemas":[{"schema":"s.json","url":"https://example.com/s.json"}]}"#,
    )
    .unwrap();
    let schema = root.join("s.json");
    fs::write(&schema, "{}").unwrap();
    with_tool_files(
        &request,
        "taplo",
        &[
            ("dx-taplo-schemas/schemas.json", &schemas),
            ("dx-taplo-schemas/s.json", &schema),
        ],
    );
    let (plan_path, planned) = planned_from(&root, &request);
    let args = check_argv(&planned);
    let pinned = format!("file://{SCRATCH}/dx-taplo-schemas/s.json");
    assert!(args.contains(&pinned), "{args:?}");
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(
        tool_staged_args(&fixture, &TAPLO),
        0i32,
        Vec::new(),
    )]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new(),
        "parse sees the same stand-in, so the schema is not reported offline"
    );
}

#[test]
fn trivy_config_scans_a_chart_directory_in_plan_and_parse() {
    let chart = Tool {
        class: "helm",
        file: "charts/app/templates/pod.yaml",
        id: "trivy_config",
    };
    let (dir, root, request) = tool_request(&chart, "lint", "kind: Pod\n");
    let context = root.join("context.json");
    fs::write(&context, r#"{"chart_root":"charts/app"}"#).unwrap();
    with_tool_files(
        &request,
        "trivy_config",
        &[("dx-helm/context.json", &context)],
    );
    let (plan_path, planned) = planned_from(&root, &request);
    let checks = &planned.stages[0].checks;
    assert_eq!(checks.len(), 1, "one scan over the chart, not one per file");
    let argv = &checks[0].command.argv;
    let scanned = Path::new(SCRATCH).join("charts/app");
    assert_eq!(
        argv.last().map(String::as_str),
        scanned.to_str(),
        "{argv:?}"
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut ran = run(argv[1..].to_vec(), 0i32, Vec::new());
    ran.stdout = br#"{"Results":[{"Target":"templates/pod.yaml","Misconfigurations":[{"ID":"KSV001","Title":"privileged","Severity":"HIGH","CauseMetadata":{"StartLine":3}}]}]}"#.to_vec();
    let mut found = capture(vec![ran]);
    found.convergence = Convergence::Stable;
    found.rounds = 1;
    let result = parsed(&fixture, &found).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1, "{result:?}");
    assert_eq!(
        result.initial_diagnostics[0].path,
        "charts/app/templates/pod.yaml"
    );
}

#[test]
fn scalafix_fixer_reads_the_semanticdb_jars_the_plan_stages() {
    let scala = Tool {
        class: "scala",
        file: "a/A.scala",
        id: "scalafix",
    };
    let (_dir, root, request) = tool_request(&scala, "lint", "object A\n");
    let conf = root.join("scalafix.conf");
    fs::write(&conf, "rules = [ExplicitResultTypes]\n").unwrap();
    let jar = root.join("a.jar");
    fs::write(&jar, "").unwrap();
    with_tool_files(
        &request,
        "scalafix",
        &[("scalafix.conf", &conf), ("dx-scalafix/owned/a.jar", &jar)],
    );
    edited(&request, |doc| {
        doc["tools"]["scalafix"]["config"] = json!("scalafix.conf");
    });
    let (_plan_path, planned) = planned_from(&root, &request);
    let stage = &planned.stages[0];
    let check = check_argv(&planned).join(" ");
    let fix = stage.fix.as_ref().expect("scalafix plans a fixer");
    let fixer = fix.command.argv.join(" ");
    assert!(check.contains("dx-scalafix/owned/a.jar"), "{check}");
    assert!(fixer.contains("dx-scalafix/owned/a.jar"), "{fixer}");
    assert!(
        !fix.command.make_extracts.is_empty(),
        "the fixer extracts the semanticdb it reads"
    );
}

#[test]
fn trivy_config_scans_the_arm_templates_of_the_bicep_files_that_compile() {
    let bicep = Tool {
        class: "bicep",
        file: "infra/a.bicep",
        id: "trivy_config",
    };
    let files = [
        ("infra/a.bicep", "param a string\n"),
        ("infra/b.bicep", "param b\n"),
    ];
    let fixture = batched_fixture(&bicep, "lint", &files);
    edited(&fixture.request, |doc| {
        doc["tools"]["trivy_config"]["path_tools"] =
            json!([{"name": "bicep", "binary": "external/bicep/bicep", "args": []}]);
    });
    let plan_path = fixture.root.join("plan.json");
    plan(
        fixture.request.to_str().unwrap(),
        plan_path.to_str().unwrap(),
    )
    .unwrap();
    let planned = Plan::from_json(&fs::read(&plan_path).unwrap()).unwrap();
    let checks = &planned.stages[0].checks;
    assert_eq!(checks.len(), 3, "a build per file, then one scan");
    let arm = |index: usize| format!("{SCRATCH}/dx-bicep-arm/{index}.json");
    assert_eq!(checks[0].stdout_to.as_deref(), Some(arm(0).as_str()));
    assert_eq!(checks[1].stdout_to.as_deref(), Some(arm(1).as_str()));
    assert!(
        checks[2].optional && checks[2].stdout_to.is_none(),
        "{:?}",
        checks[2]
    );
    assert_eq!(
        checks[2].command.argv.last().map(String::as_str),
        Some(format!("{SCRATCH}/dx-bicep-arm").as_str())
    );
    let args = |at: usize| checks[at].command.argv[1..].to_vec();
    let mut built = run(args(0), 0i32, Vec::new());
    built.stdout = b"{}".to_vec();
    let broken = run(
        args(1),
        1i32,
        b"/b.bicep(1,1) : Error BCP018: Expected the \"=\" character.".to_vec(),
    );
    let mut scanned = run(args(2), 0i32, Vec::new());
    scanned.stdout = br#"{"Results":[{"Target":"0.json","Misconfigurations":[{"ID":"AVD-AZU-0001","Title":"open","Severity":"HIGH","CauseMetadata":{"StartLine":9}}]}]}"#.to_vec();
    let mut found = capture(vec![built, broken, scanned]);
    found.convergence = Convergence::Stable;
    found.rounds = 1;
    let result = parsed(&fixture, &found).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1, "{result:?}");
    assert_eq!(result.initial_diagnostics[0].path, "infra/a.bicep");
}

#[test]
fn fortitude_checks_free_form_files_and_spawns_nothing_for_fixed_form_ones() {
    let fortran = Tool {
        class: "fortran",
        file: "a.f90",
        id: "fortitude",
    };
    let mixed = batched_fixture(
        &fortran,
        "lint",
        &[
            ("a.f90", "program a\nend program a\n"),
            ("old.f", "      END\n"),
        ],
    );
    let mixed_plan = Plan::from_json(&fs::read(&mixed.plan).unwrap()).unwrap();
    let argv = check_argv(&mixed_plan);
    assert!(argv.contains(&format!("{SCRATCH}/a.f90")), "{argv:?}");
    assert!(!argv.iter().any(|arg| arg.ends_with("old.f")), "{argv:?}");
    let fixed_only = batched_fixture(&fortran, "lint", &[("old.f", "      END\n")]);
    let fixed_plan = Plan::from_json(&fs::read(&fixed_only.plan).unwrap()).unwrap();
    assert!(
        fixed_plan.stages[0].checks.is_empty(),
        "{:?}",
        fixed_plan.stages[0]
    );
    let mut none = capture(Vec::new());
    none.convergence = Convergence::Stable;
    none.rounds = 1;
    assert_eq!(
        parsed(&fixed_only, &none).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn cue_parse_sees_the_module_the_resolves_declare() {
    let (dir, root, request) = tool_request(&CUE, "typecheck", "package pkg\n");
    let module = root.join("module.cue");
    fs::write(&module, "module: \"example.test\"\n").unwrap();
    edited(&request, |doc| {
        doc["resolves"] =
            json!([{"workspace": "cue.mod/module.cue", "exec": module.to_str().unwrap()}]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let step = &planned.stages[0].checks[0].command;
    assert_eq!(
        step.argv.last().map(String::as_str),
        Some("./pkg:pkg"),
        "{:?}",
        step.argv
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(step.argv[1..].to_vec(), 0i32, Vec::new())]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
    fs::remove_file(&module).unwrap();
    let error = parsed(&fixture, &clean).unwrap_err();
    assert!(
        error.contains("cannot read resolve \"cue.mod/module.cue\""),
        "{error}"
    );
}

#[test]
fn qmllint_takes_the_import_roots_the_qmldir_resolves_declare() {
    let qml = Tool {
        class: "qml",
        file: "app/Main.qml",
        id: "qmllint",
    };
    let (dir, root, request) = tool_request(&qml, "lint", "import QtQuick\nItem {}\n");
    let qmldir = root.join("qmldir");
    fs::write(&qmldir, "module Thing\n").unwrap();
    edited(&request, |doc| {
        doc["resolves"] =
            json!([{"workspace": "qml/Thing/qmldir", "exec": qmldir.to_str().unwrap()}]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let step = &planned.stages[0].checks[0].command;
    let at = step.argv.iter().position(|arg| arg == "-I").unwrap();
    assert_eq!(
        step.argv[at + 1],
        format!("{SCRATCH}/qml"),
        "{:?}",
        step.argv
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let report = format!(
        r#"{{"files":[{{"filename":"{SCRATCH}/app/Main.qml","success":true,"warnings":[]}}],"revision":6}}"#
    );
    let mut checked = run(step.argv[1..].to_vec(), 0i32, Vec::new());
    checked.stdout = report.into_bytes();
    let mut clean = capture(vec![checked]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

fn pkl_lsp_request(companions: &[&str]) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let pkl = Tool {
        class: "pkl",
        file: "a/a.pkl",
        id: "pkl_lsp",
    };
    let (dir, root, request) = tool_request(&pkl, "lint", "retries = 3\n");
    let helpers: Vec<serde_json::Value> = companions
        .iter()
        .map(|name| json!({"name": name, "binary": format!("external/{name}/{name}")}))
        .collect();
    edited(&request, |doc| {
        doc["tools"]["pkl_lsp"]["path_tools"] = json!(helpers);
    });
    (dir, root, request)
}

#[test]
fn pkl_lsp_names_its_companions_and_makes_its_home_in_the_plan() {
    let (dir, root, request) = pkl_lsp_request(&["java", "pkl-lsp.jar", "pkl-lsp-natives.jar"]);
    let (plan_path, planned) = planned_from(&root, &request);
    let command = &planned.stages[0].checks[0].command;
    assert_eq!(command.path_tools, Vec::new(), "no PATH wrappers");
    assert_eq!(
        command.make_dirs,
        vec![format!("{SCRATCH}/.dx-pkl-lsp/home")]
    );
    let java = format!("{EXECROOT}/external/java/java");
    assert_eq!(command.argv[4], java);
    assert_eq!(command.resolve_args, vec![java]);
    assert_eq!(
        command.argv[5],
        format!("-Duser.home={SCRATCH}/.dx-pkl-lsp/home")
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(command.argv[1..].to_vec(), 0i32, Vec::new())]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn pkl_lsp_without_a_companion_has_no_plan() {
    let (_dir, root, request) = pkl_lsp_request(&["java", "pkl-lsp.jar"]);
    let err = plan(
        request.to_str().unwrap(),
        root.join("plan.json").to_str().unwrap(),
    )
    .unwrap_err();
    assert!(
        format!("{err:?}").contains("pkl_lsp needs the pkl-lsp-natives.jar companion"),
        "{err:?}"
    );
}

fn argv_pairs(argv: &[String], flag: &str) -> Vec<String> {
    argv.windows(2)
        .filter(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
        .collect()
}

#[test]
fn fsharplint_plans_the_compile_context_and_parses_a_clean_check() {
    let (dir, root, request) = tool_request(&FSHARPLINT, "lint", "module A\n");
    let context = root.join("context.json");
    fs::write(&context, FSHARPLINT_CONTEXT).unwrap();
    let lib = root.join("lib.dll");
    fs::write(&lib, [0u8, 159, 146, 150]).unwrap();
    with_tool_files(
        &request,
        "fsharplint",
        &[
            ("dx-fsharplint/context.json", &context),
            ("dx-fsharplint/ref/0-lib.dll", &lib),
        ],
    );
    let (plan_path, planned) = planned_from(&root, &request);
    let argv = check_argv(&planned);
    let staged = format!("{SCRATCH}/src/a.fs");
    let wanted = [
        ("--compile", staged.clone()),
        ("--ref", format!("{SCRATCH}/dx-fsharplint/ref/0-lib.dll")),
        ("--define", "DEBUG".to_owned()),
        ("--langversion", "8.0".to_owned()),
    ];
    for (flag, value) in wanted {
        assert_eq!(argv_pairs(&argv, flag), vec![value], "{argv:?}");
    }
    assert_eq!(argv.last(), Some(&staged));
    assert_eq!(
        planned.stages[0].tool_files.len(),
        2,
        "exec stages the context and the assembly"
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(argv[1..].to_vec(), 0i32, Vec::new())]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn fsharplint_refuses_a_target_without_a_compile_context() {
    let (_dir, root, request) = tool_request(&FSHARPLINT, "lint", "module A\n");
    let err = plan(
        request.to_str().unwrap(),
        root.join("plan.json").to_str().unwrap(),
    )
    .unwrap_err();
    assert!(format!("{err:?}").contains("compile context"), "{err:?}");
}

#[test]
fn buf_lints_the_import_copy_and_compares_against_the_base_image() {
    let (dir, root, request) = tool_request(&BUF, "lint", "syntax = \"proto3\";\n");
    let copy = root.join("vendor/a.proto");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::write(&copy, "syntax = \"proto3\";\n").unwrap();
    edited(&request, |doc| {
        doc["resolves"] = json!([{"workspace": "vendor/a.proto", "exec": copy.to_str().unwrap()}]);
        doc["tools"]["buf"]["env"] =
            json!([{"key": "DX_BUF_BREAKING_AGAINST", "value": "base/image.binpb"}]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let steps = &planned.stages[0].checks;
    assert_eq!(steps.len(), 2, "{steps:?}");
    let lint = &steps[0].command.argv;
    assert_eq!(
        argv_pairs(lint, "--path"),
        vec![format!("{SCRATCH}/vendor/a.proto")]
    );
    assert_eq!(lint[1], "lint");
    assert!(
        steps[0]
            .command
            .make_dirs
            .contains(&format!("{SCRATCH}/.dx-buf-out"))
    );
    let breaking = &steps[1].command.argv;
    assert_eq!(breaking[1], "breaking");
    assert_eq!(
        argv_pairs(breaking, "--against"),
        vec![
            Path::new(EXECROOT)
                .join("base/image.binpb")
                .to_str()
                .unwrap()
                .to_owned()
        ]
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![
        run(lint[1..].to_vec(), 0i32, Vec::new()),
        run(breaking[1..].to_vec(), 0i32, Vec::new()),
    ]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn buf_checks_each_file_of_a_format_stage_and_builds_an_image_for_a_typecheck() {
    let (_dir, root, request) = tool_request(&BUF, "format", "syntax = \"proto3\";\n");
    let (_plan_path, planned) = planned_from(&root, &request);
    let steps = &planned.stages[0].checks;
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].command.argv[1], "format");
    assert_eq!(
        argv_pairs(&steps[0].command.argv, "--path"),
        vec![format!("{SCRATCH}/api/a.proto")]
    );
    let (_typed_dir, typed_root, typed_request) =
        tool_request(&BUF, "typecheck", "syntax = \"proto3\";\n");
    let (_typed_plan, typed_planned) = planned_from(&typed_root, &typed_request);
    let build = &typed_planned.stages[0].checks[0].command.argv;
    assert_eq!(build[1], "build");
    assert!(
        build.contains(&format!("{SCRATCH}/.dx-buf-out/image.binpb")),
        "{build:?}"
    );
}

#[test]
fn buf_refuses_a_config_the_full_runner_refuses_before_any_spawn() {
    let (_dir, root, request) = tool_request(&BUF, "lint", "syntax = \"proto3\";\n");
    let bound = root.join("buf.yaml");
    fs::write(&bound, "version: v1\ndeps: &deps [a]\nuse: *deps\n").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["buf"];
        entry["config"] = json!("buf.yaml");
        entry["files"] = json!([{"mirror_rel": "buf.yaml", "exec": bound.to_str().unwrap()}]);
    });
    let output = root.join("plan.json");
    let error = plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap_err();
    assert!(error.to_string().contains("aliases"), "{error}");
    assert!(!output.exists());
}

#[test]
fn ty_searches_the_checked_directories_the_resolves_and_the_tool_paths() {
    let (dir, root, request) = tool_request(&TY, "typecheck", "x: int = 1\n");
    let helper = root.join("lib/b.py");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&helper, "y = 2\n").unwrap();
    let wheel = root.join("wheels/click.install");
    let site = wheel.join("lib/python3.12/site-packages");
    fs::create_dir_all(&site).unwrap();
    edited(&request, |doc| {
        doc["resolves"] = json!([{"workspace": "lib/b.py", "exec": helper.to_str().unwrap()}]);
        doc["tools"]["ty"]["search_paths"] = json!([wheel.to_str().unwrap(), "no/such.install"]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let step = &planned.stages[0].checks[0].command;
    let searched = argv_pairs(&step.argv, "--extra-search-path");
    let tool_paths = [
        Path::new(EXECROOT).join(&site).to_str().unwrap().to_owned(),
        Path::new(EXECROOT)
            .join("no/such.install")
            .to_str()
            .unwrap()
            .to_owned(),
    ];
    let mut wanted = vec![format!("{SCRATCH}/app"), format!("{SCRATCH}/lib")];
    wanted.extend(tool_paths);
    assert_eq!(searched, wanted, "{:?}", step.argv);
    assert_eq!(step.argv.last().unwrap(), &format!("{SCRATCH}/app/a.py"));
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let finding = "app/a.py:1:5: error[invalid-assignment] bad\n".to_owned();
    let mut checked = run(step.argv[1..].to_vec(), 1i32, Vec::new());
    checked.stdout = finding.into_bytes();
    let mut capture = capture(vec![checked]);
    capture.convergence = Convergence::Stable;
    capture.rounds = 1;
    let result = parsed(&fixture, &capture).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1);
}

#[test]
fn ty_checks_a_notebook_as_the_cell_script_exec_writes() {
    let notebook = Tool {
        class: "python",
        file: "app/n.ipynb",
        id: "ty",
    };
    let (dir, root, request) = tool_request(&notebook, "typecheck", TY_NOTEBOOK);
    let (plan_path, planned) = planned_from(&root, &request);
    let step = &planned.stages[0].checks[0].command;
    let script = format!("{SCRATCH}/app/n.ipynb.py");
    assert_eq!(step.argv.last().unwrap(), &script);
    assert_eq!(step.make_files.len(), 1);
    assert_eq!(step.make_files[0].0, script);
    assert!(
        step.make_files[0].1.contains("x = 1"),
        "{:?}",
        step.make_files
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut clean = capture(vec![run(step.argv[1..].to_vec(), 0i32, Vec::new())]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

#[test]
fn ty_refuses_a_notebook_the_full_runner_refuses() {
    let notebook = Tool {
        class: "python",
        file: "app/n.ipynb",
        id: "ty",
    };
    let (_dir, root, request) = tool_request(&notebook, "typecheck", "not json");
    let err = plan(
        request.to_str().unwrap(),
        root.join("plan.json").to_str().unwrap(),
    )
    .unwrap_err();
    assert!(format!("{err:?}").contains("app/n.ipynb"), "{err:?}");
}

#[test]
fn regal_refuses_a_config_the_full_runner_refuses_before_any_spawn() {
    let rego = Tool {
        class: "rego",
        file: "a.rego",
        id: "regal",
    };
    for (config, needle) in [
        (
            "capabilities:\n  from:\n    url: https://example.com/c.json\n",
            "capabilities.from.url",
        ),
        (
            "capabilities:\n  from:\n    file: ../escape.json\n",
            "capabilit",
        ),
    ] {
        let (_dir, root, request) = tool_request(&rego, "lint", "package a\n");
        let bound = root.join("bound.yaml");
        fs::write(&bound, config).unwrap();
        edited(&request, |doc| {
            let entry = &mut doc["tools"]["regal"];
            entry["config"] = json!("cfg/bound.yaml");
            entry["files"] =
                json!([{"mirror_rel": "cfg/bound.yaml", "exec": bound.to_str().unwrap()}]);
        });
        let output = root.join("plan.json");
        let error = plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap_err();
        assert!(error.to_string().contains(needle), "{config}: {error}");
        assert!(!output.exists());
    }
}

#[test]
fn pmd_plans_one_dir_flag_per_file_as_the_full_runner_passes_them() {
    let java = Tool {
        class: "java",
        file: "a/A.java",
        id: "pmd",
    };
    let (_dir, root, request) = tool_request(&java, "lint", "class A {}\n");
    let second = root.join("a/B.java");
    fs::write(&second, "class B {}\n").unwrap();
    let ruleset = root.join("ruleset.xml");
    fs::write(&ruleset, "<ruleset/>").unwrap();
    edited(&request, |doc| {
        doc["sources"]
            .as_array_mut()
            .unwrap()
            .push(json!({"workspace": "a/B.java", "exec": second.to_str().unwrap()}));
        doc["stages"][0]["sources"] = json!(["a/A.java", "a/B.java"]);
        let entry = &mut doc["tools"]["pmd"];
        entry["config"] = json!("cfg/ruleset.xml");
        entry["files"] =
            json!([{"mirror_rel": "cfg/ruleset.xml", "exec": ruleset.to_str().unwrap()}]);
    });
    let output = root.join("plan.json");
    plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap();
    let argv = check_argv(&Plan::from_json(&fs::read(&output).unwrap()).unwrap());
    let dirs: Vec<&str> = argv
        .windows(2)
        .filter(|pair| pair[0] == "--dir")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(dirs.len(), 2, "{argv:?}");
    assert!(dirs.iter().all(|dir| dir.contains("/a/")), "{argv:?}");
}

#[test]
fn a_failed_exec_keeps_its_message_and_leaves_no_scratch_or_temp_files() {
    let tool = Tool {
        class: "markdown",
        file: "docs/a.md",
        id: "lychee",
    };
    // The tool's binary does not exist, so the exec step fails after its scratch exists.
    let (_dir, root, request) = tool_request(&tool, "lint", "[b](b.md)\n");
    let output = root.join("out.pb");
    let error = run_request(
        request.to_str().unwrap(),
        output.to_str().unwrap(),
        Some("link-check"),
    )
    .expect_err("missing binary");
    let RunnerError::ExecFailed(detail) = error else {
        panic!("unexpected error: {error:?}")
    };
    assert!(!detail.is_empty() && !detail.contains("exited"), "{detail}");
    let scratch: Vec<_> = fs::read_dir(root.join("scratch")).unwrap().collect();
    assert!(scratch.is_empty(), "{scratch:?}");
    assert!(!root.join("out.pb.plan.json").exists());
    assert!(!root.join("out.pb.capture.json").exists());
}

/// A chart the helm plan checks, with fake `helm` and `kubeconform` scripts: the first prints the one rendered file, the second answers with `kubeconform`.
#[cfg(unix)]
fn helm_chart_request(kubeconform: &str) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let chart = Tool {
        class: "helm",
        file: "charts/app/Chart.yaml",
        id: "helm",
    };
    let (dir, root, request) = tool_request(&chart, "lint", "name: renamed\nversion: 0.1.0\n");
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    };
    let script = |rel: &str, body: &str| {
        let path = write(rel, &format!("#!/bin/sh\n{body}\n"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let helm = script(
        "bin/helm",
        r#"if [ "$1" = template ]; then
printf -- '---\n# Source: renamed/templates/deploy.yaml\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: "2"\n---\n# Source: renamed/charts/sub/templates/x.yaml\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: other\n'
fi"#,
    );
    let kube = script("bin/kubeconform", kubeconform);
    let context = write(
        "ctx/context.json",
        r#"{"schema_version":1,"chart_root":"charts/app","values":["charts/app/values.yaml"],"release":"rel","namespace":"ns"}"#,
    );
    let config = write(
        "ctx/schemas.kubeconform.json",
        r#"{"kubernetes_version":"1.31.0","skip_kinds":[],"core_dir":"schemas.kubeconform/core","crd_dir":"schemas.kubeconform/crd"}"#,
    );
    let schema = write("ctx/pod-v1.json", "{}");
    let deploy = write(
        "charts/app/templates/deploy.yaml",
        "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n",
    );
    let values = write("charts/app/values.yaml", "replicas: 2\n");
    edited(&request, |doc| {
        doc["stages"][0]["sources"] = json!([
            "charts/app/Chart.yaml",
            "charts/app/templates/deploy.yaml",
            "charts/app/values.yaml"
        ]);
        doc["sources"] = json!([
            {"workspace": "charts/app/Chart.yaml", "exec": root.join("charts/app/Chart.yaml").to_str().unwrap()},
            {"workspace": "charts/app/templates/deploy.yaml", "exec": deploy.to_str().unwrap()},
            {"workspace": "charts/app/values.yaml", "exec": values.to_str().unwrap()},
        ]);
        doc["tools"]["helm"] = json!({
            "binary": helm.to_str().unwrap(),
            "config": "charts/schemas.kubeconform.json",
            "env": [],
            "upstream": [],
            "path_tools": [{"name": "kubeconform", "binary": kube.to_str().unwrap()}],
            "files": [
                {"mirror_rel": "dx-helm/context.json", "exec": context.to_str().unwrap()},
                {"mirror_rel": "charts/schemas.kubeconform.json", "exec": config.to_str().unwrap()},
                {"mirror_rel": "charts/schemas.kubeconform/core/pod-v1.json", "exec": schema.to_str().unwrap()},
            ],
        });
    });
    (dir, root, request)
}

/// The diagnostics of one request through plan, exec and parse, and through the full runner.
#[cfg(unix)]
fn split_and_full(
    dir: dx_test_scratch::TempDir,
    root: PathBuf,
    request: PathBuf,
) -> (QualityResult, QualityResult, Plan) {
    let (plan_path, planned) = planned_from(&root, &request);
    let capture_path = root.join("capture.json");
    quality_exec::run_files(
        &plan_path,
        &capture_path,
        &env::current_dir().unwrap(),
        &root.join("scratch"),
    )
    .unwrap();
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let ran = Capture::from_json(&fs::read(&capture_path).unwrap()).unwrap();
    let split = parsed(&fixture, &ran).unwrap();
    let full = full_runner_result(&fixture.root, &fixture.request);
    (split, full, planned)
}

#[cfg(unix)]
fn helm_results(kubeconform: &str) -> (QualityResult, QualityResult, Plan) {
    let (dir, root, request) = helm_chart_request(kubeconform);
    split_and_full(dir, root, request)
}

#[cfg(unix)]
#[test]
fn helm_checks_the_rendered_documents_exec_splits_as_the_full_runner_does() {
    let invalid = r#"printf '{"resources":['
sep=
for arg in "$@"; do
case "$arg" in
*dx-kubeconform*) printf '%s{"filename":"%s","kind":"Deployment","name":"web","version":"apps/v1","status":"statusInvalid","msg":"jsonschema: does not validate","validationErrors":[{"path":"/spec/replicas","msg":"expected integer, but got string"}]}' "$sep" "$arg"; sep=,;;
esac
done
printf ']}'
exit 1"#;
    let (split, full, planned) = helm_results(invalid);
    let steps = &planned.stages[0].checks;
    assert_eq!(steps.len(), 3, "lint, template and the document check");
    assert!(steps[1].stdout_to.is_some(), "the template output is kept");
    assert!(
        steps[2].if_ok && steps[2].rendered.is_some(),
        "{:?}",
        steps[2]
    );
    assert!(
        !full.initial_diagnostics.is_empty(),
        "the full runner reports the invalid document"
    );
    assert_eq!(split.initial_diagnostics, full.initial_diagnostics);
    assert_eq!(split.terminal_diagnostics, full.terminal_diagnostics);
    let (clean_split, clean_full, _planned) = helm_results(r#"printf '{"resources":[]}'"#);
    assert_eq!(clean_full.initial_diagnostics, Vec::new());
    assert_eq!(clean_split.initial_diagnostics, Vec::new());
}

#[cfg(unix)]
fn fake_script(root: &Path, rel: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
fn assert_same_findings(split: &QualityResult, full: &QualityResult, id: &str) {
    assert!(
        !full.initial_diagnostics.is_empty(),
        "{id}: the full runner reports nothing"
    );
    assert_eq!(split.initial_diagnostics, full.initial_diagnostics, "{id}");
    assert_eq!(
        split.terminal_diagnostics, full.terminal_diagnostics,
        "{id}"
    );
}

#[cfg(unix)]
#[test]
fn opa_typecheck_reports_through_plan_and_parse_what_the_full_runner_reports() {
    let opa = Tool {
        class: "rego",
        file: "policy/a.rego",
        id: "opa",
    };
    let (dir, root, request) = tool_request(&opa, "typecheck", COMPILE_SOURCE);
    let binary = fake_script(
        &root,
        "bin/opa",
        r#"for arg; do last=$arg; done
printf '{"errors":[{"message":"undefined function data.lib.nope","code":"rego_type_error","location":{"file":"%s","row":3,"col":6}}]}' "$last" >&2
exit 1"#,
    );
    edited(&request, |doc| {
        doc["tools"]["opa"]["binary"] = json!(binary.to_str().unwrap());
    });
    let (split, full, planned) = split_and_full(dir, root, request);
    let argv = check_argv(&planned);
    assert_eq!(argv.get(1).map(String::as_str), Some("check"), "{argv:?}");
    assert_same_findings(&split, &full, "opa");
}

#[cfg(unix)]
#[test]
fn graphql_eslint_typecheck_plans_the_typecheck_flag_and_matches_the_full_runner() {
    let graphql = Tool {
        class: "graphql",
        file: "api/a.graphql",
        id: "graphql_eslint",
    };
    let (dir, root, request) = tool_request(&graphql, "typecheck", COMPILE_SOURCE);
    bind_config(&root, &request, "graphql_eslint");
    let binary = fake_script(
        &root,
        "bin/graphql_eslint",
        r#"[ "$1" = --typecheck ] || exit 3
for arg; do last=$arg; done
printf '[{"filePath":"%s","messages":[{"ruleId":"@graphql-eslint/fields-on-correct-type","severity":2,"message":"Cannot query field","line":1,"column":9}]}]' "$last"
exit 1"#,
    );
    edited(&request, |doc| {
        doc["tools"]["graphql_eslint"]["binary"] = json!(binary.to_str().unwrap());
    });
    let (split, full, planned) = split_and_full(dir, root, request);
    let argv = check_argv(&planned);
    assert!(argv.iter().any(|arg| arg == "--typecheck"), "{argv:?}");
    assert_same_findings(&split, &full, "graphql_eslint");
}

#[cfg(unix)]
#[test]
fn graphql_eslint_lint_does_not_plan_the_typecheck_flag() {
    let graphql = Tool {
        class: "graphql",
        file: "api/a.graphql",
        id: "graphql_eslint",
    };
    let (_dir, root, request) = tool_request(&graphql, "lint", "type Query { a: Int }\n");
    bind_config(&root, &request, "graphql_eslint");
    let (_plan_path, planned) = planned_from(&root, &request);
    let argv = check_argv(&planned);
    assert!(!argv.iter().any(|arg| arg == "--typecheck"), "{argv:?}");
}

#[cfg(unix)]
#[test]
fn terraform_typecheck_validates_each_module_and_matches_the_full_runner() {
    let terraform = Tool {
        class: "terraform",
        file: "mod/main.tf",
        id: "terraform",
    };
    let (dir, root, request) = tool_request(&terraform, "typecheck", COMPILE_SOURCE);
    let binary = fake_script(
        &root,
        "bin/terraform",
        r#"case "$*" in
*init*) exit 0;;
*validate*)
printf '{"format_version":"1.0","valid":false,"error_count":1,"warning_count":0,"diagnostics":[{"severity":"error","summary":"Unsupported argument","detail":"bad","range":{"filename":"main.tf","start":{"line":2,"column":3},"end":{"line":2,"column":8}}}]}'
exit 1;;
esac
exit 9"#,
    );
    let preflight = fake_script(&root, "bin/preflight", "exit 0");
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["terraform"];
        entry["binary"] = json!(binary.to_str().unwrap());
        entry["path_tools"] = json!([{
            "name": SUBCOMMAND,
            "binary": preflight.to_str().unwrap(),
        }]);
    });
    let (split, full, planned) = split_and_full(dir, root, request);
    let steps = &planned.stages[0].checks;
    assert_eq!(steps.len(), 3, "preflight, init and validate");
    assert_same_findings(&split, &full, "terraform");
}

#[cfg(unix)]
#[test]
fn dialyzer_analyses_the_staged_beams_and_matches_the_full_runner() {
    let dialyzer = Tool {
        class: "erlang",
        file: "src/a.erl",
        id: "dialyzer",
    };
    let (dir, root, request) = tool_request(&dialyzer, "typecheck", COMPILE_SOURCE);
    let binary = fake_script(
        &root,
        "bin/dialyzer",
        "printf 'src/a.erl:3:5: Function f/0 has no local return\\n'\nexit 2",
    );
    let beam = root.join("a.beam");
    fs::write(&beam, "").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["dialyzer"];
        entry["binary"] = json!(binary.to_str().unwrap());
        entry["files"] =
            json!([{"mirror_rel": "dx-dialyzer/owned/a.beam", "exec": beam.to_str().unwrap()}]);
    });
    let (split, full, planned) = split_and_full(dir, root, request);
    assert_eq!(planned.stages[0].checks.len(), 1);
    assert_same_findings(&split, &full, "dialyzer");
}

#[cfg(unix)]
#[test]
fn dialyzer_plans_the_beams_inside_an_owned_directory() {
    let dialyzer = Tool {
        class: "erlang",
        file: "src/a.erl",
        id: "dialyzer",
    };
    let (dir, root, request) = tool_request(&dialyzer, "typecheck", COMPILE_SOURCE);
    let binary = fake_script(
        &root,
        "bin/dialyzer",
        "printf 'src/a.erl:3:5: Function f/0 has no local return\\n'\nexit 2",
    );
    let ebin = root.join("ebin");
    fs::create_dir_all(&ebin).unwrap();
    fs::write(ebin.join("a.beam"), "").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["dialyzer"];
        entry["binary"] = json!(binary.to_str().unwrap());
        entry["files"] =
            json!([{"mirror_rel": "dx-dialyzer/owned/0/ebin", "exec": ebin.to_str().unwrap()}]);
    });
    let (split, full, planned) = split_and_full(dir, root, request);
    assert_eq!(planned.stages[0].checks.len(), 1);
    assert_same_findings(&split, &full, "dialyzer");
}

#[test]
fn only_tools_that_read_staged_names_have_directories_expanded() {
    let root = env::temp_dir().join(format!("split_named_files_{}", process::id()));
    let hie = root.join("hie");
    fs::create_dir_all(&hie).unwrap();
    fs::write(hie.join("a.hie"), "").unwrap();
    let tool = RequestTool {
        args: Vec::new(),
        binary: None,
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: vec![("weeder.hie/0".to_owned(), hie.display().to_string())],
        path_tools: Vec::new(),
        search_paths: Vec::new(),
        upstream: Vec::new(),
    };
    let sources = SourcePaths::of(&[]);
    let names = |tool_id: &str| -> Vec<String> {
        tool_paths(tool_id, &tool, &sources)
            .unwrap()
            .into_iter()
            .map(|pair| pair.0)
            .collect()
    };
    assert_eq!(names("weeder"), ["weeder.hie/0/a.hie"]);
    assert_eq!(names("scalafix"), ["weeder.hie/0"]);
    fs::remove_dir_all(&root).unwrap();
}
