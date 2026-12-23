use super::shard::{Out, Planned, Shard, exit};
use super::tool_case::{arguments, found_in};
use quality_result::proto::Severity;
use serde_json::json;

const TYPECHECK: Shard = Shard {
    capability: "typecheck",
    class: "",
    config: None,
    files: &[],
    id: "",
    tool_files: &[],
};

const ERL: &str = "-module(a).\n\nf() -> ok.\ng() ->\n    foo:bar(1), ok.\n";
const DIALYZER: Shard = Shard {
    class: "erlang",
    files: &[("lib/src/a.erl", ERL)],
    id: "dialyzer",
    tool_files: &[
        ("dx-dialyzer/plt/001-ext.plt", "e"),
        ("dx-dialyzer/plt/000-core.plt", "c"),
        ("dx-dialyzer/aux/0/dep.beam", "d"),
        ("dx-dialyzer/owned/0/a.beam", "a"),
    ],
    ..TYPECHECK
};
const DIALYZER_WARNED: Out = exit(
    2,
    "  Proceeding with analysis...\na.erl:3:2: Function f/0 has no local return\ndep.erl:9:1: Function x/0 has no local return\nUnknown functions:\n  foo:bar/1 (a.erl:5:5)\n",
    "",
);

const MANIFEST: &str = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: a\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: \"2\"\n";
const KUBECONFORM: Shard = Shard {
    capability: "lint",
    class: "kubernetes",
    config: Some((
        "k8s/schemas.kubeconform.json",
        r#"{"kubernetes_version":"1.31.0","skip_kinds":[],"core_dir":"schemas.kubeconform/core","crd_dir":"schemas.kubeconform/crd"}"#,
    )),
    files: &[
        ("k8s/app.yaml", MANIFEST),
        ("k8s/broken.yaml", "apiVersion: v1\nkind: [\n"),
        ("k8s/notes.yaml", "title: hi\n"),
    ],
    id: "kubeconform",
    tool_files: &[("k8s/schemas.kubeconform/core/pod-v1.json", "{}")],
};
const KUBECONFORM_INVALID: &str = r#"{"resources":[{"filename":"${scratch_json}/dx-kubeconform/docs/1.yaml","kind":"Deployment","name":"web","version":"apps/v1","status":"statusInvalid","msg":"jsonschema: does not validate with file://${scratch_json}/k8s/schemas.kubeconform/core/deployment-apps-v1.json","validationErrors":[{"path":"/spec/replicas","msg":"expected integer, but got string"}]}]}"#;

const CONTAINER_STRUCTURE_TEST: Shard = Shard {
    class: "starlark",
    files: &[("BUILD.bazel", "# images\n")],
    id: "container_structure_test",
    ..TYPECHECK
};

const BICEP_FORMAT: Shard = Shard {
    capability: "format",
    class: "bicep",
    config: Some(("cfg/bicepconfig.json", "{}")),
    files: &[(
        "infra/a.bicep",
        "param  name  string\noutput value string = name\n",
    )],
    id: "bicep",
    tool_files: &[],
};
const BICEP_FORMATTED: Out = exit(0, "param name string\noutput value string = name\n", "");
const BICEP_NO_RESULTS: &str =
    r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#;

const HADOLINT: Shard = Shard {
    capability: "lint",
    class: "dockerfile",
    config: Some(("cfg/.hadolint.yaml", "ignored:\n  - DL3008\n")),
    files: &[(
        "Dockerfile",
        "FROM ubuntu:24.04\nRUN curl -s https://example.com/x | sh\n",
    )],
    id: "hadolint",
    tool_files: &[],
};

fn listed_beams(planned: &Planned) -> Vec<String> {
    let args = arguments(planned.check());
    let [.., flag, list] = args.as_slice() else {
        panic!("{args:?}");
    };
    assert_eq!(flag, "--input_list_file");
    assert!(!args.iter().any(|arg| arg == "--"), "{args:?}");
    planned
        .check()
        .make_files
        .iter()
        .find(|file| file.0.replace('\\', "/") == *list)
        .unwrap()
        .1
        .lines()
        .map(|line| line.replace('\\', "/"))
        .collect()
}

