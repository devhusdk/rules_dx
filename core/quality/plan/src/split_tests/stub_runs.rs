use super::fixtures::{
    Fixture, Request, RequestDoc, Tool, check_argv, edited, parsed, planned_from, tool_request,
};
use super::plan_parse::bind_config;
use super::routes::COMPILE_SOURCE;
use super::tool_case::{Found, found_in, wanted};
use crate::entry::SourcePaths;
use crate::split::tool_paths;
use quality_exec::schema::{Capture, Plan};
use quality_preflight::terraform_preflight::PATH_TOOL;
use quality_request::request::RequestTool;
use quality_result::proto::{QualityResult, Severity};
use serde_json::json;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn helm_chart_request(chart_yaml: &str, kubeconform: &str) -> Request {
    let chart = Tool {
        class: "helm",
        file: "charts/app/Chart.yaml",
        id: "helm",
    };
    let (dir, root, request) = tool_request(&chart, "lint", chart_yaml);
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    };
    let helm = stub_binary(&root, "helm");
    let kube = stub_binary(&root, kubeconform);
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

fn executed(
    dir: dx_test_scratch::TempDir,
    root: PathBuf,
    request: RequestDoc,
) -> (QualityResult, Plan) {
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
    (parsed(&fixture, &ran).unwrap(), planned)
}

fn helm_result(chart_yaml: &str, kubeconform: &str) -> (QualityResult, Plan) {
    let (dir, root, request) = helm_chart_request(chart_yaml, kubeconform);
    executed(dir, root, request)
}

const CHART_YAML: &str = "name: renamed\nversion: 0.1.0\n";

#[test]
fn helm_plans_only_lint_for_a_library_chart() {
    let library = format!("{CHART_YAML}type: library\n");
    let (result, planned) = helm_result(&library, "kubeconform-invalid");
    assert_eq!(planned.stages[0].checks.len(), 1);
    assert_eq!(result.initial_diagnostics, []);
}

#[test]
fn helm_checks_the_documents_exec_splits_from_the_template_output() {
    let (result, planned) = helm_result(CHART_YAML, "kubeconform-invalid");
    let steps = &planned.stages[0].checks;
    assert_eq!(steps.len(), 3, "lint, template and the document check");
    assert!(steps[1].stdout_to.is_some(), "the template output is kept");
    assert!(
        steps[2].if_ok && steps[2].rendered.is_some(),
        "{:?}",
        steps[2]
    );
    assert_found(
        &result,
        "helm",
        &[
            (
                "charts/app/Chart.yaml",
                "invalid",
                Severity::Error,
                "rendered charts/sub/templates/x.yaml: /spec/replicas: expected integer, but got string",
            ),
            (
                "charts/app/templates/deploy.yaml",
                "invalid",
                Severity::Error,
                "/spec/replicas: expected integer, but got string",
            ),
        ],
    );
    let (clean, _) = helm_result(CHART_YAML, "kubeconform-clean");
    assert_eq!(clean.initial_diagnostics, []);
}

fn stub_binary(root: &Path, mode: &str) -> PathBuf {
    let dir = root.join("bin");
    fs::create_dir_all(&dir).unwrap();
    dx_testing::stub_tool(&dir, mode)
}

fn assert_found(result: &QualityResult, id: &str, found: &[Found]) {
    assert_eq!(found_in(id, &result.initial_diagnostics), wanted(found));
    assert_eq!(found_in(id, &result.terminal_diagnostics), wanted(found));
}

#[test]
fn opa_typecheck_reports_what_it_prints_to_stderr() {
    let opa = Tool {
        class: "rego",
        file: "policy/a.rego",
        id: "opa",
    };
    let (dir, root, request) = tool_request(&opa, "typecheck", COMPILE_SOURCE);
    let binary = stub_binary(&root, "opa");
    edited(&request, |doc| {
        doc["tools"]["opa"]["binary"] = json!(binary.to_str().unwrap());
    });
    let (result, planned) = executed(dir, root, request);
    let argv = check_argv(&planned);
    assert_eq!(argv.get(1).map(String::as_str), Some("check"), "{argv:?}");
    assert_found(
        &result,
        "opa",
        &[(
            "policy/a.rego",
            "rego_type_error",
            Severity::Error,
            "undefined function data.lib.nope",
        )],
    );
}

