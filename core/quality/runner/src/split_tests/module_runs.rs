use super::fixtures::{scratch_path, slashed};
use super::shard::{CLEAN, Out, Planned, SKIPPED, Shard, Texts, commands, env_value, exit, staged};
use super::tool_case::found_in;
use quality_exec::schema::{EXECROOT, SCRATCH};
use quality_result::proto::Diagnostic;
use serde_json::{Value, json};
use std::fs;

const LINT: Shard = Shard {
    capability: "lint",
    class: "terraform",
    config: None,
    files: &[],
    id: "trivy_config",
    tool_files: &[],
};

const TERRAFORM: Shard = Shard {
    capability: "typecheck",
    files: &[("app/main.tf", "# one\nxxxxxxx\ny\n")],
    id: "terraform",
    ..LINT
};
const VALID: Out<'_> = exit(
    0,
    r#"{"format_version":"1.0","valid":true,"error_count":0,"warning_count":0,"diagnostics":[]}"#,
    "",
);
const INVALID: Out<'_> = exit(
    1,
    r#"{"format_version":"1.0","valid":false,"error_count":1,"warning_count":0,"diagnostics":[{"severity":"error","summary":"Boom","detail":"d","range":{"filename":"main.tf","start":{"line":2,"column":3,"byte":1},"end":{"line":2,"column":6,"byte":4}}}]}"#,
    "",
);
const INITIALIZED: Out<'_> = exit(0, r#"{"type":"init_output","@message":"ok"}"#, "");

const MAIN: &str = "# one\n# two\n# three\n# four\n# five\n";
const SUB: (&str, &str) = ("app/sub/main.tf", "# sub\n# two\n# three\n# four\n");
const BUCKET: (&str, &str) = ("bucket/main.tf", "# bucket\n");
const MODULE: Shard = Shard {
    files: &[("app/main.tf", MAIN)],
    ..LINT
};

const CHART_FINDING: &str = r#"{"SchemaVersion":2,"Results":[{"Target":"templates/pod.yaml","Misconfigurations":[{"ID":"KSV-0017","Title":"Privileged","Severity":"HIGH","CauseMetadata":{"StartLine":8,"EndLine":9}}]}]}"#;

fn preflighted(shard: &Shard, resolves: &[(&str, &str)], env: &Value) -> Planned {
    shard.planned_with(|root, doc| {
        doc["resolves"] = staged(root, resolves);
        let entry = &mut doc["tools"][shard.id];
        entry["env"] = env.clone();
        entry["path_tools"] = json!([{
            "name": "terraform_preflight",
            "binary": "external/dx/dx",
            "args": ["terraform_preflight"],
        }]);
    })
}

fn places(found: &[Diagnostic]) -> Vec<(&str, &str)> {
    found
        .iter()
        .map(|entry| (entry.path.as_str(), entry.rule_id.as_str()))
        .collect()
}

#[test]
fn terraform_initializes_offline_and_then_validates() {
    let mirrors = json!([{"key": "DX_TERRAFORM_PLUGIN_DIRS", "value": "mirrors/b|mirrors/a"}]);
    for (env, plugin_dirs) in [
        (
            json!([]),
            vec!["${scratch}/dx-terraform/empty-mirror".to_owned()],
        ),
        (
            mirrors,
            ["b", "a"]
                .map(|name| format!("{EXECROOT}/mirrors/{name}"))
                .to_vec(),
        ),
    ] {
        let planned = preflighted(&TERRAFORM, &[], &env);
        let [_preflight, init, validate] = planned.steps().try_into().unwrap();
        for (args, wanted) in [(&init, "init"), (&validate, "validate")] {
            assert!(args[0].starts_with("-chdir="), "{args:?}");
            assert_eq!(args[1], wanted);
            assert!(args.iter().any(|arg| arg == "-json"), "{args:?}");
        }
        let passed: Vec<&str> = init
            .iter()
            .filter_map(|arg| arg.strip_prefix("-plugin-dir="))
            .collect();
        assert_eq!(passed, plugin_dirs);
        for step in &planned.plan.stages[0].checks[1..] {
            let command = &step.command;
            assert!(command.short_tmp);
            for key in [
                "TF_DATA_DIR",
                "TF_PLUGIN_CACHE_DIR",
                "TF_CLI_ARGS",
                "DX_TERRAFORM_PLUGIN_DIRS",
            ] {
                assert_eq!(env_value(command, key), None);
            }
            let config = env_value(command, "TF_CLI_CONFIG_FILE").unwrap();
            assert!(
                command
                    .make_files
                    .iter()
                    .any(|file| slashed(&file.0) == config && file.1.is_empty()),
                "{command:?}"
            );
        }
    }
}