fn places(planned: &Planned, outs: &[Out]) -> Vec<(String, String)> {
    let result = planned.checked(outs).unwrap();
    found_in(&planned.plan.stages[0].tool, &result.initial_diagnostics)
        .into_iter()
        .map(|found| (found.0, found.1))
        .collect()
}

fn pairs(wanted: &[(&str, &str)]) -> Vec<(String, String)> {
    wanted
        .iter()
        .map(|&(path, rule)| (path.to_owned(), rule.to_owned()))
        .collect()
}

#[test]
fn dialyzer_reports_the_owned_beams_it_lists_against_the_sorted_plts() {
    let planned = DIALYZER.planned();
    let args = arguments(planned.check());
    let plts = args.iter().position(|arg| arg == "--plts").unwrap();
    assert_eq!(
        args[plts + 1..plts + 4],
        [
            "${scratch}/dx-dialyzer/plt/000-core.plt",
            "${scratch}/dx-dialyzer/plt/001-ext.plt",
            "--no_check_plt",
        ]
    );
    assert_eq!(
        listed_beams(&planned),
        [
            "${scratch}/dx-dialyzer/owned/0/a.beam",
            "${scratch}/dx-dialyzer/aux/0/dep.beam",
        ]
    );
    assert_eq!(planned.plan.stages[0].fix, None);
    assert_eq!(
        places(&planned, &[DIALYZER_WARNED]),
        pairs(&[
            ("lib/src/a.erl", "no_return"),
            ("lib/src/a.erl", "unknown_function"),
        ])
    );
}

#[test]
fn dialyzer_puts_a_shared_base_name_on_the_first_sorted_source() {
    let planned = Shard {
        files: &[("z/src/a.erl", ERL), ("b/src/a.erl", ERL)],
        ..DIALYZER
    }
    .planned();
    assert_eq!(
        places(&planned, &[DIALYZER_WARNED]),
        pairs(&[
            ("b/src/a.erl", "no_return"),
            ("b/src/a.erl", "unknown_function"),
        ])
    );
}

#[test]
fn dialyzer_reports_each_elixir_source_by_its_whole_path() {
    let planned = Shard {
        class: "elixir",
        files: &[
            (
                "pkg/lib/a/w.ex",
                "defmodule A do\n\n\n  def g, do: 1\nend\n",
            ),
            ("pkg/lib/b/w.ex", "defmodule B do\n\n  def f, do: 1\nend\n"),
        ],
        tool_files: &[
            ("dx-dialyzer/plt/000-core.plt", "c"),
            ("dx-dialyzer/pa/elixir_erl.beam", "p"),
            ("dx-dialyzer/owned/0/ebin/Elixir.A.beam", "a"),
            ("dx-dialyzer/owned/0/ebin/a.app", "app"),
            ("dx-dialyzer/owned/0/ebin/Elixir.B.beam", "b"),
        ],
        ..DIALYZER
    }
    .planned();
    let args = arguments(planned.check());
    let code_path = args.iter().position(|arg| arg == "-pa").unwrap();
    assert_eq!(args[code_path + 1], "${scratch}/dx-dialyzer/pa");
    assert!(args.iter().any(|arg| arg == "--fullpath"), "{args:?}");
    assert_eq!(
        listed_beams(&planned),
        [
            "${scratch}/dx-dialyzer/owned/0/ebin/Elixir.A.beam",
            "${scratch}/dx-dialyzer/owned/0/ebin/Elixir.B.beam",
        ]
    );
    assert_eq!(
        places(
            &planned,
            &[exit(
                2,
                "  Proceeding with analysis...\n/sandbox/pkg/lib/b/w.ex:3:2: Function f/0 has no local return\npkg/lib/a/w.ex:4:1: Function g/0 has no local return\n",
                "",
            )]
        ),
        pairs(&[
            ("pkg/lib/a/w.ex", "no_return"),
            ("pkg/lib/b/w.ex", "no_return"),
        ])
    );
}

