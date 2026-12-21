use super::fixtures::{
    Fixture, Tool, batch_args, batched_fixture, capture, edited, parse_plan_of, parsed, plan,
    planned_from, run, tool_fixture, tool_request, tool_staged_args,
};
use super::plan_parse::bind_config;
use super::tools::{NOTEBOOK_OUTPUTS, RUFF, TAPLO};
use quality_exec::schema::{Capture, Convergence, ParsePlan, Run, SCRATCH};
use serde_json::json;
use std::env;
use std::fs;

const XML_CHECK: Tool = Tool {
    class: "xml",
    file: "x/000.xml",
    id: "xml_check",
};

#[test]
fn xml_check_findings_from_every_exec_batch_land_on_their_files() {
    let (dir, root, request) = tool_request(&XML_CHECK, "lint", "");
    let rels: Vec<String> = (0..600).map(|at| format!("x/{at:03}.xml")).collect();
    let mut sources = Vec::new();
    for (at, rel) in rels.iter().enumerate() {
        let source = root.join(rel);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, if at % 2 == 0 { "<a/>\n" } else { "<a>\n" }).unwrap();
        sources.push(json!({"workspace": rel, "exec": source.to_str().unwrap()}));
    }
    let binary = dx_testing::env_file("DX_QUALITY_XML");
    edited(&request, |doc| {
        doc["stages"][0]["sources"] = json!(rels);
        doc["sources"] = json!(sources);
        doc["tools"]["xml_check"]["binary"] = json!(binary.to_str().unwrap());
    });
    let (plan_path, planned) = planned_from(&root, &request);
    assert!(planned.stages[0].check_budget.is_some());
    let parse_plan =
        ParsePlan::from_json(&fs::read(parse_plan_of(plan_path.to_str().unwrap())).unwrap())
            .unwrap();
    assert_eq!(parse_plan.stages[0].parsers, vec!["xml_check".to_owned()]);
    let capture_path = root.join("capture.json");
    quality_exec::run_files(
        &plan_path,
        &capture_path,
        &env::current_dir().unwrap(),
        &root.join("scratch"),
    )
    .unwrap();
    let ran = Capture::from_json(&fs::read(&capture_path).unwrap()).unwrap();
    assert!(
        ran.runs.len() >= 2,
        "exec splits the check: {}",
        ran.runs.len()
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let result = parsed(&fixture, &ran).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.rule_id.as_str()))
        .collect();
    let unclosed: Vec<(&str, &str)> = rels
        .iter()
        .skip(1)
        .step_by(2)
        .map(|rel| (rel.as_str(), "syntax"))
        .collect();
    assert_eq!(found, unclosed);
}

#[test]
fn a_parsed_tool_refuses_a_run_no_pass_reads() {
    let tool = Tool {
        class: "jsonnet",
        file: "a.jsonnet",
        id: "jsonnetfmt",
    };
    let fixture = tool_fixture(&tool, "format", "{}\n");
    let checked = Run {
        batch: vec![tool.file.to_owned()],
        ..run(tool_staged_args(&fixture, &tool), 0i32, Vec::new())
    };
    let rechecked = Run {
        recheck: true,
        ..checked.clone()
    };
    let mut clean = capture(vec![checked.clone()]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
    clean.runs.push(rechecked);
    assert_eq!(
        parsed(&fixture, &clean).unwrap_err(),
        format!(
            "pipeline failed: invalid tool output for //pkg:src: capture run {:?} was never parsed (shard core)",
            checked.args
        )
    );
}

#[test]
fn a_config_tool_reads_its_diff_from_plan_instructions() {
    let tool = Tool {
        class: "shell",
        file: "a.sh",
        id: "shfmt",
    };
    let fixture = tool_fixture(&tool, "format", "x\n");
    let diff = format!("--- {SCRATCH}/a.sh.orig\n+++ {SCRATCH}/a.sh\n@@ -1 +1 @@\n-x\n+y\n");
    let dirty = Run {
        batch: vec![tool.file.to_owned()],
        stdout: diff.into_bytes(),
        ..run(tool_staged_args(&fixture, &tool), 1i32, Vec::new())
    };
    let mut checked = capture(vec![dirty]);
    checked.convergence = Convergence::Stable;
    checked.rounds = 1;
    let result = parsed(&fixture, &checked).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.tool_id.as_str()))
        .collect();
    assert_eq!(found, [("a.sh", "shfmt")]);
}

