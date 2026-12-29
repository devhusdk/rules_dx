use super::fixtures::{
    Fixture, Tool, batch_args, batched_fixture, batched_request, capture, edited,
    named_without_a_run, parse_plan_of, parsed, plan, plan_fixture, planned_from, run,
    scratch_path, tool_fixture, tool_request, tool_staged_args,
};
use super::plan_parse::bind_config;
use super::tools::{NOTEBOOK_OUTPUTS, TAPLO};
use quality_exec::schema::{Capture, Convergence, ParsePlan, Plan, Run, SCRATCH, SCRATCH_JSON};
use quality_result::proto::Severity;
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
fn a_parsed_tool_reads_its_runs_with_its_own_parser() {
    let named = |class, file, id| Tool { class, file, id };
    let cases = [
        (
            named("powershell", "a.ps1", "psscriptanalyzer"),
            "format",
            false,
        ),
        (
            named("powershell", "a.ps1", "psscriptanalyzer"),
            "lint",
            false,
        ),
        (named("cue", "a.cue", "cue"), "lint", false),
        (named("markdown", "a.md", "markdown_check"), "lint", false),
        (named("json", "a.json", "schema_check"), "typecheck", false),
        (named("ruby", "a.rb", "rubocop"), "format", false),
        (named("ruby", "a.rb", "rubocop"), "lint", false),
        (named("ruby", "a.rb", "sorbet"), "typecheck", false),
        (named("markdown", "a.md", "remark"), "lint", false),
        (named("c", "a.c", "clang_format"), "format", false),
        (named("python", "a.py", "pydoclint"), "lint", false),
        (named("perl", "a.pl", "perltidy"), "format", false),
        (named("latex", "a.tex", "chktex"), "lint", false),
        (named("zig", "a.zig", "zig_ast_check"), "lint", false),
        (named("html", "a.html", "djlint"), "format", false),
        (named("html", "a.html", "djlint"), "lint", false),
        (
            named("starlark", "BUILD.bazel", "buildifier"),
            "format",
            false,
        ),
        (
            named("starlark", "BUILD.bazel", "buildifier"),
            "lint",
            false,
        ),
        (named("toml", "a.toml", "taplo"), "format", false),
        (named("toml", "a.toml", "taplo"), "lint", false),
        (named("dart", "a.dart", "dart"), "format", false),
        (named("php", "a.php", "phpcs"), "lint", false),
        (named("php", "a.php", "phpstan"), "lint", false),
        (named("cmake", "CMakeLists.txt", "cmakelint"), "lint", true),
        (named("text", "a.txt", "keep_sorted"), "lint", true),
        (named("markdown", "a.md", "lychee"), "lint", true),
        (named("rego", "a.rego", "opa"), "format", true),
        (named("rust", "a.rs", "rustfmt"), "format", true),
        (named("python", "a.py", "ruff"), "format", false),
        (named("python", "a.py", "ruff"), "lint", false),
    ];
    for (tool, capability, bound) in cases {
        let (dir, root, request) = tool_request(&tool, capability, "x\n");
        if bound {
            bind_config(&root, &request, tool.id);
            edited(&request, |doc| {
                doc["tools"][tool.id]["edition"] = json!("2024");
            });
        }
        let (plan, planned) = planned_from(&root, &request);
        let stage = &planned.stages[0];
        let runs = (0..stage.checks.len())
            .map(|step| Run {
                batch: stage.files.clone(),
                code: Some(0),
                step: u64::try_from(step).unwrap(),
                ..Run::default()
            })
            .collect::<Vec<_>>();
        let mut clean = capture(runs);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let fixture = Fixture {
            _dir: dir,
            plan,
            request,
            root,
        };
        if let Err(error) = parsed(&fixture, &clean) {
            assert!(
                error.starts_with(&format!(
                    "pipeline failed: invalid tool output for {}: ",
                    tool.id
                )) && !error.contains("no parser named"),
                "{} {capability}: {error}",
                tool.id
            );
        }
    }
}

const NOTEBOOK: &str =
    "{\"cells\": [], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 5}\n";

