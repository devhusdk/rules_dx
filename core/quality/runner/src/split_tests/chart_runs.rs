use super::shard::{CLEAN, Out, Planned, SKIPPED, Shard, Texts, commands, env_value, exit};
use super::tool_case::tool_env;
use quality_exec::schema::Command;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const DEPLOY: (&str, &str) = (
    "charts/app/templates/deploy.yaml",
    "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: {{ .Values.replicas }}\n",
);
const VALUES: (&str, &str) = ("charts/app/values.yaml", "replicas: 2\n");
const SCHEMA: (&str, &str) = ("charts/schemas.kubeconform/core/pod-v1.json", "{}");
const TOOL_FILES: Texts = &[
    SCHEMA,
    (
        "dx-helm/context.json",
        r#"{"schema_version":1,"chart_root":"charts/app","values":["charts/app/values.yaml"],"release":"rel","namespace":"ns"}"#,
    ),
];

const HELM: Shard = Shard {
    capability: "lint",
    class: "helm",
    config: Some((
        "charts/schemas.kubeconform.json",
        r#"{"kubernetes_version":"1.31.0","skip_kinds":[],"core_dir":"schemas.kubeconform/core","crd_dir":"schemas.kubeconform/crd"}"#,
    )),
    files: &[
        ("charts/app/Chart.yaml", "name: renamed\nversion: 0.1.0\n"),
        DEPLOY,
        VALUES,
    ],
    id: "helm",
    tool_files: TOOL_FILES,
};

const RENDERED: Out<'_> = exit(
    0,
    "---\n# Source: renamed/templates/deploy.yaml\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: \"2\"\n",
    "",
);
const VALID: Out<'_> = exit(0, r#"{"resources":[]}"#, "");

const WEEDER: Shard = Shard {
    capability: "lint",
    class: "haskell",
    config: None,
    files: &[(
        "pkg/Weeds.hs",
        "module Weeds (unused) where\n\n\n\nunused :: Int\nunused = 1\n",
    )],
    id: "weeder",
    tool_files: &[
        ("weeder.hie/0/App/Weeds.hie", "hie"),
        ("weeder.hie/0/Weeds.hie", "hie"),
    ],
};

fn weeder(roots: &[&str]) -> Planned {
    WEEDER.planned_with(|_, doc| doc["tools"]["weeder"]["args"] = json!(roots))
}

fn root_modules(roots: &[&str]) -> String {
    let planned = weeder(roots);
    let [(_, text)] = planned.check().make_files.as_slice() else {
        panic!("one weeder.toml: {:?}", planned.check().make_files);
    };
    let line = text.lines().find(|line| line.starts_with("root-modules"));
    line.unwrap().to_owned()
}

fn with_kubeconform(_: &Path, doc: &mut Value) {
    doc["tools"]["helm"]["path_tools"] =
        json!([{"name": "kubeconform", "binary": "external/kubeconform/kubeconform"}]);
}

fn helm(files: Texts) -> Planned {
    Shard { files, ..HELM }.planned_with(with_kubeconform)
}

fn verbs(planned: &Planned) -> Vec<String> {
    planned.steps().iter().map(|args| args[0].clone()).collect()
}

fn helm_env(command: &Command) -> Vec<(&str, String)> {
    tool_env(command)
        .into_iter()
        .filter(|pair| pair.0.starts_with("HELM_") || pair.0 == "KUBECONFIG")
        .collect()
}

