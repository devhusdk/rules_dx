use super::fixtures::{
    Fixture, RequestDoc, Tool, batch_args, batched_fixture, batched_request, capture, check_argv,
    edited, fixture, parse, parse_plan_of, parsed, plan, plan_fixture, planned_from, request_flags,
    run, scratch_path, stage_tool_files, staged_run, tool_fixture, tool_request, tool_staged_args,
};
use super::tools::{MISSPELLING, RUFF, TYPOS};
use alloc::collections::BTreeMap;
use quality_exec::schema::{
    Capture, CleanReport, Convergence, FILE_DIRS, FILES, ParsePlan, ParseStage, Plan, Run,
    Runfiles, SCRATCH, SCRATCH_JSON, SCRATCH_URL,
};
use serde_json::json;
use std::fs;
use std::path::Path;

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
    assert_eq!(
        check_argv(&planned),
        [
            "external/taplo/taplo",
            "format",
            "--colors=never",
            "--no-auto-config",
            "--check",
            FILES
        ]
    );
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
        staged_run(&fixture, 1i32, stderr.into_bytes()),
        Run {
            recheck: true,
            ..staged_run(&fixture, 0i32, Vec::new())
        },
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
fn plan_writes_the_stages_and_inputs_parse_reads() {
    let fixture = fixture("lint", "a = 1\n");
    let parse_plan_path = parse_plan_of(fixture.plan.to_str().unwrap());
    let written = ParsePlan::from_json(&fs::read(&parse_plan_path).unwrap()).unwrap();
    assert_eq!(
        written,
        ParsePlan {
            capability: "lint".to_owned(),
            producer: "//pkg:src".to_owned(),
            sources: Plan::from_json(&fs::read(&fixture.plan).unwrap())
                .unwrap()
                .sources,
            stages: vec![ParseStage {
                classes: vec!["toml".to_owned()],
                config: None,
                files: vec!["a.toml".to_owned()],
                parsers: vec!["taplo".to_owned()],
                per_file_on_failure: false,
                subject: None,
                tool: "taplo".to_owned(),
                upstream: None,
            }],
            ..ParsePlan::default()
        }
    );
    let mut clean = capture(vec![staged_run(&fixture, 0i32, Vec::new())]);
    clean.convergence = Convergence::Stable;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
    fs::remove_file(&parse_plan_path).unwrap();
    let error = parsed(&fixture, &clean).unwrap_err();
    assert!(
        error.starts_with(&format!("cannot read request {parse_plan_path:?}")),
        "{error}"
    );
}

#[test]
fn parse_writes_the_same_result_whatever_the_scratch_root() {
    let fixture = fixture("lint", "a=1\n");
    let stderr = format!(
        "error: cannot resolve {SCRATCH}/a.toml and {SCRATCH}\n  \u{250c}\u{2500} {SCRATCH}/a.toml:1:1\n"
    );
    let mut capture = capture(vec![staged_run(&fixture, 1i32, stderr.into_bytes())]);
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
    let mut capture = capture(vec![staged_run(&fixture, 1i32, stderr.into_bytes())]);
    capture.convergence = Convergence::Stable;
    let result = parsed(&fixture, &capture).unwrap();
    assert_eq!(
        result.initial_diagnostics[0].message,
        format!("a.toml clashes with {foreign}/a.toml")
    );
}

pub(super) fn bind_config(root: &Path, request: &RequestDoc, tool_id: &str) {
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
fn each_stage_of_a_tool_plans_with_its_own_config() {
    let tool = Tool {
        class: "lua",
        file: "a.lua",
        id: "stylua",
    };
    let request = batched_request(&tool, "format", &[("a.lua", "x\n"), ("sub/b.lua", "x\n")]);
    let configs = ["stylua.toml", "sub/stylua.toml"];
    stage_tool_files(
        &request.1,
        &request.2,
        tool.id,
        &configs.map(|rel| (rel, "")),
    );
    edited(&request.2, |doc| {
        doc["tools"][tool.id]["config"] = json!(configs[0]);
        doc["stages"] = json!([
            {"tool": tool.id, "classes": [tool.class], "sources": ["a.lua"]},
            {"tool": tool.id, "classes": [tool.class], "sources": ["sub/b.lua"], "config": configs[1]},
        ]);
    });
    let (_fixture, planned) = plan_fixture(request);
    let named: Vec<Vec<&str>> = planned
        .stages
        .iter()
        .map(|stage| {
            let argv = &stage.checks[0].command.argv;
            configs
                .into_iter()
                .filter(|config| argv.contains(&scratch_path(SCRATCH, config)))
                .collect()
        })
        .collect();
    assert_eq!(named, [[configs[0]], [configs[1]]]);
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
        let error = plan(&request, output.to_str().unwrap()).unwrap_err();
        let unbound = format!("invariant: {id} reached the runner with no bound config");
        assert!(error.contains(&unbound), "{error}");
        assert!(!output.exists(), "{id}");
        assert!(
            !Path::new(&parse_plan_of(output.to_str().unwrap())).exists(),
            "{id}"
        );
    }
}