#[test]
fn the_parse_plan_names_the_parser_each_capability_reads() {
    let parsers = |tool: &Tool, capability: &str| {
        let fixture = tool_fixture(tool, capability, "x\n");
        ParsePlan::from_json(&fs::read(parse_plan_of(fixture.plan.to_str().unwrap())).unwrap())
            .unwrap()
            .stages
            .remove(0)
            .parsers
    };
    let psscriptanalyzer = Tool {
        class: "powershell",
        file: "a.ps1",
        id: "psscriptanalyzer",
    };
    assert_eq!(
        parsers(&psscriptanalyzer, "format"),
        ["psscriptanalyzer_format"]
    );
    assert_eq!(parsers(&psscriptanalyzer, "lint"), ["psscriptanalyzer"]);
    let cue = Tool {
        class: "cue",
        file: "a.cue",
        id: "cue",
    };
    assert_eq!(parsers(&cue, "lint"), ["cue"]);
    assert_eq!(parsers(&cue, "typecheck"), Vec::<String>::new());
    let rubocop = Tool {
        class: "ruby",
        file: "a.rb",
        id: "rubocop",
    };
    assert_eq!(parsers(&rubocop, "format"), ["rubocop"]);
    assert_eq!(parsers(&rubocop, "lint"), ["rubocop"]);
    let sorbet = Tool {
        class: "ruby",
        file: "a.rb",
        id: "sorbet",
    };
    assert_eq!(parsers(&sorbet, "typecheck"), ["sorbet"]);
    let remark = Tool {
        class: "markdown",
        file: "a.md",
        id: "remark",
    };
    assert_eq!(parsers(&remark, "lint"), ["remark"]);
    let clang_format = Tool {
        class: "c",
        file: "a.c",
        id: "clang_format",
    };
    assert_eq!(parsers(&clang_format, "format"), ["clang_format"]);
    let pydoclint = Tool {
        class: "python",
        file: "a.py",
        id: "pydoclint",
    };
    assert_eq!(parsers(&pydoclint, "lint"), ["pydoclint"]);
    let perltidy = Tool {
        class: "perl",
        file: "a.pl",
        id: "perltidy",
    };
    assert_eq!(parsers(&perltidy, "format"), ["perltidy"]);
    let chktex = Tool {
        class: "latex",
        file: "a.tex",
        id: "chktex",
    };
    assert_eq!(parsers(&chktex, "lint"), ["chktex"]);
    let zig_ast_check = Tool {
        class: "zig",
        file: "a.zig",
        id: "zig_ast_check",
    };
    assert_eq!(parsers(&zig_ast_check, "lint"), ["zig_ast_check"]);
    let djlint = Tool {
        class: "html",
        file: "a.html",
        id: "djlint",
    };
    assert_eq!(parsers(&djlint, "format"), ["djlint_format"]);
    assert_eq!(parsers(&djlint, "lint"), ["djlint"]);
    let buildifier = Tool {
        class: "starlark",
        file: "BUILD.bazel",
        id: "buildifier",
    };
    assert_eq!(parsers(&buildifier, "format"), ["buildifier_format"]);
    assert_eq!(parsers(&buildifier, "lint"), ["buildifier"]);
    assert_eq!(parsers(&TAPLO, "format"), ["taplo_format"]);
    assert_eq!(parsers(&TAPLO, "lint"), ["taplo"]);
    assert_eq!(parsers(&TAPLO, "typecheck"), Vec::<String>::new());
    let dart = Tool {
        class: "dart",
        file: "a.dart",
        id: "dart",
    };
    assert_eq!(parsers(&dart, "format"), ["dart_format"]);
    assert_eq!(parsers(&dart, "lint"), ["dart_lint"]);
    assert_eq!(parsers(&dart, "typecheck"), ["dart_typecheck"]);
    for id in ["phpcs", "phpstan"] {
        let php = Tool {
            class: "php",
            file: "a.php",
            id,
        };
        assert_eq!(parsers(&php, "lint"), [id]);
    }
    for (class, file, id, capability) in [
        ("cmake", "CMakeLists.txt", "cmakelint", "lint"),
        ("text", "a.txt", "keep_sorted", "lint"),
        ("markdown", "a.md", "lychee", "lint"),
        ("rego", "a.rego", "opa", "format"),
        ("rust", "a.rs", "rustfmt", "format"),
    ] {
        let (_dir, root, request) = tool_request(&Tool { class, file, id }, capability, "x\n");
        bind_config(&root, &request, id);
        edited(&request, |doc| doc["tools"][id]["edition"] = json!("2024"));
        let (plan, _) = planned_from(&root, &request);
        let parse_plan =
            ParsePlan::from_json(&fs::read(parse_plan_of(plan.to_str().unwrap())).unwrap())
                .unwrap();
        assert_eq!(parse_plan.stages[0].parsers, [id], "{id}");
    }
    assert_eq!(parsers(&RUFF, "format"), ["ruff_format"]);
    assert_eq!(parsers(&RUFF, "lint"), ["ruff"]);
    let outputs = batched_fixture(&NOTEBOOK_OUTPUTS, "lint", &[("n.ipynb", NOTEBOOK)]);
    assert_eq!(
        ParsePlan::from_json(&fs::read(parse_plan_of(outputs.plan.to_str().unwrap())).unwrap())
            .unwrap()
            .stages
            .remove(0)
            .parsers,
        ["notebook_outputs"]
    );
}