#[test]
fn terraform_reports_what_init_and_validate_say_about_an_owned_file() {
    let planned = preflighted(&TERRAFORM, &[], &json!([]));
    let syntax = exit(
        1,
        "{\"type\":\"diagnostic\",\"diagnostic\":{\"severity\":\"error\",\"summary\":\"Boom\",\"detail\":\"d\",\"range\":{\"filename\":\"main.tf\",\"start\":{\"line\":2,\"column\":3,\"byte\":1},\"end\":{\"line\":2,\"column\":6,\"byte\":4}}}}\n",
        "",
    );
    for (outs, wanted) in [
        ([CLEAN, INITIALIZED, VALID], None),
        ([CLEAN, INITIALIZED, INVALID], Some("validate")),
        ([CLEAN, syntax, SKIPPED], Some("init")),
    ] {
        let found = planned.checked(&outs).unwrap().initial_diagnostics;
        let wanted: Vec<(&str, &str)> = wanted.iter().map(|&rule| ("app/main.tf", rule)).collect();
        assert_eq!(places(&found), wanted);
    }
}

#[test]
fn terraform_is_never_clean_when_it_names_no_owned_file() {
    let planned = preflighted(&TERRAFORM, &[], &json!([]));
    for (outs, wanted) in [
        (
            [
                CLEAN,
                exit(
                    1,
                    "{\"type\":\"diagnostic\",\"diagnostic\":{\"severity\":\"error\",\"summary\":\"Failed to query available provider packages\",\"detail\":\"d\"}}\n",
                    "",
                ),
                SKIPPED,
            ],
            "Failed to query available provider",
        ),
        (
            [
                CLEAN,
                INITIALIZED,
                exit(
                    1,
                    r#"{"format_version":"1.0","valid":false,"error_count":1,"warning_count":0,"diagnostics":[{"severity":"error","summary":"No module","detail":"d"}]}"#,
                    "",
                ),
            ],
            "No module",
        ),
        (
            [
                CLEAN,
                INITIALIZED,
                exit(
                    1,
                    r#"{"format_version":"1.0","valid":false,"error_count":1,"warning_count":0,"diagnostics":[{"severity":"error","summary":"Boom","detail":"d","range":{"filename":"lib/dep.tf","start":{"line":2,"column":3,"byte":1},"end":{"line":2,"column":6,"byte":4}}}]}"#,
                    "",
                ),
            ],
            "lib/dep.tf",
        ),
    ] {
        let error = planned.checked(&outs).unwrap_err();
        assert!(error.contains(wanted), "{error}");
    }
}

#[test]
fn terraform_validates_every_directory_and_reports_each_finding_once() {
    let planned = preflighted(
        &Shard {
            files: &[
                ("a/main.tf", "# one\nxxxxxxx\ny\n"),
                ("b/main.tf", "# one\nxxxxxxx\ny\n"),
                ("b/vars.tf", "# v\n"),
            ],
            ..TERRAFORM
        },
        &[],
        &json!([]),
    );
    let outs: Vec<Out<'_>> = planned
        .steps()
        .iter()
        .map(|args| match args[1].as_str() {
            "init" => INITIALIZED,
            "validate" => INVALID,
            _ => CLEAN,
        })
        .collect();
    let found = planned.checked(&outs).unwrap().initial_diagnostics;
    assert_eq!(
        places(&found),
        [("a/main.tf", "validate"), ("b/main.tf", "validate")]
    );
}

fn scan_result(target: &str, line: u32, occurrences: &[Value]) -> Value {
    json!({"Target": target, "Misconfigurations": [{
        "ID": "AWS-0092",
        "Title": "Public ACL",
        "Severity": "HIGH",
        "CauseMetadata": {"StartLine": line, "EndLine": line, "Occurrences": occurrences},
    }]})
}