#[test]
fn each_file_tools_spawn_once_per_file() {
    for (class, file, id, capability) in [
        ("asciidoc", "a.adoc", "asciidoctor", "lint"),
        ("latex", "a.tex", "chktex", "lint"),
        ("haskell", "A.hs", "ormolu", "format"),
    ] {
        let tool = Tool { class, file, id };
        let fixture = batched_fixture(&tool, capability, &[(file, "x\n"), ("b/B.hs", "y\n")]);
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        assert_eq!(planned.stages[0].check_budget, Some(0), "{id}");
        let runs: Vec<Run> = [file, "b/B.hs"]
            .iter()
            .map(|rel| Run {
                batch: vec![(*rel).to_owned()],
                ..run(batch_args(&fixture, &[rel]), 0i32, Vec::new())
            })
            .collect();
        let mut clean = capture(runs);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean).unwrap();
        assert_eq!(result.initial_diagnostics, Vec::new(), "{id}");
    }
}

#[test]
fn parse_rejects_an_unparsed_run() {
    let fixture = fixture("lint", "a = 1\n");
    let clean = staged_run(&fixture, 0i32, Vec::new());
    let stray = Run {
        stage: 1,
        ..clean.clone()
    };
    let capture = capture(vec![clean, stray]);
    let error = parsed(&fixture, &capture).unwrap_err();
    let file = scratch_path(SCRATCH, "a.toml");
    assert_eq!(
        error,
        format!(
            r#"pipeline failed: invalid tool output for //pkg:src: capture run ["lint", "--colors=never", "--no-auto-config", "--schema", "{SCRATCH_URL}/dx-taplo-lint/schema.json", {file:?}] was never parsed (shard core)"#
        )
    );
}

#[test]
fn parse_rejects_a_run_captured_twice() {
    let fixture = fixture("lint", "a = 1\n");
    let clean = staged_run(&fixture, 0i32, Vec::new());
    let capture = capture(vec![clean.clone(), clean]);
    let error = parsed(&fixture, &capture).unwrap_err();
    let file = scratch_path(SCRATCH, "a.toml");
    assert_eq!(
        error,
        format!(
            r#"pipeline failed: tool execution failed for taplo: capture run ["lint", "--colors=never", "--no-auto-config", "--schema", "{SCRATCH_URL}/dx-taplo-lint/schema.json", {file:?}] repeats a check of step 0 (shard core)"#
        )
    );
}

#[test]
fn plan_refuses_a_typecheck_shard() {
    let (_dir, root, request) = tool_request(&RUFF, "typecheck", "a = 1\n");
    let output = root.join("plan.json");
    let error = plan(&request, output.to_str().unwrap()).unwrap_err();
    assert_eq!(
        error,
        "pipeline failed: tool execution failed for ruff: ruff has no split plan"
    );
    assert!(!output.exists());
}

#[test]
fn split_flags_name_what_is_missing() {
    let flags = |args: &[&str]| args.iter().map(|&arg| arg.to_owned()).collect::<Vec<_>>();
    assert_eq!(
        crate::split::plan_args(&flags(&["--output"])),
        Err("--output needs a value".to_owned())
    );
    assert_eq!(
        crate::split::plan_args(&flags(&["--json={}"])),
        Err("--json={} comes before --output".to_owned())
    );
    assert_eq!(
        crate::split::plan_args(&flags(&["--output", "o", "--line=a"])),
        Err("--line=a comes before --list".to_owned())
    );
    assert_eq!(
        crate::split::plan_args(&flags(&["--output", "o", "--list=l", "--list=l"])),
        Err("list l given twice".to_owned())
    );
    assert_eq!(
        crate::split::plan_args(&flags(&["--output", "o", "--bogus"])),
        Err("unknown argument --bogus".to_owned())
    );
    assert_eq!(
        crate::split::plan_args(&flags(&["--bogus"])),
        Err("unknown argument --bogus".to_owned())
    );
    let unlisted = crate::split::plan_args(&flags(&[
        "--output",
        "o",
        r#"--json={"schema_version":1,"producer":"//p:p","capability":"lint","stages":[{"tool":"taplo","classes":["toml"],"sources":["a"]}],"sources":[{"workspace":"a","exec":"a"}],"tools":{"taplo":{"binary":"t","files":[],"env":[],"upstream":[],"file_lists":["list-0"]}}}"#,
    ]))
    .expect_err("a list the param file does not carry");
    assert_eq!(
        unlisted,
        r#"invalid request: tool file list "list-0" is not among the request's lists"#
    );
}