const NOTEBOOK: &str =
    "{\"cells\": [], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 5}\n";

#[test]
fn a_notebook_the_tool_cannot_read_fails_the_plan() {
    let r_kernel = NOTEBOOK.replace(
        "\"metadata\": {}",
        "\"metadata\": {\"kernelspec\": {\"language\": \"R\"}}",
    );
    let ruff = Tool {
        class: "jupyter",
        file: "n.ipynb",
        id: "ruff",
    };
    for (tool, capability, text, refused) in [
        (&NOTEBOOK_OUTPUTS, "lint", "{ not json", true),
        (&NOTEBOOK_OUTPUTS, "lint", r_kernel.as_str(), false),
        (&ruff, "format", r_kernel.as_str(), true),
        (&ruff, "lint", r_kernel.as_str(), true),
        (&ruff, "lint", NOTEBOOK, false),
    ] {
        let (_dir, root, request) = tool_request(tool, capability, text);
        let output = root.join("plan.json");
        match plan(request.to_str().unwrap(), output.to_str().unwrap()) {
            Err(error) => {
                assert!(refused, "{} {capability}: {error}", tool.id);
                assert!(
                    error.starts_with(&format!(
                        "pipeline failed: tool execution failed for {}: n.ipynb: ",
                        tool.id
                    )),
                    "{error}"
                );
                assert!(!output.exists());
            }
            Ok(()) => assert!(!refused, "{} {capability} planned {text}", tool.id),
        }
    }
}

#[test]
fn dart_with_a_summary_analyzer_reads_the_report_file_it_writes() {
    let dart = Tool {
        class: "dart",
        file: "a.dart",
        id: "dart",
    };
    for (capability, parser) in [
        ("lint", "dart_summaries_lint"),
        ("typecheck", "dart_summaries_typecheck"),
    ] {
        let (_dir, root, request) = tool_request(&dart, capability, "void main() {}\n");
        edited(&request, |doc| {
            let entry = &mut doc["tools"]["dart"];
            entry["args"] = json!(["bin/analyzer"]);
            entry["search_paths"] = json!(["sums/sdk.sum"]);
        });
        let (plan_path, _) = planned_from(&root, &request);
        let parse_plan =
            ParsePlan::from_json(&fs::read(parse_plan_of(plan_path.to_str().unwrap())).unwrap())
                .unwrap();
        assert_eq!(parse_plan.stages[0].parsers, [parser], "{capability}");
    }
}

#[test]
fn a_taplo_batch_that_names_no_file_is_read_from_its_per_file_reruns() {
    let files = [("a.toml", "a = 1\n"), ("b/b.toml", "b=1\n")];
    let fixture = batched_fixture(&TAPLO, "format", &files);
    let parse_plan =
        ParsePlan::from_json(&fs::read(parse_plan_of(fixture.plan.to_str().unwrap())).unwrap())
            .unwrap();
    assert!(parse_plan.stages[0].per_file_on_failure);
    let checked = |rels: &[&str], code: i32, optional: bool| Run {
        batch: rels.iter().map(|&rel| rel.to_owned()).collect(),
        optional,
        ..run(batch_args(&fixture, rels), code, Vec::new())
    };
    let mut reran = capture(vec![
        checked(&["a.toml", "b/b.toml"], 1i32, false),
        checked(&["a.toml"], 0i32, true),
        checked(&["b/b.toml"], 1i32, true),
    ]);
    reran.convergence = Convergence::Stable;
    reran.rounds = 1;
    let result = parsed(&fixture, &reran).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(found, [("b/b.toml", "file is not formatted")]);
}