#[test]
fn dialyzer_does_not_run_for_an_app_without_beams() {
    let planned = Shard {
        class: "elixir",
        files: &[("lib/a.ex", "x\n")],
        tool_files: &[
            ("dx-dialyzer/plt/000-core.plt", "c"),
            ("dx-dialyzer/owned/0/ebin/a.app", "app"),
        ],
        ..DIALYZER
    }
    .planned();
    assert_eq!(planned.plan.stages[0].checks, []);
    assert_eq!(places(&planned, &[]), []);
}

#[test]
fn kubeconform_validates_each_document_of_every_manifest_in_one_run() {
    let planned = KUBECONFORM.planned();
    let documents = &planned.check().make_files;
    let bodies: Vec<&str> = documents.iter().map(|file| file.1.as_str()).collect();
    let (pod, deployment) = MANIFEST.split_once("---\n").unwrap();
    assert_eq!(
        bodies.iter().map(|body| body.trim()).collect::<Vec<_>>(),
        [pod.trim(), deployment.trim()]
    );
    assert_eq!(
        arguments(planned.check()),
        [
            "-output",
            "json",
            "-summary=false",
            "-kubernetes-version",
            "1.31.0",
            "-strict",
            "-schema-location",
            "${scratch}/k8s/schemas.kubeconform/core/{{.ResourceKind}}{{.KindSuffix}}.json",
            "-schema-location",
            "${scratch}/k8s/schemas.kubeconform/crd/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json",
            "${scratch}/dx-kubeconform/docs/0.yaml",
            "${scratch}/dx-kubeconform/docs/1.yaml",
        ]
    );
    assert_eq!(planned.plan.stages[0].fix, None);

    let outs = [exit(1, KUBECONFORM_INVALID, "")];
    assert_eq!(
        places(&planned, &outs),
        pairs(&[
            ("k8s/app.yaml", "invalid"),
            ("k8s/broken.yaml", "dx/kubernetes-syntax"),
            ("k8s/notes.yaml", "dx/kubernetes-not-manifest"),
        ])
    );
    let invalid = &planned.checked(&outs).unwrap().initial_diagnostics[0];
    assert_eq!(
        invalid.start_byte,
        MANIFEST
            .find("replicas")
            .map(|at| u64::try_from(at).unwrap())
    );
    assert!(!invalid.message.contains("file://"), "{}", invalid.message);
}