#[test]
fn a_result_after_the_last_planned_round_is_valid() {
    for capability in ["format", "lint"] {
        let fixture = fixture(capability, "a = 1\n");
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        let last = Capture {
            convergence: Convergence::IterationLimit,
            rounds: planned.max_rounds,
            ..capture(vec![staged_run(&fixture, 0i32, Vec::new())])
        };
        let result = parsed(&fixture, &last).unwrap();
        assert_eq!(result.completed_rounds, planned.max_rounds, "{capability}");
    }
}

#[test]
fn parse_rejects_malformed_flags() {
    for (argv, wanted) in [
        (vec!["--bogus"], "unknown argument --bogus"),
        (
            vec!["--output", "o", "--request", "r.json"],
            "unknown argument --request",
        ),
        (vec!["--capture", "c"], "--capture comes before --output"),
        (vec!["--output"], "--output needs a value"),
        (
            vec!["--output", "o", "--capture", "c", "--capture", "d"],
            "--capture given twice",
        ),
        (vec!["--output", "o"], "missing --capture"),
        (
            vec!["--output", "o", "--capture", "c"],
            "missing --parse-plan",
        ),
    ] {
        let args: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        assert_eq!(
            quality_parse::action::parse_args(&args),
            Err(wanted.to_owned()),
            "{argv:?}"
        );
    }
}

#[test]
fn grouped_flags_plan_and_parse_each_shard_as_alone() {
    let shards = [fixture("format", "a=1\n"), fixture("lint", "a = 1\n")];
    let path = |file: &Path| file.to_str().unwrap().to_owned();
    let mut plan_flags = Vec::new();
    let mut parse_flags = Vec::new();
    for shard in &shards {
        let capture_path = shard.root.join("capture.json");
        fs::write(
            &capture_path,
            capture(vec![staged_run(shard, 0i32, Vec::new())]).to_json(),
        )
        .unwrap();
        let grouped_plan = path(&shard.root.join("grouped-plan.json"));
        let grouped_parse_plan = path(&shard.root.join("grouped-parse-plan.json"));
        let grouped = path(&shard.root.join("grouped.pb"));
        plan_flags.extend(["--output".to_owned(), grouped_plan]);
        plan_flags.extend(["--parse-plan".to_owned(), grouped_parse_plan.clone()]);
        plan_flags.extend(request_flags(&shard.request));
        parse_flags.extend(["--output".to_owned(), grouped]);
        parse_flags.extend(["--capture".to_owned(), path(&capture_path)]);
        parse_flags.extend(["--parse-plan".to_owned(), grouped_parse_plan]);
        parse_flags.extend(["--shard".to_owned(), "core".to_owned()]);
        parse(
            &parse_plan_of(&path(&shard.plan)),
            &path(&capture_path),
            &path(&shard.root.join("alone.pb")),
            Some("core"),
        )
        .unwrap();
    }
    crate::split::plan_args(&plan_flags).unwrap();
    quality_parse::action::parse_args(&parse_flags).unwrap();
    for shard in &shards {
        assert_eq!(
            fs::read(shard.root.join("grouped-plan.json")).unwrap(),
            fs::read(&shard.plan).unwrap()
        );
        assert_eq!(
            fs::read(shard.root.join("grouped-parse-plan.json")).unwrap(),
            fs::read(parse_plan_of(&path(&shard.plan))).unwrap()
        );
        assert_eq!(
            fs::read(shard.root.join("grouped.pb")).unwrap(),
            fs::read(shard.root.join("alone.pb")).unwrap()
        );
    }
}

#[test]
fn batched_tools_plan_a_check_budget() {
    let budget = u64::try_from(quality_commands::commands::ARGV_BATCH_BUDGET).unwrap();
    let mut argvs = Vec::new();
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
        argvs.push(check_argv(&planned));
    }
    let buildifier = [
        "external/buildifier/buildifier",
        "--mode=check",
        "--format=json",
        "--lint=warn",
        "--config=off",
        FILES,
    ];
    assert_eq!(
        argvs,
        [
            buildifier.as_slice(),
            buildifier.as_slice(),
            &["external/keep_sorted/keep_sorted", "--mode", "lint", FILES],
            &[
                "external/typos/typos",
                "--isolated",
                "--force-exclude",
                "--format",
                "json",
                "--",
                FILES
            ],
        ]
    );
    let single = fixture("format", "a = 1\n");
    let planned = Plan::from_json(&fs::read(&single.plan).unwrap()).unwrap();
    assert_eq!(planned.stages[0].check_budget, None);
}