#[test]
fn helm_lints_and_renders_offline_before_kubeconform_checks_the_documents() {
    let planned = helm(HELM.files);
    assert_eq!(planned.plan.stages[0].fix, None);
    assert_eq!(verbs(&planned), ["lint", "template", "-output"]);
    let steps = planned.steps();
    assert!(steps[0].contains(&"--kube-version".to_owned()));
    assert!(steps[1].contains(&"rel".to_owned()) && steps[1].contains(&"ns".to_owned()));
    for args in &steps {
        for online in [
            "dependency",
            "repo",
            "pull",
            "--dependency-update",
            "default",
        ] {
            assert!(!args.iter().any(|arg| arg == online), "{args:?}");
        }
        assert!(!args.iter().any(|arg| arg.starts_with("http")), "{args:?}");
    }
    let [lint, template, documents] = commands(&planned.plan)[..] else {
        panic!("{steps:?}");
    };
    assert_eq!(documents.argv[0], "external/kubeconform/kubeconform");
    assert_eq!(helm_env(documents), []);
    for command in [lint, template] {
        assert_eq!(command.argv[0], "external/helm/helm");
        assert_eq!(env_value(command, "HELM_NO_PLUGINS").as_deref(), Some("1"));
        for key in [
            "HELM_CACHE_HOME",
            "HELM_CONFIG_HOME",
            "HELM_DATA_HOME",
            "HELM_REPOSITORY_CONFIG",
            "HELM_REPOSITORY_CACHE",
            "HELM_REGISTRY_CONFIG",
            "HELM_PLUGINS",
            "KUBECONFIG",
        ] {
            assert!(
                env_value(command, key).is_some_and(|value| value.starts_with("${scratch}")),
                "{key}"
            );
        }
    }
}

#[test]
fn helm_renders_an_application_chart_and_only_lints_a_library() {
    let kinds: [(Texts, &[&str]); 3] = [
        (
            &[
                ("charts/app/Chart.yaml", "name: renamed\ntype: library\n"),
                DEPLOY,
                VALUES,
            ],
            &["lint"],
        ),
        (
            &[
                (
                    "charts/app/Chart.yaml",
                    "name: renamed\ntype: \"library\" # shared\n",
                ),
                DEPLOY,
                VALUES,
            ],
            &["lint"],
        ),
        (
            &[
                (
                    "charts/app/Chart.yaml",
                    "name: renamed\ntype: application\n",
                ),
                DEPLOY,
                VALUES,
            ],
            &["lint", "template", "-output"],
        ),
    ];
    for (files, wanted) in kinds {
        assert_eq!(verbs(&helm(files)), wanted, "{files:?}");
    }
}

#[test]
fn a_chart_that_does_not_render_is_reported_without_checking_documents() {
    let broken_values = "Error: failed to parse ${scratch}/charts/app/values.yaml: cannot unmarshal yaml document: error converting YAML to JSON: yaml: mapping values are not allowed in this context\n";
    let planned = helm(HELM.files);
    for (lint, template, path, message) in [
        (
            CLEAN,
            "Error: template: renamed/templates/deploy.yaml:3:7: executing \"renamed/templates/deploy.yaml\" at <.Values.a.b>: nil pointer evaluating interface {}.b\n",
            DEPLOY.0,
            "nil pointer",
        ),
        (
            exit(1, "", broken_values),
            broken_values,
            VALUES.0,
            "mapping values are not allowed",
        ),
    ] {
        let result = planned
            .checked(&[lint, exit(1, "", template), SKIPPED])
            .unwrap();
        let [found] = result.initial_diagnostics.as_slice() else {
            panic!("{result:?}");
        };
        assert_eq!(found.path, path);
        assert!(found.message.contains(message), "{}", found.message);
    }
    let clean = planned.checked(&[CLEAN, RENDERED, VALID]).unwrap();
    assert_eq!(clean.initial_diagnostics, []);
}

#[test]
fn helm_without_schemas_lints_and_renders_the_chart() {
    let planned = Shard {
        config: None,
        ..HELM
    }
    .planned();
    assert_eq!(verbs(&planned), ["lint", "template"]);
    let clean = planned.checked(&[CLEAN, RENDERED]).unwrap();
    assert_eq!(clean.initial_diagnostics, []);
    let broken = exit(
        1,
        "",
        "Error: template: renamed/templates/deploy.yaml:3:7: executing \"renamed/templates/deploy.yaml\" at <.Values.a.b>: nil pointer evaluating interface {}.b\n",
    );
    let result = planned.checked(&[CLEAN, broken]).unwrap();
    let [found] = result.initial_diagnostics.as_slice() else {
        panic!("{result:?}");
    };
    assert_eq!(found.path, DEPLOY.0);
    assert!(found.message.contains("nil pointer"), "{}", found.message);
}