#[test]
fn prettier_findings_by_workspace_rel_land_on_the_checked_files() {
    let tool = Tool {
        class: "typescript",
        file: "web/a.ts",
        id: "prettier",
    };
    let fixture = tool_fixture(&tool, "format", "let a\n");
    let dirty = Run {
        batch: vec![tool.file.to_owned()],
        stderr: b"[warn] web/a.ts\n[warn] Code style issues found in the above file. Run Prettier with --write to fix.\n".to_vec(),
        ..run(tool_staged_args(&fixture, &tool), 1i32, Vec::new())
    };
    let mut checked = capture(vec![dirty]);
    checked.convergence = Convergence::Stable;
    checked.rounds = 1;
    let result = parsed(&fixture, &checked).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.tool_id.as_str()))
        .collect();
    assert_eq!(found, [("web/a.ts", "prettier")]);
}

#[test]
fn a_formatter_compares_its_output_with_the_input_text_the_plan_reads() {
    let tool = Tool {
        class: "qml",
        file: "a.qml",
        id: "qmlformat",
    };
    let fixture = tool_fixture(&tool, "format", "Item {}\n");
    let formatted = |stdout: &str| Run {
        batch: vec![tool.file.to_owned()],
        stdout: stdout.as_bytes().to_vec(),
        ..run(tool_staged_args(&fixture, &tool), 0i32, Vec::new())
    };
    let diagnosed = |stdout: &str| {
        let mut checked = capture(vec![formatted(stdout)]);
        checked.convergence = Convergence::Stable;
        parsed(&fixture, &checked)
            .unwrap()
            .initial_diagnostics
            .into_iter()
            .map(|diagnostic| (diagnostic.path, diagnostic.tool_id))
            .collect::<Vec<_>>()
    };
    assert_eq!(diagnosed("Item {}\n"), []);
    assert_eq!(
        diagnosed("Item {\n}\n"),
        [("a.qml".to_owned(), "qmlformat".to_owned())]
    );
}

#[test]
fn a_jvm_formatter_reads_its_listing_from_plan_instructions() {
    let tool = Tool {
        class: "java",
        file: "a.java",
        id: "google_java_format",
    };
    let fixture = tool_fixture(&tool, "format", "class A {}\n");
    let dirty = Run {
        batch: vec![tool.file.to_owned()],
        stdout: format!("{SCRATCH}/a.java\n").into_bytes(),
        ..run(tool_staged_args(&fixture, &tool), 1i32, Vec::new())
    };
    let mut checked = capture(vec![dirty]);
    checked.convergence = Convergence::Stable;
    checked.rounds = 1;
    let result = parsed(&fixture, &checked).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.tool_id.as_str()))
        .collect();
    assert_eq!(found, [("a.java", "google_java_format")]);
}

#[test]
fn a_scripting_tool_reads_its_report_from_plan_instructions() {
    let tool = Tool {
        class: "shell",
        file: "a.sh",
        id: "shellcheck",
    };
    let fixture = tool_fixture(&tool, "lint", "echo $x\n");
    let report =
        format!("{SCRATCH}/a.sh:1:6: warning: Double quote to prevent globbing. [SC2086]\n");
    let dirty = Run {
        batch: vec![tool.file.to_owned()],
        stdout: report.into_bytes(),
        ..run(tool_staged_args(&fixture, &tool), 1i32, Vec::new())
    };
    let mut checked = capture(vec![dirty]);
    checked.convergence = Convergence::Stable;
    checked.rounds = 1;
    let result = parsed(&fixture, &checked).unwrap();
    let found: Vec<(&str, &str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.path.as_str(),
                diagnostic.tool_id.as_str(),
                diagnostic.rule_id.as_str(),
            )
        })
        .collect();
    assert_eq!(found, [("a.sh", "shellcheck", "SC2086")]);
}