#[test]
fn parse_reads_the_batches_exec_ran() {
    let fixture = batched_fixture(
        &TYPOS,
        "lint",
        &[("a.txt", "the\n"), ("b.txt", &format!("{MISSPELLING}\n"))],
    );
    let typo = json!({
        "type": "typo",
        "path": scratch_path(SCRATCH_JSON, "b.txt"),
        "line_num": 1i32,
        "byte_offset": 0i32,
        "typo": MISSPELLING,
        "corrections": ["the"],
    });
    let ran = |rels: &[&str], code: i32| Run {
        batch: rels.iter().map(|&rel| rel.to_owned()).collect(),
        ..run(batch_args(&fixture, rels), code, Vec::new())
    };
    let mut second = ran(&["b.txt"], 2i32);
    second.stdout = format!("{typo}\n").into_bytes();
    let mut split = capture(vec![ran(&["a.txt"], 0i32), second]);
    split.convergence = Convergence::Stable;
    split.rounds = 1;
    let result = parsed(&fixture, &split).unwrap();
    let paths: Vec<&str> = result
        .initial_diagnostics
        .iter()
        .map(|found| found.path.as_str())
        .collect();
    assert_eq!(paths, vec!["b.txt"]);
    let mut whole = capture(vec![ran(&["a.txt", "b.txt"], 0i32)]);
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
    let mut stray = capture(vec![Run {
        batch: vec!["c.txt".to_owned()],
        ..run(batch_args(&fixture, &["c.txt"]), 0i32, Vec::new())
    }]);
    stray.convergence = Convergence::Stable;
    stray.rounds = 1;
    let error = parsed(&fixture, &stray).unwrap_err();
    let file = scratch_path(SCRATCH, "c.txt");
    assert_eq!(
        error,
        format!(
            r#"pipeline failed: tool execution failed for typos: capture run ["--isolated", "--force-exclude", "--format", "json", "--", {file:?}] checks c.txt, which is not a file of the stage (shard core)"#
        )
    );
}

#[test]
fn ruff_plans_first_party_roots_per_spawn_and_parses_a_clean_check() {
    let mut argvs = Vec::new();
    for capability in ["format", "lint"] {
        let fixture = batched_fixture(
            &RUFF,
            capability,
            &[("a/x.py", "x = 1\n"), ("b/y.py", "y = 1\n")],
        );
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        let stage = &planned.stages[0];
        let fix = stage.fix.as_ref().unwrap();
        argvs.push([check_argv(&planned), fix.command.argv.clone()]);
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
    let roots = format!("src = [{FILE_DIRS}]");
    let ruff = |verb: &str, flags: &[&str]| {
        let head = [
            "external/ruff/ruff",
            verb,
            "--isolated",
            "--config",
            roots.as_str(),
        ];
        [
            head.as_slice(),
            &["--no-cache", "--no-respect-gitignore"],
            flags,
            &[FILES],
        ]
        .concat()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        argvs,
        [
            [
                ruff("format", &["--check", "--output-format", "json"]),
                ruff("format", &[])
            ],
            [
                ruff(
                    "check",
                    &["--ignore", "EXE001,EXE002", "--output-format", "json"]
                ),
                ruff("check", &["--ignore", "EXE001,EXE002", "--fix"])
            ],
        ]
    );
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
    let fix = stage.fix.as_ref().unwrap();
    let staged_config = scratch_path(SCRATCH, "rustfmt.toml");
    let base = [
        "external/rustfmt/rustfmt",
        "--edition",
        "2024",
        "--color=never",
        "--config",
        "skip_children=true",
        "--config-path",
        staged_config.as_str(),
    ];
    assert_eq!(
        [check_argv(&planned), fix.command.argv.clone()],
        [
            [base.as_slice(), &["--check", FILES]].concat(),
            [base.as_slice(), &[FILES]].concat()
        ]
    );
    assert_eq!(fix.accept, vec![0i32]);
    assert!(!fix.cell_sources);
    assert_eq!(fix.clean_report, CleanReport::Blank);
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
    assert_eq!(
        plan(&request, output.to_str().unwrap()),
        Err("pipeline failed: tool execution failed for rustfmt: invariant: rustfmt reached the runner with no bound config; the shipped config should be bound (dx bug)".to_owned())
    );
    assert!(!output.exists());
}
