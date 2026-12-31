use super::fixtures::{
    Fixture, Request, RequestDoc, Tool, Upstream, batch_args, batched_fixture, batched_request,
    capture, check_argv, delegated_request, edited, parsed, plan, plan_fixture, planned_from,
    request_flags, run, scratch_path, stable, stage_tool_files, tool_request, tool_staged_args,
};
use super::plan_parse::bind_config;
use super::routes::{FIX_ROUTES, UPSTREAM_ONLY};
use super::tools::{ACTIONLINT, DEADNIX, NOTEBOOK_OUTPUTS, SELENE, SORBET, TAPLO, TYPOS, ZIZMOR};
use alloc::collections::{BTreeMap, BTreeSet};
use quality_exec::schema::{CleanReport, Convergence, EXECROOT, Plan, Runfiles, SCRATCH};
use quality_result::decode_validated;
use quality_result::proto::QualityResult;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

#[test]
fn delegated_clippy_spawns_nothing_and_parses_its_upstream_diagnostics() {
    let tool = Tool {
        class: "rust",
        file: "src/lib.rs",
        id: "clippy",
    };
    let (fixture, planned) = plan_fixture(delegated_request(
        tool_request(&tool, "lint", "fn main() {}\n"),
        tool.id,
        &[("clippy.json", "")],
        &[],
    ));
    let stage = &planned.stages[0];
    assert_eq!(stage.checks, []);
    assert!(stage.fix.is_none());
    assert_eq!(stage.check_budget, None);
    assert_eq!(
        parsed(&fixture, &stable(Vec::new()))
            .unwrap()
            .initial_diagnostics,
        Vec::new()
    );
}

fn actionlint_with(shellcheck: &str) -> Request {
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

fn zizmor_plan(config: &str) -> Plan {
    let (_dir, root, request) = tool_request(&ZIZMOR, "lint", "name: ci\n");
    bind_config(&root, &request, ZIZMOR.id);
    fs::write(root.join("bound.cfg"), config).unwrap();
    planned_from(&root, &request).1
}

fn zizmor_argument(planned: &Plan, flag: &str) -> String {
    let argv = check_argv(planned);
    let at = argv.iter().position(|arg| arg == flag).unwrap();
    argv[at + 1].clone()
}

#[test]
fn zizmor_plans_the_persona_its_bound_config_names() {
    for persona in ["regular", "auditor"] {
        let planned = zizmor_plan(&format!("{persona}\n"));
        assert_eq!(zizmor_argument(&planned, "--persona"), persona);
    }
}

#[test]
fn zizmor_turns_off_the_rules_its_bound_config_names_after_the_persona() {
    for (config, want) in [
        ("regular\n", json!({"rules": {}})),
        (
            "regular\nartipacked\nunpinned-uses\n",
            json!({"rules": {"artipacked": {"disable": true}, "unpinned-uses": {"disable": true}}}),
        ),
    ] {
        let planned = zizmor_plan(config);
        let [(path, text)] = planned.stages[0].checks[0].command.make_files.as_slice() else {
            panic!("one written config");
        };
        assert_eq!(*path, zizmor_argument(&planned, "--config"));
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), want);
    }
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
fn a_selene_library_beside_a_nested_config_replaces_the_one_at_the_root() {
    let (_dir, root, request) = tool_request(&SELENE, "lint", "local x = 1\n");
    let names = [
        "cfg/cfg/selene.toml",
        "cfg/selene.toml",
        "cfg/std/acme.yml",
        "own.yml",
        "selene.toml",
        "std/acme.toml",
    ];
    stage_tool_files(&root, &request, SELENE.id, &names.map(|name| (name, "")));
    edited(&request, |doc| {
        doc["stages"][0]["config"] = json!("cfg/selene.toml");
    });
    let (_plan, planned) = planned_from(&root, &request);
    let staged: BTreeSet<&str> = planned.stages[0]
        .tool_files
        .iter()
        .map(|pair| pair.0.as_str())
        .collect();
    assert_eq!(
        staged,
        BTreeSet::from([
            "cfg/cfg/selene.toml",
            "cfg/selene.toml",
            "cfg/std/acme.yml",
            "own.yml",
        ])
    );
}

