use super::core_tools::mapped;
use super::fixtures::{
    Fixture, Request, RequestDoc, Tool, batch_args, batched_fixture, batched_request, capture,
    check_argv, edited, joined, parsed, plan, plan_fixture, planned_from, run, scratch_path,
    stable, step_run, tool_request,
};
use super::tools::{CUE, FSHARPLINT, FSHARPLINT_CONTEXT, TAPLO};
use quality_exec::schema::{
    Convergence, EXECROOT, Plan, Run, SCRATCH, SCRATCH_JSON, StdoutTo, Step,
};
use quality_result::proto::QualityResult;
use serde_json::json;
use std::fs;
use std::path::Path;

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

fn with_tool_files(request: &RequestDoc, tool_id: &str, files: &[(&str, &Path)]) {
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
fn taplo_checks_the_files_whose_schema_is_staged_and_reports_the_others() {
    let checked = [
        ("a/plain.toml", "a = 1\n"),
        ("a/typed.toml", "#:schema ../b/s.json\na = 1\n"),
    ];
    let refused = [
        ("a/late.toml", "a = 1\n#:schema ../b/s.json\n"),
        ("a/missing.toml", "#:schema ./gone.json\na = 1\n"),
        (
            "a/remote.toml",
            "#:schema https://example.com/s.json\na = 1\n",
        ),
        ("a/split.toml", "#:schema ../b/split.json\na = 1\n"),
    ];
    let request = |files: &[(&str, &str)]| {
        let made = batched_request(&TAPLO, "typecheck", files);
        let resolves = mapped(
            &made.1,
            "schemas",
            &[
                (
                    "b/s.json",
                    br##"{"$ref": "#/definitions/t", "definitions": {"t": {}}}"##,
                ),
                ("b/split.json", br#"{"$ref": "./s.json"}"#),
            ],
        );
        edited(&made.2, |doc| doc["resolves"] = resolves);
        plan_fixture(made)
    };
    let (fixture, planned) = request(&[&checked[..], &refused[..]].concat());
    assert_eq!(
        planned.stages[0].checks[0].files.as_deref(),
        Some(&checked.map(|file| file.0.to_owned())[..])
    );
    let clean = Run {
        args: batch_args(&fixture, &checked.map(|file| file.0)),
        ..step_run(&planned, 0, 0i32)
    };
    let found: Vec<(String, String)> = parsed(&fixture, &stable(vec![clean]))
        .unwrap()
        .initial_diagnostics
        .into_iter()
        .map(|each| (each.path, each.rule_id))
        .collect();
    let reported = [
        ("a/late.toml", "schema-unread"),
        ("a/missing.toml", "schema-missing"),
        ("a/remote.toml", "schema-remote"),
        ("a/split.toml", "schema-ref"),
    ]
    .map(|(path, rule)| (path.to_owned(), rule.to_owned()));
    assert_eq!(found, reported);

    let (unrun, none) = request(&refused);
    let unchecked: Vec<_> = none.stages.iter().flat_map(|stage| &stage.checks).collect();
    assert_eq!(unchecked, Vec::<&Step>::new());
    let all = parsed(&unrun, &stable(Vec::new())).unwrap();
    assert_eq!(all.initial_diagnostics.len(), refused.len());
}

#[test]
fn taplo_reads_a_file_name_as_a_name_and_no_config() {
    let made = batched_request(&TAPLO, "typecheck", &[("a/[id]*?.toml", "a = 1\n")]);
    let configured = |text: &str| {
        let config = made.1.join("config.toml");
        fs::write(&config, text).unwrap();
        with_tool_files(&made.2, "taplo", &[(".taplo.toml", &config)]);
        edited(&made.2, |doc| {
            doc["tools"]["taplo"]["config"] = json!(".taplo.toml");
        });
    };
    configured("[schema]\nurl = \"http://example.com/s.json\"\n");
    let output = made.1.join("plan.json");
    let refused = plan(&made.2, output.to_str().unwrap()).unwrap_err();
    assert!(refused.contains("`schema`"), "{refused}");

    configured("exclude = [\"**/*.toml\"]\n");
    let (_, planned) = planned_from(&made.1, &made.2);
    let argv = check_argv(&planned);
    assert_eq!(
        argv.last(),
        Some(&scratch_path(SCRATCH, "a/[[]id[]][*][?].toml"))
    );
    assert!(
        !argv.iter().any(|arg| arg.contains(".taplo.toml")),
        "{argv:?}"
    );
}

fn chart_scan(file: &'static str, target: &str) -> QualityResult {
    let chart = Tool {
        class: "helm",
        file,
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
    let scanned = scratch_path(SCRATCH, "charts/app");
    assert_eq!(argv.last(), Some(&scanned), "{argv:?}");
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut ran = step_run(&planned, 0, 0i32);
    ran.stdout = json!({"Results": [{"Target": target, "Misconfigurations": [{
        "ID": "KSV001",
        "Title": "privileged",
        "Severity": "HIGH",
        "CauseMetadata": {"StartLine": 3},
    }]}]})
    .to_string()
    .into_bytes();
    let mut found = capture(vec![ran]);
    found.convergence = Convergence::Stable;
    found.rounds = 1;
    parsed(&fixture, &found).unwrap()
}

#[test]
fn trivy_config_scans_a_chart_directory_in_plan_and_parse() {
    let result = chart_scan("charts/app/templates/pod.yaml", "templates/pod.yaml");
    assert_eq!(result.initial_diagnostics.len(), 1, "{result:?}");
    assert_eq!(
        result.initial_diagnostics[0].path,
        "charts/app/templates/pod.yaml"
    );
}

#[test]
fn trivy_config_parse_reports_a_subchart_finding_on_chart_yaml() {
    let result = chart_scan("charts/app/Chart.yaml", "charts/dep/templates/pod.yaml");
    assert_eq!(result.initial_diagnostics.len(), 1, "{result:?}");
    let found = &result.initial_diagnostics[0];
    assert_eq!(found.path, "charts/app/Chart.yaml");
    assert!(
        found.message.contains("charts/dep/templates/pod.yaml"),
        "{found:?}"
    );
}

#[test]
fn trivy_config_scans_a_terraform_module_with_its_dependency_module() {
    let terraform = Tool {
        class: "terraform",
        file: "app/main.tf",
        id: "trivy_config",
    };
    let (dir, root, request) = tool_request(&terraform, "lint", "module \"site\" {\n}\n");
    let module = root.join("bucket.tf");
    fs::write(&module, "# bucket\n").unwrap();
    edited(&request, |doc| {
        doc["resolves"] =
            json!([{"workspace": "bucket/main.tf", "exec": module.to_str().unwrap()}]);
        doc["tools"]["trivy_config"]["path_tools"] = json!([{
            "name": "terraform_preflight",
            "binary": "external/dx/terraform_preflight",
        }]);
    });
    let (plan_path, planned) = planned_from(&root, &request);
    let checks = &planned.stages[0].checks;
    assert_eq!(checks.len(), 2, "one preflight, then one scan");
    let problems = checks
        .iter()
        .map(|step| step.results.crash(1i32, &[b""], &[]));
    assert_eq!(
        problems.map(|crash| crash.is_none()).collect::<Vec<_>>(),
        [true, false],
        "the preflight exits 1 for a problem, trivy only when it could not run"
    );
    assert_eq!(
        checks[1].command.argv.last(),
        Some(&scratch_path(SCRATCH, "app"))
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let mut scanned = step_run(&planned, 1, 0i32);
    scanned.stdout = json!({"Results": [{"Target": "../bucket/main.tf", "Misconfigurations": [{
        "ID": "AWS-0092",
        "Title": "Public ACL",
        "Severity": "HIGH",
        "CauseMetadata": {"StartLine": 1, "EndLine": 1, "Occurrences": [{
            "Resource": "module.site",
            "Filename": "main.tf",
            "Location": {"StartLine": 1, "EndLine": 2},
        }]},
    }]}]})
    .to_string()
    .into_bytes();
    let mut found = capture(vec![step_run(&planned, 0, 0i32), scanned]);
    found.convergence = Convergence::Stable;
    found.rounds = 1;
    let result = parsed(&fixture, &found).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1, "{result:?}");
    let reported = &result.initial_diagnostics[0];
    assert_eq!(reported.path, "app/main.tf");
    assert!(
        reported.message.contains("bucket/main.tf:1"),
        "{reported:?}"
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
fn trivy_config_scans_the_arm_template_of_each_bicep_file_that_compiles() {
    let bicep = Tool {
        class: "bicep",
        file: "infra/a.bicep",
        id: "trivy_config",
    };
    let files = [
        ("infra/a.bicep", "param a string\n"),
        ("infra/b.bicep", "param b\n"),
        ("infra/c.bicep", "param c string\n"),
    ];
    let fixture = batched_fixture(&bicep, "lint", &files);
    edited(&fixture.request, |doc| {
        doc["tools"]["trivy_config"]["path_tools"] =
            json!([{"name": "bicep", "binary": "external/bicep/bicep", "args": []}]);
    });
    let plan_path = fixture.root.join("plan.json");
    plan(&fixture.request, plan_path.to_str().unwrap()).unwrap();
    let planned = Plan::from_json(&fs::read(&plan_path).unwrap()).unwrap();
    let checks = &planned.stages[0].checks;
    assert_eq!(checks.len(), 2 * files.len(), "a build and a scan per file");
    let mut runs = Vec::new();
    for (index, steps) in checks.chunks(2).enumerate() {
        let template = format!("dx-bicep-arm/{index}.json");
        let [build, scan] = steps else {
            panic!("a build without its scan: {steps:?}");
        };
        assert!(!build.if_ok && scan.if_ok, "{steps:?}");
        let checked = [files[index].0.to_owned()];
        let located = format!("/s/{}(1,18) : Error BCP009: Expected a value", checked[0]);
        assert_eq!(
            build.results.crash(1i32, &[located.as_bytes()], &checked),
            None
        );
        assert!(scan.results.crash(1i32, &[b""], &[]).is_some(), "{steps:?}");
        let kept = StdoutTo {
            arm_template: true,
            path: format!("{SCRATCH}/{template}"),
        };
        assert_eq!(build.stdout_to, Some(kept));
        assert_eq!(
            scan.command.argv.last(),
            Some(&scratch_path(SCRATCH, &template))
        );
        if index == 1 {
            let mut broken = step_run(&planned, 2 * index, 1i32);
            broken.stderr = b"/b.bicep(1,1) : Error BCP018: Expected the \"=\" character.".to_vec();
            runs.push(broken);
            continue;
        }
        let mut compiled = step_run(&planned, 2 * index, 0i32);
        compiled.stdout = b"{}".to_vec();
        let mut scanned = step_run(&planned, 2 * index + 1, 0i32);
        scanned.stdout = json!({"Results": [
            {"Target": "", "Misconfigurations": [{
                "ID": format!("AZU-000{index}"),
                "Title": "a default value",
                "Severity": "HIGH",
                "CauseMetadata": {"Provider": "Azure", "Service": "storage"},
            }]},
            {"Target": format!("{index}.json"), "Misconfigurations": [{
                "ID": format!("AZU-001{index}"),
                "Title": "a written value",
                "Severity": "HIGH",
                "CauseMetadata": {"StartLine": 9},
            }]},
        ]})
        .to_string()
        .into_bytes();
        runs.extend([compiled, scanned]);
    }
    let mut found = capture(runs);
    found.convergence = Convergence::Stable;
    found.rounds = 1;
    let result = parsed(&fixture, &found).unwrap();
    let placed: Vec<(&str, &str)> = result
        .initial_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.rule_id.as_str()))
        .collect();
    assert_eq!(
        placed,
        [
            ("infra/a.bicep", "AZU-0000"),
            ("infra/a.bicep", "AZU-0010"),
            ("infra/c.bicep", "AZU-0002"),
            ("infra/c.bicep", "AZU-0012"),
        ],
        "{result:?}"
    );
}

#[test]
fn shell_tools_read_a_file_without_an_extension_only_when_its_shebang_names_a_shell() {
    for (id, capability) in [("shellcheck", "lint"), ("shfmt", "format")] {
        let shell = Tool {
            class: "shell",
            file: "a.sh",
            id,
        };
        let mixed = batched_fixture(
            &shell,
            capability,
            &[
                ("a.sh", "echo a\n"),
                ("bin/bash", "#!/usr/bin/env -S bash -eu\necho a\n"),
                ("bin/elf", "\u{7f}ELF\u{2}\u{1}\u{1}\0\0"),
                ("bin/plain", "echo a\n"),
                ("bin/python", "#!/usr/bin/env python3\nprint('a')\n"),
                ("bin/sh", "#! /bin/sh\r\necho a\r\n"),
            ],
        );
        let plan = Plan::from_json(&fs::read(&mixed.plan).unwrap()).unwrap();
        assert_eq!(
            plan.stages[0].files,
            ["a.sh", "bin/bash", "bin/sh"],
            "{id}: {:?}",
            plan.stages[0]
        );
        let binary = batched_fixture(&shell, capability, &[("bin/elf", "\u{7f}ELF")]);
        let empty = Plan::from_json(&fs::read(&binary.plan).unwrap()).unwrap();
        assert!(empty.stages[0].checks.is_empty(), "{id}: {empty:?}");
        assert!(empty.stages[0].files.is_empty(), "{id}: {empty:?}");
        let mut none = capture(Vec::new());
        none.convergence = Convergence::Stable;
        none.rounds = 1;
        let result = parsed(&binary, &none).unwrap();
        assert!(result.initial_diagnostics.is_empty(), "{id}: {result:?}");
    }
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
    assert!(argv.contains(&scratch_path(SCRATCH, "a.f90")), "{argv:?}");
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
    let mut clean = capture(vec![step_run(&planned, 0, 0i32)]);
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
        scratch_path(SCRATCH, "qml"),
        "{:?}",
        step.argv
    );
    let fixture = Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    };
    let filename = json!(scratch_path(SCRATCH_JSON, "app/Main.qml"));
    let report = format!(
        r#"{{"files":[{{"filename":{filename},"success":true,"warnings":[]}}],"revision":6}}"#
    );
    let mut checked = step_run(&planned, 0, 0i32);
    checked.stdout = report.into_bytes();
    let mut clean = capture(vec![checked]);
    clean.convergence = Convergence::Stable;
    clean.rounds = 1;
    assert_eq!(
        parsed(&fixture, &clean).unwrap().initial_diagnostics,
        Vec::new()
    );
}

fn pkl_lsp_request(companions: &[&str]) -> Request {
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
    assert_eq!(command.make_dirs, vec![joined(".dx-pkl-lsp/home")]);
    let java = Path::new(EXECROOT)
        .join("external/java/java")
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(command.argv[5], java);
    assert_eq!(command.resolve_args, vec![java]);
    assert_eq!(
        command.argv[6],
        format!("-Duser.home={}", joined(".dx-pkl-lsp/home"))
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
    let companions = ["java", "pkl-lsp.jar", "pkl-lsp-natives.jar"];
    for absent in companions {
        let mut present = companions.to_vec();
        present.retain(|name| *name != absent);
        let (_dir, root, request) = pkl_lsp_request(&present);
        let err = plan(&request, root.join("plan.json").to_str().unwrap()).unwrap_err();
        assert!(
            err.contains(&format!("pkl_lsp needs the {absent} companion")),
            "{err}"
        );
    }
}

pub(super) fn argv_pairs(argv: &[String], flag: &str) -> Vec<String> {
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
    let source = scratch_path(SCRATCH, "src/a.fs");
    let wanted = [
        ("--compile", source.clone()),
        ("--ref", joined("dx-fsharplint/ref/0-lib.dll")),
        ("--define", "DEBUG".to_owned()),
        ("--langversion", "8.0".to_owned()),
    ];
    for (flag, value) in wanted {
        assert_eq!(argv_pairs(&argv, flag), vec![value], "{argv:?}");
    }
    assert_eq!(argv.last(), Some(&source));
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
    let err = plan(&request, root.join("plan.json").to_str().unwrap()).unwrap_err();
    assert!(format!("{err:?}").contains("compile context"), "{err:?}");
}
