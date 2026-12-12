use super::config_tools::argv_pairs;
use super::fixtures::{
    Fixture, Tool, capture, check_argv, edited, parsed, planned_from, run, scratch_path,
    tool_request,
};
use super::tools::{BUF, TY, TY_NOTEBOOK};
use crate::entry::RunnerError;
use crate::split::{plan, run_request};
use quality_exec::schema::{Convergence, EXECROOT, Plan, SCRATCH};
use serde_json::json;
use std::fs;
use std::path::Path;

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
        vec![scratch_path(SCRATCH, "vendor/a.proto")]
    );
    assert_eq!(lint[1], "lint");
    assert!(
        steps[0]
            .command
            .make_dirs
            .contains(&scratch_path(SCRATCH, ".dx-buf-out"))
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
        vec![scratch_path(SCRATCH, "api/a.proto")]
    );
    let (_typed_dir, typed_root, typed_request) =
        tool_request(&BUF, "typecheck", "syntax = \"proto3\";\n");
    let (_typed_plan, typed_planned) = planned_from(&typed_root, &typed_request);
    let build = &typed_planned.stages[0].checks[0].command.argv;
    assert_eq!(build[1], "build");
    assert!(
        build.contains(&scratch_path(SCRATCH, ".dx-buf-out/image.binpb")),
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
fn ty_searches_the_resolves_in_the_order_the_parse_stages_them() {
    let (_dir, root, request) = tool_request(&TY, "typecheck", "x: int = 1\n");
    let late = root.join("v1/b.py");
    let early = root.join("_virtual/b.py");
    for helper in [&late, &early] {
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::write(helper, "y = 2\n").unwrap();
    }
    edited(&request, |doc| {
        doc["resolves"] = json!([
            {"workspace": "v1/b.py", "exec": late.to_str().unwrap()},
            {"workspace": "_virtual/b.py", "exec": early.to_str().unwrap()},
        ]);
    });
    let (_plan_path, planned) = planned_from(&root, &request);
    let searched = argv_pairs(
        &planned.stages[0].checks[0].command.argv,
        "--extra-search-path",
    );
    assert_eq!(
        searched,
        [
            scratch_path(SCRATCH, "app"),
            scratch_path(SCRATCH, "_virtual"),
            scratch_path(SCRATCH, "v1"),
        ]
    );
}

#[test]
fn ty_searches_the_checked_directories_the_resolves_and_the_tool_paths() {
    let (dir, root, request) = tool_request(&TY, "typecheck", "x: int = 1\n");
    let helper = root.join("lib/b.py");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&helper, "y = 2\n").unwrap();
    let wheel = root.join("wheels/click.install");
    let site = wheel.join("lib").join("python3.12").join("site-packages");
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
    let mut wanted = vec![scratch_path(SCRATCH, "app"), scratch_path(SCRATCH, "lib")];
    wanted.extend(tool_paths);
    assert_eq!(searched, wanted, "{:?}", step.argv);
    assert_eq!(
        step.argv.last().unwrap(),
        &scratch_path(SCRATCH, "app/a.py")
    );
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
    let script = scratch_path(SCRATCH, "app/n.ipynb.py");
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
    assert_eq!(
        dirs,
        [
            scratch_path(SCRATCH, "a/A.java"),
            scratch_path(SCRATCH, "a/B.java")
        ],
        "{argv:?}"
    );
}

#[test]
fn a_failed_exec_keeps_its_message_and_leaves_no_scratch_or_temp_files() {
    let tool = Tool {
        class: "markdown",
        file: "docs/a.md",
        id: "lychee",
    };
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