fn module_call(name: &str, file: &str, line: u32) -> Value {
    json!({
        "Resource": name,
        "Filename": file,
        "Location": {"StartLine": line, "EndLine": line + 2},
    })
}

fn scanned(
    files: Texts,
    resolves: &[(&str, &str)],
    results: &[Value],
) -> Result<Vec<Diagnostic>, String> {
    let planned = preflighted(&Shard { files, ..MODULE }, resolves, &json!([]));
    let report = json!({"Results": results}).to_string();
    planned
        .checked(&[CLEAN, exit(0, &report, "")])
        .map(|result| result.initial_diagnostics)
}

#[test]
fn trivy_config_places_a_module_finding_on_a_file_of_the_module() {
    let dependency = scan_result(
        "../bucket/main.tf",
        7,
        &[
            module_call("aws_s3_bucket_acl.b", "../bucket/main.tf", 1),
            module_call("module.inner", "../bucket/main.tf", 1),
            module_call("module.site", "main.tf", 3),
        ],
    );
    let called = |line| {
        scan_result(
            "sub/main.tf",
            1,
            &[module_call("module.sub", "main.tf", line)],
        )
    };
    let line_three = u64::try_from(MAIN.find("# three").unwrap()).unwrap();
    let cases = [
        (
            &[("app/main.tf", MAIN), ("app/vars.tf", "# one\n# two\n")][..],
            &[BUCKET; 0][..],
            vec![scan_result("vars.tf", 2, &[])],
            Some(("app/vars.tf", Some(6), "Public ACL")),
        ),
        (
            &[("app/main.tf", MAIN)],
            &[BUCKET],
            vec![dependency.clone(), dependency],
            Some(("app/main.tf", Some(line_three), "bucket/main.tf:7")),
        ),
        (
            &[("app/main.tf", MAIN), SUB],
            &[],
            vec![called(2), called(3)],
            Some((SUB.0, Some(0), "Public ACL")),
        ),
        (
            &[("app/main.tf", MAIN)],
            &[SUB],
            vec![scan_result("sub/main.tf", 1, &[])],
            None,
        ),
    ];
    for (files, resolves, results, wanted) in cases {
        let found = scanned(files, resolves, &results).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|entry| (entry.path.as_str(), entry.start_byte))
                .collect::<Vec<_>>(),
            wanted
                .iter()
                .map(|entry| (entry.0, entry.1))
                .collect::<Vec<_>>()
        );
        for (entry, place) in found.iter().zip(&wanted) {
            assert!(entry.message.contains(place.2), "{}", entry.message);
        }
    }
}

#[test]
fn trivy_config_puts_a_result_without_a_file_on_the_first_owned_file() {
    for (files, path, message) in [
        (
            &[("app/main.tf", MAIN), SUB][..],
            "app/main.tf",
            "Public ACL (Trivy names no file in app)",
        ),
        (
            &[("main.tf", MAIN), ("vars.tf", "# vars\n")],
            "main.tf",
            "Public ACL (Trivy names no file in the workspace root)",
        ),
        (&[("app/main.tf", MAIN)], "app/main.tf", "Public ACL"),
    ] {
        let found = scanned(files, &[], &[scan_result("", 1, &[])]).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|entry| (
                    entry.path.as_str(),
                    entry.start_byte,
                    entry.message.as_str()
                ))
                .collect::<Vec<_>>(),
            [(path, None, message)]
        );
    }
}

#[test]
fn trivy_config_refuses_a_result_it_cannot_place() {
    let own = module_call("aws_s3_bucket_acl.b", "../bucket/main.tf", 1);
    let unnamed = json!({"Filename": "main.tf", "Location": {"StartLine": 3, "EndLine": 5}});
    let site = module_call("module.site", "main.tf", 3);
    let calls = [own.clone(), unnamed.clone()];
    for (resolves, result, wanted) in [
        (
            &[BUCKET][..],
            scan_result("../bucket/main.tf", 7, &calls),
            "missing Resource",
        ),
        (
            &[],
            scan_result("../bucket/main.tf", 1, &[]),
            "bucket/main.tf",
        ),
    ] {
        let error = scanned(MODULE.files, resolves, &[result]).unwrap_err();
        assert!(error.contains(wanted), "{error}");
    }
    for placed in [
        scan_result("../bucket/main.tf", 7, &[site, own, unnamed]),
        scan_result("main.tf", 3, &calls),
    ] {
        let found = scanned(MODULE.files, &[BUCKET], &[placed]).unwrap();
        assert_eq!(places(&found), [("app/main.tf", "AWS-0092")]);
    }
}