#[test]
fn lychee_stages_links_as_context() {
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
    clean.runs[0].stdout = br#"{"error_map":{}}"#.to_vec();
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
        for &code in route.accept {
            let named = route.file.as_bytes();
            assert_eq!(
                fix.results.crash(code, &[named], &[route.file.to_owned()]),
                None,
                "{label} exit {code}"
            );
        }
        assert_eq!(fix.quiet_stderr, route.quiet_stderr, "{label} quiet_stderr");
        assert_eq!(
            !fix.crash.is_empty(),
            route.id == "rubocop",
            "{label} crash"
        );
    }
}

#[test]
fn a_crash_with_the_exit_code_of_a_result_is_known_by_its_missing_report() {
    let trace = b"TypeError: Cannot read properties of undefined\n    at main:1";
    for (class, file, id, code, report) in [
        (
            "ruby",
            "a.rb",
            "rubocop",
            1i32,
            &br#"[{"path": "a.rb"}]"#[..],
        ),
        (
            "typescript",
            "a.ts",
            "prettier",
            2,
            b"[error] a.ts: SyntaxError",
        ),
    ] {
        let (_dir, root, request) = tool_request(&Tool { class, file, id }, "format", "");
        let (_plan, planned) = planned_from(&root, &request);
        let stage = &planned.stages[0];
        let files = [file.to_owned()];
        for results in [
            &stage.checks[0].results,
            &stage.fix.as_ref().unwrap().results,
        ] {
            assert!(results.crash(code, &[trace], &files).is_some(), "{id}");
            assert_eq!(results.crash(code, &[report], &files), None, "{id}");
        }
    }
}