#[test]
fn kubeconform_is_clean_only_when_its_report_and_its_exit_agree() {
    let planned = Shard {
        files: &[("k8s/app.yaml", MANIFEST)],
        ..KUBECONFORM
    }
    .planned();
    assert_eq!(places(&planned, &[exit(0, r#"{"resources":[]}"#, "")]), []);
    let _error = planned
        .checked(&[exit(0, KUBECONFORM_INVALID, "")])
        .unwrap_err();
}

#[test]
fn container_structure_test_reports_failed_tests_on_the_build_file() {
    let planned = CONTAINER_STRUCTURE_TEST.planned_with(|_, doc| {
        doc["tools"]["container_structure_test"]["args"] = json!(["image", "tests/test.yaml"]);
    });
    let check = planned.check();
    let [(layout, archive)] = check.make_archives.as_slice() else {
        panic!("{:?}", check.make_archives);
    };
    let [(source, config)] = check.make_copies.as_slice() else {
        panic!("{:?}", check.make_copies);
    };
    assert_eq!(layout.replace('\\', "/"), "${execroot}/image");
    assert_eq!(source.replace('\\', "/"), "${execroot}/tests/test.yaml");
    for wanted in [
        ["--driver", "tar"],
        ["--image", archive],
        ["--config", config],
    ] {
        assert!(
            check.argv.windows(2).any(|pair| pair == wanted),
            "{wanted:?}: {:?}",
            check.argv
        );
    }
    let result = planned
        .checked(&[exit(
            1,
            r#"{"Pass":0,"Fail":1,"Total":1,"Results":[{"Name":"Metadata Test","Pass":false,"Errors":["Image config entrypoint [/app/hello] does not match expected value: [/x]"]}]}"#,
            "",
        )])
        .unwrap();
    assert_eq!(
        found_in("container_structure_test", &result.initial_diagnostics),
        [(
            "BUILD.bazel".to_owned(),
            "Metadata Test".to_owned(),
            i32::from(Severity::Error),
            "image: Metadata Test: Image config entrypoint [/app/hello] does not match expected value: [/x]".to_owned(),
        )]
    );
}

#[test]
fn bicep_format_compares_the_printed_file_and_rewrites_it() {
    let planned = BICEP_FORMAT.planned();
    let steps: Vec<Vec<String>> = planned.plan.stages[0]
        .checks
        .iter()
        .map(|step| arguments(&step.command))
        .collect();
    assert_eq!(
        steps,
        [
            vec!["format", "--newline-kind", "LF", "--stdout", "${files}"],
            vec![
                "lint",
                "--no-restore",
                "--diagnostics-format",
                "sarif",
                "${files}"
            ],
        ]
    );
    assert_eq!(
        arguments(&planned.fix().command),
        ["format", "--newline-kind", "LF", "${files}"]
    );
    let runs = [BICEP_FORMATTED, exit(0, BICEP_NO_RESULTS, "")];
    let fixed = planned
        .settled(
            &runs,
            &[(
                "infra/a.bicep",
                "param name string\noutput value string = name\n",
            )],
            &runs,
        )
        .unwrap();
    assert_eq!(fixed.initial_diagnostics.len(), 1);
    assert_eq!(fixed.initial_diagnostics[0].path, "infra/a.bicep");
    assert_eq!(fixed.terminal_diagnostics, []);
}

#[test]
fn bicep_format_fails_on_a_syntax_error_but_not_on_other_lint_errors() {
    let planned = Shard {
        files: &[("infra/a.bicep", "param name string = \n")],
        ..BICEP_FORMAT
    }
    .planned();
    let printed = exit(0, "param name string = \n", "");
    let error = planned
        .checked(&[
            printed,
            exit(
                1,
                r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[{"ruleId":"BCP009","level":"error","message":{"text":"Expected a literal value"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file://${scratch_json}/infra/a.bicep"},"region":{"startLine":1,"charOffset":20}}}]}],"columnKind":"utf16CodeUnits"}]}"#,
                "",
            ),
        ])
        .unwrap_err();
    assert!(
        error.contains("infra/a.bicep:1:20 does not parse"),
        "{error}"
    );
    assert_eq!(
        places(
            &planned,
            &[
                printed,
                exit(
                    1,
                    r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[{"ruleId":"BCP190","level":"error","message":{"text":"The module is not valid: has not been restored"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file://${scratch_json}/infra/a.bicep"},"region":{"startLine":1,"charOffset":10}}}]}],"columnKind":"utf16CodeUnits"}]}"#,
                    "",
                ),
            ]
        ),
        []
    );
    for outs in [
        [printed, exit(1, BICEP_NO_RESULTS, "")],
        [exit(1, "", ""), exit(0, BICEP_NO_RESULTS, "")],
    ] {
        let _error = planned.checked(&outs).unwrap_err();
    }
}

#[test]
fn hadolint_also_runs_the_dockerfile_guard() {
    let planned = HADOLINT.planned();
    let result = planned
        .checked(&[exit(
            1,
            r#"[{"code":"DL4006","column":1,"file":"${scratch_json}/Dockerfile","level":"warning","line":2,"message":"Set the SHELL option"}]"#,
            "",
        )])
        .unwrap();
    let found: Vec<(&str, &str, i32)> = result
        .initial_diagnostics
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str(), item.severity))
        .collect();
    let guard = (
        "Dockerfile",
        "guard/unpinned_image",
        i32::from(Severity::Error),
    );
    assert_eq!(
        found,
        [guard, ("Dockerfile", "DL4006", i32::from(Severity::Error))]
    );
    assert_eq!(
        places(&planned, &[exit(0, "[]", "")]),
        pairs(&[(guard.0, guard.1)])
    );
}