struct PreflightCase<'case> {
    capability: &'case str,
    config: (&'case str, &'case str),
    files: &'case [(&'case str, &'case str)],
    flagged: &'case [&'case str],
    outputs: Vec<&'case [u8]>,
    tool: Tool,
}

#[test]
fn preflight_tools_read_their_runs_and_preflight_from_the_plan() {
    let sarif =
        br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#;
    let bicep = || Tool {
        class: "bicep",
        file: "a.bicep",
        id: "bicep",
    };
    let bicepconfig = ("cfg/bicepconfig.json", "{}");
    let cases = [
        PreflightCase {
            capability: "lint",
            config: bicepconfig,
            files: &[("a.bicep", "param a string\n")],
            flagged: &[],
            outputs: vec![sarif],
            tool: bicep(),
        },
        PreflightCase {
            capability: "format",
            config: bicepconfig,
            files: &[("a.bicep", "param a string\n")],
            flagged: &[],
            outputs: vec![b"param a string\n", sarif],
            tool: bicep(),
        },
        PreflightCase {
            capability: "lint",
            config: ("cfg/.cfnlintrc.yaml", ""),
            files: &[
                (
                    "a.yaml",
                    "AWSTemplateFormatVersion: \"2010-09-09\"\nResources: {}\n",
                ),
                ("b.yaml", "plain: 1\n"),
            ],
            flagged: &["b.yaml"],
            outputs: vec![b"[]"],
            tool: Tool {
                class: "cloudformation",
                file: "a.yaml",
                id: "cfn_lint",
            },
        },
        PreflightCase {
            capability: "lint",
            config: (
                "cfg/bound.kubeconform.json",
                r#"{"kubernetes_version":"1.31.0","skip_kinds":[],"core_dir":"schemas.kubeconform/core","crd_dir":"schemas.kubeconform/crd"}"#,
            ),
            files: &[
                (
                    "a.yaml",
                    "apiVersion: v1\nkind: Pod\nmetadata:\n  name: a\n",
                ),
                ("b.yaml", "plain: 1\n"),
            ],
            flagged: &["b.yaml"],
            outputs: vec![b""],
            tool: Tool {
                class: "kubernetes",
                file: "a.yaml",
                id: "kubeconform",
            },
        },
    ];
    for case in cases {
        let PreflightCase {
            capability,
            config: (mirror, config),
            files,
            flagged,
            outputs,
            tool,
        } = case;
        let (dir, root, request) = tool_request(&tool, capability, "");
        let bound = root.join("bound.cfg");
        fs::write(&bound, config).unwrap();
        edited(&request, |doc| {
            let mut sources = Vec::new();
            for &(rel, text) in files {
                let source = root.join(rel);
                fs::write(&source, text).unwrap();
                sources.push(json!({"workspace": rel, "exec": source.to_str().unwrap()}));
            }
            doc["sources"] = json!(sources);
            doc["stages"][0]["sources"] =
                json!(files.iter().map(|pair| pair.0).collect::<Vec<_>>());
            let entry = &mut doc["tools"][tool.id];
            entry["config"] = json!(mirror);
            entry["files"] = json!([{"mirror_rel": mirror, "exec": bound.to_str().unwrap()}]);
        });
        let (plan, planned) = planned_from(&root, &request);
        let fixture = Fixture {
            _dir: dir,
            plan,
            request,
            root,
        };
        let parse_plan =
            ParsePlan::from_json(&fs::read(parse_plan_of(fixture.plan.to_str().unwrap())).unwrap())
                .unwrap();
        let checked = planned.stages[0].files.clone();
        let runs = parse_plan.stages[0]
            .parsers
            .iter()
            .zip(&outputs)
            .enumerate()
            .map(|(step, (_, stdout))| Run {
                batch: checked.clone(),
                code: Some(0),
                step: u64::try_from(step).unwrap(),
                stdout: stdout.to_vec(),
                ..Run::default()
            })
            .collect::<Vec<_>>();
        assert_eq!(runs.len(), outputs.len(), "{} {capability}", tool.id);
        let mut clean = capture(runs);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean)
            .unwrap_or_else(|error| panic!("{} {capability}: {error}", tool.id));
        let paths: Vec<&str> = result
            .initial_diagnostics
            .iter()
            .map(|diagnostic| diagnostic.path.as_str())
            .collect();
        assert_eq!(paths, flagged, "{} {capability}", tool.id);
    }
}