#[test]
fn helm_without_all_it_needs_or_with_an_unknown_exit_is_never_clean() {
    let escaping: Texts = &[
        SCHEMA,
        (
            "dx-helm/context.json",
            r#"{"schema_version":1,"chart_root":"../app","values":["charts/app/values.yaml"],"release":"rel","namespace":"ns"}"#,
        ),
    ];
    for (shard, wanted) in [
        (
            Shard {
                tool_files: &[SCHEMA],
                ..HELM
            },
            "helm needs the chart context",
        ),
        (
            Shard {
                tool_files: escaping,
                ..HELM
            },
            "must stay inside the workspace",
        ),
    ] {
        let error = shard.refused_with(with_kubeconform);
        assert!(error.contains(wanted), "{error}");
    }
    let refused = HELM.refused();
    assert!(
        refused.contains("helm needs the kubeconform companion binary"),
        "{refused}"
    );
    let planned = helm(HELM.files);
    for (outs, wanted) in [
        (
            [exit(2, "", ""), RENDERED, VALID],
            "exited 2, not a result code",
        ),
        (
            [CLEAN, exit(1, "", "boom\n"), SKIPPED],
            "helm template failed without an Error line",
        ),
    ] {
        let error = planned.checked(&outs).unwrap_err();
        assert!(error.contains(wanted), "{error}");
    }
    let delegated = HELM.planned_with(|root, doc| {
        with_kubeconform(root, doc);
        let upstream = root.join("up.json");
        fs::write(&upstream, "{}").unwrap();
        doc["tools"]["helm"]["upstream"] = json!([upstream.to_str().unwrap()]);
    });
    let unsupported = delegated.checked(&[]).unwrap_err();
    assert!(unsupported.contains("no delegated mode"), "{unsupported}");
}

#[test]
fn weeder_reads_the_directory_of_the_staged_hie_files() {
    let planned = weeder(&["library"]);
    let args = &planned.steps()[0];
    let [.., flag, directory] = args.as_slice() else {
        panic!("{args:?}");
    };
    assert_eq!(
        [flag, directory],
        ["--hie-directory", "${scratch}/weeder.hie"]
    );
    let result = planned
        .checked(&[exit(
            228,
            "weeds-0.1-inplace: pkg/Weeds.hs:5:1: unused\n",
            "",
        )])
        .unwrap();
    let [found] = result.initial_diagnostics.as_slice() else {
        panic!("{result:?}");
    };
    assert_eq!(
        (found.path.as_str(), found.rule_id.as_str()),
        ("pkg/Weeds.hs", "unused")
    );
    let error = Shard {
        tool_files: &[],
        ..WEEDER
    }
    .refused();
    assert!(error.contains("compile replay"), "{error}");
}

#[test]
fn weeder_keeps_what_other_code_can_reach() {
    let app = r"^App\\.Weeds$";
    assert_eq!(
        root_modules(&["library"]),
        format!(r#"root-modules = ["{app}", "^Weeds$"]"#)
    );
    assert_eq!(
        root_modules(&["library", "Weeds"]),
        format!(r#"root-modules = ["{app}"]"#)
    );
    for (main, module) in [
        ("Main.main", "^Main$"),
        ("run", "^Main$"),
        ("App.Weeds.run", app),
        ("App.Weeds", app),
    ] {
        assert_eq!(
            root_modules(&["main", main]),
            format!(r#"root-modules = ["{module}"]"#),
            "{main}"
        );
    }
}

#[test]
fn a_note_on_rendered_documents_stays_out_of_a_library_chart() {
    const NOTE: &str = "kubeconform on Chart.yaml: skipped, no schemas\n";
    let dir = dx_test_scratch::tempdir("rendered_chart_note");
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    fs::write(path("note.txt"), NOTE).unwrap();
    let written = |chart: &str| {
        fs::write(path("Chart.yaml"), chart).unwrap();
        crate::split::plan_args(&[
            "--rendered-chart-note".to_owned(),
            path("Chart.yaml"),
            path("note.txt"),
            path("skips.txt"),
        ])
        .unwrap();
        fs::read_to_string(path("skips.txt")).unwrap()
    };
    assert_eq!(written("name: app\nversion: 0.1.0\n"), NOTE);
    assert_eq!(written("name: app\ntype: application\n"), NOTE);
    assert_eq!(written("name: app\ntype: library\n"), "");
}