#[test]
fn a_notebook_the_tool_cannot_read_fails_the_plan() {
    let ruff = Tool {
        class: "jupyter",
        file: "n.ipynb",
        id: "ruff",
    };
    for (tool, capability, text, refused) in [
        (&NOTEBOOK_OUTPUTS, "lint", "{ not json", true),
        (&ruff, "format", "{ not json", true),
        (&ruff, "lint", NOTEBOOK, false),
    ] {
        let (_dir, root, request) = tool_request(tool, capability, text);
        let output = root.join("plan.json");
        match plan(&request, output.to_str().unwrap()) {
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
fn a_notebook_in_another_language_is_left_to_notebook_outputs() {
    let r_kernel = NOTEBOOK.replace(
        "\"metadata\": {}",
        "\"metadata\": {\"kernelspec\": {\"language\": \"R\"}}",
    );
    let files = [("n.ipynb", NOTEBOOK), ("r.ipynb", r_kernel.as_str())];
    for (id, capability, want) in [
        ("notebook_outputs", "lint", vec!["n.ipynb", "r.ipynb"]),
        ("ruff", "format", vec!["n.ipynb"]),
        ("ruff", "lint", vec!["n.ipynb"]),
        ("ty", "typecheck", vec!["n.ipynb"]),
    ] {
        let tool = Tool {
            class: "jupyter",
            file: "n.ipynb",
            id,
        };
        let (_fixture, planned) = plan_fixture(batched_request(&tool, capability, &files));
        assert_eq!(planned.stages[0].files, want, "{id} {capability}");
        let alone = batched_fixture(&tool, capability, &files[1..]);
        let skipped = Plan::from_json(&fs::read(&alone.plan).unwrap()).unwrap();
        let checked = id == "notebook_outputs";
        assert_eq!(
            skipped.stages[0].checks.is_empty(),
            !checked,
            "{id} {capability}"
        );
        if !checked {
            assert_eq!(
                named_without_a_run(&alone),
                [(
                    "r.ipynb".to_owned(),
                    "not-a-python-notebook".to_owned(),
                    Severity::Info
                )],
                "{id} {capability}"
            );
        }
    }
}

#[test]
fn a_script_with_a_qml_directive_is_named_and_not_read_as_javascript() {
    let files = [
        ("a.mjs", "export const a = 1;\n"),
        ("shared.js", "// Shared.\n.pragma library\n"),
    ];
    for (id, capability) in [("biome", "format"), ("biome", "lint"), ("eslint", "lint")] {
        let tool = Tool {
            class: "javascript",
            file: "a.mjs",
            id,
        };
        let planned = |given: &[(&str, &str)]| {
            let (dir, root, request) = batched_request(&tool, capability, given);
            bind_config(&root, &request, id);
            plan_fixture((dir, root, request))
        };
        let (_fixture, both) = planned(&files);
        assert_eq!(both.stages[0].files, ["a.mjs"], "{id} {capability}");
        let (alone, _) = planned(&files[1..]);
        assert_eq!(
            named_without_a_run(&alone),
            [(
                "shared.js".to_owned(),
                "qml-script-directive".to_owned(),
                Severity::Info
            )],
            "{id} {capability}"
        );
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
            config: ("cfg/.cfnlintrc.yaml", ""),
            files: &[("b.yaml", "plain: 1\n")],
            flagged: &["b.yaml"],
            outputs: Vec::new(),
            tool: Tool {
                class: "cloudformation",
                file: "b.yaml",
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

#[test]
fn planning_refuses_a_bad_cfn_lint_config_when_no_template_reaches_the_tool() {
    let tool = Tool {
        class: "cloudformation",
        file: "b.yaml",
        id: "cfn_lint",
    };
    let (_dir, root, request) = tool_request(&tool, "lint", "plain: 1\n");
    let mirror = "cfg/.cfnlintrc.yaml";
    let bound = root.join("bound.cfg");
    fs::write(&bound, "bogus: 1\n").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"][tool.id];
        entry["config"] = json!(mirror);
        entry["files"] = json!([{"mirror_rel": mirror, "exec": bound.to_str().unwrap()}]);
    });
    let error = plan(&request, root.join("plan.json").to_str().unwrap()).unwrap_err();
    assert!(
        error.contains("cfn_lint config key `bogus` is not allowed"),
        "{error}"
    );
}

#[test]
fn a_schema_tool_reads_the_run_of_each_file_from_the_plan() {
    let files = [
        ("pkg/a.capnp", "@0x1;\nstruct A { b @0 :Nope; }\n"),
        ("pkg/b.capnp", "@0x2;\n"),
    ];
    let tool = Tool {
        class: "capnp",
        file: "pkg/a.capnp",
        id: "capnp",
    };
    for (capability, kept) in [
        ("lint", vec!["unused import", "Not defined: Nope"]),
        ("typecheck", vec!["Not defined: Nope"]),
    ] {
        let fixture = batched_fixture(&tool, capability, &files);
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        let checked: Vec<Option<Vec<String>>> = planned.stages[0]
            .checks
            .iter()
            .map(|step| step.files.clone())
            .collect();
        assert_eq!(
            checked,
            [
                Some(vec!["pkg/a.capnp".to_owned()]),
                Some(vec!["pkg/b.capnp".to_owned()])
            ],
            "{capability}"
        );
        let stderr = [
            b"pkg/a.capnp:2:18-22: error: Not defined: Nope\npkg/a.capnp:1:1: warning: unused import\n".as_slice(),
            b"",
        ];
        let runs = checked
            .into_iter()
            .zip(stderr)
            .enumerate()
            .map(|(step, (batch, stderr))| Run {
                batch: batch.unwrap(),
                code: Some(i32::from(!stderr.is_empty())),
                step: u64::try_from(step).unwrap(),
                stderr: stderr.to_vec(),
                ..Run::default()
            })
            .collect();
        let mut clean = capture(runs);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean).unwrap();
        let found: Vec<(&str, &str)> = result
            .initial_diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
            .collect();
        let wanted: Vec<(&str, &str)> = kept
            .into_iter()
            .map(|message| ("pkg/a.capnp", message))
            .collect();
        assert_eq!(found, wanted, "{capability}");
    }
}

#[test]
fn a_schema_under_an_import_root_is_compiled_at_the_path_others_import_it_by() {
    let tool = Tool {
        class: "capnp",
        file: "pkg/include/mp/a.capnp",
        id: "capnp",
    };
    let files = [
        ("pkg/include/mp/a.capnp", "@0x1;\n"),
        ("pkg/include/mp/b.capnp", "@0x2;\n"),
    ];
    let (_dir, root, request) = batched_request(&tool, "lint", &files);
    let staged = [("mp/a.capnp", "@0x1;\n"), ("mp/b.capnp", "@0x3;\n")].map(|(import, text)| {
        let exec = root.join("staged").join(import);
        fs::create_dir_all(exec.parent().unwrap()).unwrap();
        fs::write(&exec, text).unwrap();
        [import, exec.to_str().unwrap()].join("\t")
    });
    let listed = staged.join("\n");
    edited(&request, |doc| {
        doc["lists"] = json!({"list-0": listed});
        doc["resolve_lists"] = json!([{"extensions": [], "list": "list-0"}]);
    });
    let (_, planned) = planned_from(&root, &request);
    let compiled: Vec<&str> = planned.stages[0]
        .checks
        .iter()
        .filter_map(|step| step.command.argv.last().map(String::as_str))
        .collect();
    assert_eq!(compiled, ["mp/a.capnp", "pkg/include/mp/b.capnp"]);
}

#[test]
fn fortitude_reads_its_run_over_the_free_form_files_it_checked() {
    let files = [
        ("src/a.f90", "program a\nend program a\n"),
        ("src/b.f", "      program b\n      end\n"),
    ];
    let tool = Tool {
        class: "fortran",
        file: "src/a.f90",
        id: "fortitude",
    };
    let fixture = batched_fixture(&tool, "lint", &files);
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let checked: Vec<Option<Vec<String>>> = planned.stages[0]
        .checks
        .iter()
        .map(|step| step.files.clone())
        .collect();
    assert_eq!(checked, [Some(vec!["src/a.f90".to_owned()])]);
    let stdout = format!(
        r#"[{{"code":"C001","name":"implicit-typing","severity":"error","end_location":{{"column":1,"row":2}},"filename":{},"fix":null,"location":{{"column":1,"row":1}},"message":"program uses implicit typing","url":null}}]"#,
        json!(scratch_path(SCRATCH_JSON, "src/a.f90"))
    );
    let mut clean = capture(vec![Run {
        batch: vec!["src/a.f90".to_owned()],
        code: Some(1),
        stdout: stdout.into_bytes(),
        ..Run::default()
    }]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    let result = parsed(&fixture, &clean).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(found, [("src/a.f90", "program uses implicit typing")]);
}

#[test]
fn tflint_reads_the_run_of_each_directory_over_the_files_it_checked() {
    let tool = Tool {
        class: "terraform",
        file: "infra/a/main.tf",
        id: "tflint",
    };
    let (dir, root, request) = tool_request(&tool, "lint", "");
    bind_config(&root, &request, tool.id);
    let files = ["infra/a/main.tf", "infra/b/main.tf"];
    for rel in files {
        let source = root.join(rel);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "variable \"z\" {}\n").unwrap();
    }
    edited(&request, |doc| {
        doc["sources"] = json!(
            files
                .iter()
                .map(|rel| json!({"workspace": rel, "exec": root.join(rel).to_str().unwrap()}))
                .collect::<Vec<_>>()
        );
        doc["stages"][0]["sources"] = json!(files);
    });
    let (plan, planned) = planned_from(&root, &request);
    let checked: Vec<Option<Vec<String>>> = planned.stages[0]
        .checks
        .iter()
        .map(|step| step.files.clone())
        .collect();
    assert_eq!(
        checked,
        [
            Some(vec!["infra/a/main.tf".to_owned()]),
            Some(vec!["infra/b/main.tf".to_owned()])
        ]
    );
    let clean = br#"{"issues":[],"errors":[]}"#.to_vec();
    let dirty = br#"{"issues":[{"rule":{"name":"terraform_typed_variables","severity":"warning","link":"x"},"message":"`z` variable has no type","range":{"filename":"infra/b/main.tf","start":{"line":1,"column":1},"end":{"line":1,"column":13}},"callers":[],"fixable":false,"fixed":false}],"errors":[]}"#.to_vec();
    let mut capture = capture(vec![
        Run {
            batch: vec!["infra/a/main.tf".to_owned()],
            code: Some(0),
            stdout: clean,
            ..Run::default()
        },
        Run {
            batch: vec!["infra/b/main.tf".to_owned()],
            code: Some(2),
            step: 1,
            stdout: dirty,
            ..Run::default()
        },
    ]);
    capture.convergence = Convergence::Stable;
    capture.rounds = 1;
    let fixture = Fixture {
        _dir: dir,
        plan,
        request,
        root,
    };
    let result = parsed(&fixture, &capture).unwrap();
    let found: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.rule_id.as_str()))
        .collect();
    assert_eq!(found, [("infra/b/main.tf", "terraform_typed_variables")]);
}

#[test]
fn sqlfluff_reads_the_run_of_each_config_over_the_files_it_checked() {
    let tool = Tool {
        class: "sql",
        file: "a.sql",
        id: "sqlfluff",
    };
    let (dir, root, request) = tool_request(&tool, "lint", "");
    let files = ["a.sql", "db/b.sql"];
    for rel in files {
        let source = root.join(rel);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "SELECT a,b FROM t\n").unwrap();
    }
    let configs = [
        (".sqlfluff", "[sqlfluff]\nmax_line_length = 120\n"),
        ("db/.sqlfluff", "[sqlfluff]\nmax_line_length = 80\n"),
    ];
    for (rel, text) in configs {
        fs::write(root.join(rel), text).unwrap();
    }
    edited(&request, |doc| {
        let entries = |rels: &[&str], key: &str| {
            json!(
                rels.iter()
                    .map(|rel| json!({key: rel, "exec": root.join(rel).to_str().unwrap()}))
                    .collect::<Vec<_>>()
            )
        };
        doc["sources"] = entries(&files, "workspace");
        doc["stages"][0]["sources"] = json!(files);
        let entry = &mut doc["tools"][tool.id];
        entry["config"] = json!(configs[0].0);
        entry["files"] = entries(&configs.map(|config| config.0), "mirror_rel");
    });
    let (plan, planned) = planned_from(&root, &request);
    let runs: Vec<Run> = planned.stages[0]
        .checks
        .iter()
        .enumerate()
        .map(|(at, step)| {
            let batch = step.files.clone().unwrap();
            let report: Vec<serde_json::Value> = batch
                .iter()
                .map(|rel| {
                    json!({"filepath": scratch_path(SCRATCH_JSON, rel), "violations": [{
                        "start_line_no": 1,
                        "start_line_pos": 9,
                        "code": "LT01",
                        "description": "Expected single whitespace.",
                        "name": "layout.spacing",
                        "warning": false,
                    }]})
                })
                .collect();
            Run {
                batch,
                code: Some(1),
                step: u64::try_from(at).unwrap(),
                stdout: json!(report).to_string().into_bytes(),
                ..Run::default()
            }
        })
        .collect();
    let mut checked: Vec<Vec<String>> = runs.iter().map(|run| run.batch.clone()).collect();
    checked.sort();
    assert_eq!(checked, files.map(|rel| vec![rel.to_owned()]));
    let mut capture = capture(runs);
    capture.convergence = Convergence::Stable;
    capture.rounds = 1;
    let fixture = Fixture {
        _dir: dir,
        plan,
        request,
        root,
    };
    let mut found: Vec<String> = parsed(&fixture, &capture)
        .unwrap()
        .initial_diagnostics
        .into_iter()
        .map(|diagnostic| diagnostic.path)
        .collect();
    found.sort();
    assert_eq!(found, files);
}