#[test]
fn graphql_eslint_typecheck_passes_the_typecheck_flag() {
    let graphql = Tool {
        class: "graphql",
        file: "api/a.graphql",
        id: "graphql_eslint",
    };
    let (dir, root, request) = tool_request(&graphql, "typecheck", COMPILE_SOURCE);
    bind_config(&root, &request, "graphql_eslint");
    let binary = stub_binary(&root, "graphql-eslint");
    edited(&request, |doc| {
        doc["tools"]["graphql_eslint"]["binary"] = json!(binary.to_str().unwrap());
    });
    let (result, planned) = executed(dir, root, request);
    let argv = check_argv(&planned);
    assert!(argv.iter().any(|arg| arg == "--typecheck"), "{argv:?}");
    assert_found(
        &result,
        "graphql_eslint",
        &[(
            "api/a.graphql",
            "@graphql-eslint/fields-on-correct-type",
            Severity::Error,
            "Cannot query field",
        )],
    );
}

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

#[test]
fn terraform_typecheck_validates_each_module_after_its_preflight() {
    let terraform = Tool {
        class: "terraform",
        file: "mod/main.tf",
        id: "terraform",
    };
    let (dir, root, request) = tool_request(&terraform, "typecheck", COMPILE_SOURCE);
    let binary = stub_binary(&root, "terraform");
    let preflight = stub_binary(&root, "succeed");
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["terraform"];
        entry["binary"] = json!(binary.to_str().unwrap());
        entry["path_tools"] = json!([{
            "name": PATH_TOOL,
            "binary": preflight.to_str().unwrap(),
        }]);
    });
    let (result, planned) = executed(dir, root, request);
    let steps = &planned.stages[0].checks;
    assert_eq!(steps.len(), 3, "preflight, init and validate");
    assert_found(
        &result,
        "terraform",
        &[(
            "mod/main.tf",
            "validate",
            Severity::Error,
            "Unsupported argument: bad",
        )],
    );
}

#[test]
fn dialyzer_analyses_the_staged_beams() {
    let dialyzer = Tool {
        class: "erlang",
        file: "src/a.erl",
        id: "dialyzer",
    };
    let (dir, root, request) = tool_request(&dialyzer, "typecheck", COMPILE_SOURCE);
    let binary = stub_binary(&root, "dialyzer");
    let beam = root.join("a.beam");
    fs::write(&beam, "").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["dialyzer"];
        entry["binary"] = json!(binary.to_str().unwrap());
        entry["files"] =
            json!([{"mirror_rel": "dx-dialyzer/owned/a.beam", "exec": beam.to_str().unwrap()}]);
    });
    let (result, planned) = executed(dir, root, request);
    assert_eq!(planned.stages[0].checks.len(), 1);
    assert_found(
        &result,
        "dialyzer",
        &[(
            "src/a.erl",
            "no_return",
            Severity::Error,
            "Function f/0 has no local return",
        )],
    );
}

#[test]
fn dialyzer_plans_the_beams_inside_an_owned_directory() {
    let dialyzer = Tool {
        class: "erlang",
        file: "src/a.erl",
        id: "dialyzer",
    };
    let (dir, root, request) = tool_request(&dialyzer, "typecheck", COMPILE_SOURCE);
    let binary = stub_binary(&root, "dialyzer");
    let ebin = root.join("ebin");
    fs::create_dir_all(&ebin).unwrap();
    fs::write(ebin.join("a.beam"), "").unwrap();
    edited(&request, |doc| {
        let entry = &mut doc["tools"]["dialyzer"];
        entry["binary"] = json!(binary.to_str().unwrap());
        entry["files"] =
            json!([{"mirror_rel": "dx-dialyzer/owned/0/ebin", "exec": ebin.to_str().unwrap()}]);
    });
    let (result, planned) = executed(dir, root, request);
    assert_eq!(planned.stages[0].checks.len(), 1);
    assert_found(
        &result,
        "dialyzer",
        &[(
            "src/a.erl",
            "no_return",
            Severity::Error,
            "Function f/0 has no local return",
        )],
    );
}

#[test]
fn only_tools_that_read_staged_names_have_directories_expanded() {
    let root = dx_test_scratch::tempdir("split_named_files");
    let hie = root.path().join("hie");
    fs::create_dir_all(&hie).unwrap();
    fs::write(hie.join("a.hie"), "").unwrap();
    let tool = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        dll_lists: Vec::new(),
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: vec![("weeder.hie/0".to_owned(), hie.display().to_string())],
        path_tools: Vec::new(),
        name_lists: Vec::new(),
        search_lists: Vec::new(),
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
}