#[test]
fn a_fix_skips_a_clean_check_only_when_that_check_covers_everything_it_rewrites() {
    let powershell = Tool {
        class: "powershell",
        file: "a.ps1",
        id: "psscriptanalyzer",
    };
    let java = Tool {
        class: "java",
        file: "a.java",
        id: "google_java_format",
    };
    let qml = Tool {
        class: "qml",
        file: "a.qml",
        id: "qmlformat",
    };
    let dart = Tool {
        class: "dart",
        file: "a.dart",
        id: "dart",
    };
    for (tool, capability, want) in [
        (&TYPOS, "lint", CleanReport::Blank),
        (&TAPLO, "format", CleanReport::Blank),
        (&java, "format", CleanReport::Listed),
        (&qml, "format", CleanReport::Rewrite),
        (&dart, "format", CleanReport::Exit),
        (&TAPLO, "lint", CleanReport::None),
        (&powershell, "format", CleanReport::FileStates),
    ] {
        let (_dir, root, request) = tool_request(tool, capability, "");
        let (_plan, planned) = planned_from(&root, &request);
        assert_eq!(
            planned.stages[0].fix.as_ref().unwrap().clean_report,
            want,
            "{} {capability}",
            tool.id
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
fn a_fix_leaves_out_the_files_the_tool_only_checks() {
    let planned = |check_only: &[&str]| {
        let (_dir, root, request) =
            batched_request(&TYPOS, "lint", &[("a.md", "the\n"), ("b.php", "the\n")]);
        edited(&request, |doc| {
            doc["stages"][0]["check_only"] = json!(check_only);
        });
        let fix = planned_from(&root, &request).1.stages.remove(0).fix;
        fix.map(|found| {
            found
                .groups
                .into_iter()
                .map(|group| (group.command == found.command, group.files))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(planned(&[]), Some(Vec::new()));
    assert_eq!(
        planned(&["b.php"]),
        Some(vec![(true, vec!["a.md".to_owned()])])
    );
    assert_eq!(planned(&["a.md", "b.php"]), None);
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

fn upstream_request(case: &Upstream) -> Request {
    let tool = Tool {
        class: case.class,
        file: case.file,
        id: case.id,
    };
    delegated_request(
        tool_request(&tool, case.capability, case.source),
        case.id,
        &[("up.log", case.log)],
        case.tool_files,
    )
}

pub(super) fn upstream_only_result(root: &Path, request: &RequestDoc) -> QualityResult {
    let out = root.join("upstream.pb");
    let mut args = owned_args(&["--output", out.to_str().unwrap(), "--shard", "core"]);
    args.extend(request_flags(request));
    quality_parse::action::parse_args(&args).unwrap();
    decode_validated(&fs::read(out).unwrap()).unwrap()
}

fn owned_args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn every_upstream_tool_plans_no_command_and_both_entries_report_its_findings() {
    let covered: BTreeSet<&str> = UPSTREAM_ONLY.iter().map(|case| case.id).collect();
    let missing: Vec<&str> = crate::real::upstream_only_tools()
        .into_iter()
        .filter(|tool| !covered.contains(tool))
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
    for case in UPSTREAM_ONLY {
        let (fixture, planned) = plan_fixture(upstream_request(case));
        let stage = &planned.stages[0];
        assert!(stage.checks.is_empty(), "{}", case.id);
        assert!(stage.fix.is_none(), "{}", case.id);
        assert!(stage.tool_files.is_empty(), "{}", case.id);
        let result = parsed(&fixture, &stable(Vec::new()))
            .unwrap_or_else(|error| panic!("{}: {error}", case.id));
        let [found] = result.initial_diagnostics.as_slice() else {
            panic!("{}: {result:?}", case.id);
        };
        let (rule, severity, message, bytes) = case.found;
        assert_eq!(
            (
                found.tool_id.as_str(),
                found.path.as_str(),
                found.rule_id.as_str(),
                found.severity,
                found.message.as_str(),
                (found.start_byte, found.end_byte),
            ),
            (
                case.id,
                case.file,
                rule,
                i32::from(severity),
                message,
                (Some(bytes.0), Some(bytes.1)),
            )
        );
        assert_eq!(result.terminal_diagnostics.len(), 1, "{}", case.id);
        assert_eq!(result.replacements, [], "{}", case.id);
        assert_eq!(
            upstream_only_result(&fixture.root, &fixture.request),
            result,
            "{}",
            case.id
        );
    }
}

#[test]
fn every_spawn_of_a_tool_searches_the_directories_of_its_staged_libraries() {
    let (_dir, root, request) = tool_request(&TAPLO, "format", "a = 1\n");
    edited(&request, |doc| {
        doc["tools"]["taplo"]["dll_lists"] = json!(["list-0"]);
        doc["lists"] = json!({"list-0": "external/rustc/bin\nexternal/rustc/lib\n"});
    });
    let (_, planned) = planned_from(&root, &request);
    let stage = &planned.stages[0];
    let fix = stage.fix.as_ref().expect("taplo formats");
    let commands = stage
        .checks
        .iter()
        .map(|step| &step.command)
        .chain([&fix.command])
        .chain(fix.groups.iter().map(|group| &group.command));
    let want: Vec<String> = ["external/rustc/bin", "external/rustc/lib"]
        .iter()
        .map(|dir| Path::new(EXECROOT).join(dir).to_str().unwrap().to_owned())
        .collect();
    for command in commands {
        assert_eq!(command.dll_dirs, want, "{:?}", command.argv);
    }
}

#[test]
fn dep_lists_stage_through_the_plan_and_name_the_parsed_spawn() {
    let (dir, root, request) = tool_request(&SORBET, "typecheck", "# typed: true\n");
    let dep = root.join("dep.rb");
    fs::write(&dep, "# typed: true\n").unwrap();
    let other = root.join("other.rb");
    fs::write(&other, "# typed: true\n").unwrap();
    let gem = root.join("gem.rb");
    fs::write(&gem, "# typed: true\n").unwrap();
    let list = format!(
        "dx-sorbet/gem/minitest-5.27.0/lib/minitest.rb\t{}\ndx-sorbet/dep/b.rb\t{}\nlib/a.rb\t{}\ndx-sorbet/dep/a.rb\t{}\ndx-sorbet/dep/dup.rb\t{}\n",
        gem.to_str().unwrap(),
        other.to_str().unwrap(),
        other.to_str().unwrap(),
        dep.to_str().unwrap(),
        dep.to_str().unwrap(),
    );
    edited(&request, |doc| {
        doc["tools"]["sorbet"]["dep_lists"] = json!(["list-0"]);
        doc["lists"] = json!({"list-0": list});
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
            (
                "dx-sorbet/gem/minitest-5.27.0/lib/minitest.rb",
                gem.to_str().unwrap()
            ),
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
        .take(4)
        .rev()
        .map(String::as_str)
        .collect();
    assert_eq!(
        tail,
        [
            scratch_path(SCRATCH, "lib/a.rb"),
            scratch_path(SCRATCH, "dx-sorbet/dep/a.rb"),
            scratch_path(SCRATCH, "dx-sorbet/dep/b.rb"),
            scratch_path(SCRATCH, "dx-sorbet/gem/minitest-5.27.0"),
        ]
    );
    let mut replay = capture(vec![run(args, 0, Vec::new())]);
    replay.convergence = Convergence::Stable;
    replay.rounds = 1;
    let result = parsed(&fixture, &replay).unwrap();
    assert!(result.initial_diagnostics.is_empty(), "{result:?}");
}

fn sorbet_request_with(staged: &[&str]) -> Request {
    let (dir, root, request) = tool_request(&SORBET, "typecheck", "# typed: true\n");
    let list = staged
        .iter()
        .enumerate()
        .map(|(index, rel)| {
            let file = root.join(format!("staged_{index}.rb"));
            fs::write(&file, "# typed: true\n").unwrap();
            format!("{rel}\t{}\n", file.to_str().unwrap())
        })
        .collect::<Vec<_>>()
        .concat();
    edited(&request, |doc| {
        doc["tools"]["sorbet"]["dep_lists"] = json!(["list-0"]);
        doc["lists"] = json!({"list-0": list});
    });
    (dir, root, request)
}

#[test]
fn sorbet_does_not_read_a_gem_that_a_tapioca_rbi_describes() {
    let (fixture, _) = plan_fixture(sorbet_request_with(&[
        "dx-sorbet/dep/sorbet/rbi/gems/devise@4.9.4.rbi",
        "dx-sorbet/dep/sorbet/rbi/gems/nokogiri@1.18.9.rbi",
        "dx-sorbet/dep/sorbet/rbi/gems/rspec@3.13.0.rbi",
        "dx-sorbet/dep/sorbet/rbi/gems/sorbet-static@0.6.13650.rbi",
        "dx-sorbet/dep/sorbet/rbi/gems/unbundled@1.0.0.rbi",
        "dx-sorbet/dep/sorbet/rbi/gems/widget@1.0.0-abc123def456.rbi",
        "dx-sorbet/dep/lib/minitest.rbi",
        "dx-sorbet/gem/devise-2fa-1.0/lib/devise_2fa.rb",
        "dx-sorbet/gem/devise-4.9.4/lib/devise.rb",
        "dx-sorbet/gem/minitest-5.27.0/lib/minitest.rb",
        "dx-sorbet/gem/nokogiri-1.18.9-x86_64-linux-gnu/lib/nokogiri.rb",
        "dx-sorbet/gem/rspec-3.13.0/lib/rspec.rb",
        "dx-sorbet/gem/rspec-core-3.13.7/lib/rspec/core.rb",
        "dx-sorbet/gem/sorbet-static-0.6.13650-universal-darwin-24/lib/sorbet.rb",
        "dx-sorbet/gem/widget-abc123/lib/widget.rb",
    ]));
    let staged = scratch_path(SCRATCH, "dx-sorbet/gem");
    let gems: Vec<String> = tool_staged_args(&fixture, &SORBET)
        .into_iter()
        .filter(|arg| arg.starts_with(&staged))
        .collect();
    assert_eq!(
        gems,
        [
            scratch_path(SCRATCH, "dx-sorbet/gem/devise-2fa-1.0"),
            scratch_path(SCRATCH, "dx-sorbet/gem/minitest-5.27.0"),
            scratch_path(SCRATCH, "dx-sorbet/gem/rspec-core-3.13.7"),
        ]
    );
}

#[test]
fn sorbet_refuses_a_tapioca_rbi_of_another_gem_version() {
    let (_dir, root, request) = sorbet_request_with(&[
        "dx-sorbet/dep/sorbet/rbi/gems/rspec@3.12.0.rbi",
        "dx-sorbet/gem/rspec-3.13.0/lib/rspec.rb",
    ]);
    let error = plan(&request, root.join("plan.json").to_str().unwrap()).unwrap_err();
    assert!(
        error.contains("rspec@3.12.0.rbi describes rspec 3.12.0, but the bundle has rspec 3.13.0; run `tapioca gem rspec` again"),
        "{error}"
    );
}

#[test]
fn sorbet_runs_only_when_a_source_opts_in_with_a_typed_sigil() {
    for (files, runs) in [
        ([("a.rb", "A = Rack\n"), ("b.rb", "# typed\n")], false),
        ([("a.rb", "A = Rack\n"), ("b.rb", "# typed: true\n")], true),
        ([("a.rb", "  #typed: strict\n"), ("b.rb", "")], true),
    ] {
        let (_dir, root, request) = batched_request(&SORBET, "typecheck", &files);
        let (_, planned) = planned_from(&root, &request);
        assert_eq!(!planned.stages[0].checks.is_empty(), runs, "{files:?}");
    }
}