#[test]
fn trivy_config_reports_a_remote_module_source_instead_of_scanning() {
    let remote = exit(
        1,
        "{\"file\":\"${scratch_json}/app/sub/main.tf\",\"line\":4,\"column\":3,\"message\":\"remote module source\"}\n",
        "",
    );
    let main: Texts = &[("app/main.tf", MAIN)];
    for (files, resolves, path, message) in [
        (
            &[("app/main.tf", MAIN), SUB][..],
            &[][..],
            SUB.0,
            "remote module source",
        ),
        (main, &[SUB], "app/main.tf", "app/sub/main.tf:4"),
    ] {
        let planned = preflighted(&Shard { files, ..MODULE }, resolves, &json!([]));
        let found = planned
            .checked(&[remote, SKIPPED])
            .unwrap()
            .initial_diagnostics;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, path);
        assert!(found[0].message.contains(message), "{}", found[0].message);
    }
}

#[test]
fn trivy_config_refuses_a_chart_file_it_was_not_given() {
    let error = Shard {
        class: "helm",
        files: &[("chart/Chart.yaml", "name: a\n")],
        tool_files: &[(
            "dx-helm/context.json",
            r#"{"chart_root":"chart","schema_version":1}"#,
        )],
        ..LINT
    }
    .planned()
    .checked(&[exit(0, CHART_FINDING, "")])
    .unwrap_err();
    assert!(error.contains("templates/pod.yaml"), "{error}");
}

#[test]
fn trivy_image_config_reports_the_image_on_the_build_file() {
    let shard = Shard {
        class: "starlark",
        files: &[("BUILD.bazel", "# images\n")],
        id: "trivy_image_config",
        ..LINT
    };
    let error = shard.refused();
    assert!(error.contains("layout"), "{error}");
    let planned = shard.planned_with(|root, doc| {
        let image = root.join("image");
        fs::create_dir_all(image.join("blobs/sha256")).unwrap();
        fs::write(image.join("oci-layout"), "{}").unwrap();
        doc["tools"]["trivy_image_config"]["args"] = json!([image.to_str().unwrap()]);
    });
    let args = planned.steps().remove(0);
    assert_eq!(args[0], "image");
    assert!(args.iter().any(|arg| arg == "--offline-scan"), "{args:?}");
    let command = commands(&planned.plan)[0];
    let layout = args.last().unwrap();
    assert!(!layout.starts_with('/'), "{layout}");
    assert!(
        command
            .make_copies
            .iter()
            .any(|copy| copy.1 == scratch_path(SCRATCH, layout)),
        "{:?}",
        command.make_copies
    );
    let at = args.iter().position(|arg| arg == "--ignorefile").unwrap();
    let ignored = &command
        .make_files
        .iter()
        .find(|file| slashed(&file.0).ends_with(&args[at + 1]))
        .unwrap()
        .1;
    assert!(ignored.lines().any(|line| line == "DS-0026"), "{ignored}");
    assert!(!ignored.lines().any(|line| line == "DS-0002"), "{ignored}");
    let report = json!({"SchemaVersion": 2, "Results": [{
        "Target": layout,
        "Class": "config",
        "Misconfigurations": [{
            "ID": "DS-0002",
            "Title": "Image user should not be 'root'",
            "Severity": "HIGH",
        }],
    }]})
    .to_string();
    let result = planned.checked(&[exit(0, &report, "")]).unwrap();
    let found = found_in("trivy_image_config", &result.initial_diagnostics);
    assert_eq!(found.len(), 1);
    assert_eq!((&*found[0].0, &*found[0].1), ("BUILD.bazel", "DS-0002"));
    assert!(found[0].3.starts_with("image: "), "{}", found[0].3);
}
