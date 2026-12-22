use super::super::real_fixtures::*;
use super::super::*;
use super::shared::{fake_check, ok_output, read_text};
use quality_result::proto::Diagnostic;

fn trivy_config_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    fake_check(
        argv[argv.len() - 2] == "--",
        "trivy argv must separate the file with --",
    )?;
    fake_check(argv[1] == "config", "trivy must run config")?;
    let body = std::fs::read_to_string(&file)?;
    let misconfigurations = if body.contains("USER ") {
        Vec::new()
    } else {
        vec![serde_json::json!({
            "ID": "DS-0002",
            "Title": "Image user should not be 'root'",
            "Severity": "HIGH",
            "CauseMetadata": {"StartLine": 1, "EndLine": 1},
        })]
    };
    let target = Path::new(&file)
        .file_name()
        .ok_or_else(|| io::Error::other("trivy got a file without a name"))?
        .to_string_lossy();
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{"Target": target, "Misconfigurations": misconfigurations}],
    });
    Ok(ChildOutput {
        code: Some(0),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn trivy_config_reports_a_dockerfile_without_a_user() {
    let backend = backend_for("trivy_config", plain_tool(), trivy_config_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("Dockerfile", "FROM scratch\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "trivy_config");
    assert_eq!(findings[0].rule_id, "DS-0002");
    assert_eq!(findings[0].path, "Dockerfile");
    assert_eq!(
        backend
            .diagnose(
                "trivy_config",
                "lint",
                &single("Dockerfile", "FROM scratch\nUSER 1000\n")
            )
            .expect("diagnosed"),
        []
    );
}

#[test]
fn trivy_config_lands_a_nested_file_finding_on_its_staged_path() {
    let backend = backend_for("trivy_config", plain_tool(), trivy_config_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("app/Dockerfile", "FROM scratch\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "app/Dockerfile");
}

fn chart_report(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    target: &str,
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let dir = last_file(argv);
    fake_check(
        Path::new(&dir).ends_with("chart"),
        "trivy scans the chart directory",
    )?;
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{"Target": target, "Misconfigurations": [{
            "ID": "KSV-0017",
            "Title": "Privileged",
            "Severity": "HIGH",
            "CauseMetadata": {"StartLine": 8, "EndLine": 9},
        }]}],
    });
    Ok(ChildOutput {
        code: Some(0),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

fn trivy_chart_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    chart_report(argv, env, "templates/pod.yaml")
}

fn trivy_subchart_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    chart_report(argv, env, "charts/dep/templates/pod.yaml")
}

fn chart_findings(tool: Spawn, path: &str) -> Result<Vec<Diagnostic>, RunnerError> {
    let chart = RealTool {
        tool_files: vec![(
            "dx-helm/context.json".to_owned(),
            br#"{"chart_root":"chart","schema_version":1}"#.to_vec(),
        )],
        ..plain_tool()
    };
    backend_for("trivy_config", chart, tool).diagnose(
        "trivy_config",
        "lint",
        &single(path, "kind: Pod\n"),
    )
}

#[test]
fn trivy_config_scans_a_helm_chart_directory() {
    let findings = chart_findings(trivy_chart_tool, "chart/templates/pod.yaml").expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "KSV-0017");
    assert_eq!(findings[0].path, "chart/templates/pod.yaml");
}

#[test]
fn trivy_config_reports_a_subchart_finding_on_chart_yaml() {
    let findings = chart_findings(trivy_subchart_tool, "chart/Chart.yaml").expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "KSV-0017");
    assert_eq!(findings[0].path, "chart/Chart.yaml");
    assert_eq!(findings[0].start_byte, Some(0));
    assert!(
        findings[0]
            .message
            .contains("charts/dep/templates/pod.yaml"),
        "{}",
        findings[0].message
    );
}

#[test]
fn trivy_config_refuses_a_chart_file_it_was_not_given() {
    let err = chart_findings(trivy_chart_tool, "chart/Chart.yaml").expect_err("unknown file");
    assert!(err.to_string().contains("templates/pod.yaml"), "{err}");
}

fn without_path_tools(env: &[(OsString, OsString)]) -> io::Result<Vec<(OsString, OsString)>> {
    let (path, rest): (Vec<_>, Vec<_>) = env
        .iter()
        .cloned()
        .partition(|pair| pair.0.eq_ignore_ascii_case("PATH"));
    fake_check(
        path.len() == 1 && Path::new(&path[0].1).ends_with(wrapper::PATH_TOOLS_DIR),
        "PATH holds only the path tools",
    )?;
    Ok(rest)
}

fn trivy_bicep_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let rest = without_path_tools(env)?;
    if argv[1] == "build" {
        assert_hermetic_scratch_home(&rest);
        let template = serde_json::json!({
            "languageVersion": "2.0",
            "resources": {"account": {"type": "Microsoft.Storage/storageAccounts"}},
        });
        return ok_output(0, template.to_string());
    }
    assert_hermetic(&rest);
    let template = read_text(Path::new(&last_file(argv)));
    let document: serde_json::Value = serde_json::from_str(&template)?;
    let misconfigurations = if document["resources"].is_array() {
        vec![serde_json::json!({
            "ID": "AZU-0008",
            "Title": "Insecure transfer",
            "Severity": "HIGH",
            "CauseMetadata": {"StartLine": 9, "EndLine": 12},
        })]
    } else {
        Vec::new()
    };
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{"Target": "0.json", "Misconfigurations": misconfigurations}],
    });
    ok_output(0, report.to_string())
}

#[test]
fn trivy_config_reports_a_symbolic_name_template_on_its_bicep_file() {
    let tool = RealTool {
        path_tools: vec![PathTool {
            args: Vec::new(),
            binary: PathBuf::from("/fake/bin/bicep"),
            name: "bicep".to_owned(),
        }],
        ..plain_tool()
    };
    let backend = backend_for("trivy_config", tool, trivy_bicep_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("infra/a.bicep", "module echo 'b.bicep' = {}\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "AZU-0008");
    assert_eq!(findings[0].path, "infra/a.bicep");
}

fn trivy_terraform_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(&without_path_tools(env)?);
    let done = |code: i32, stdout: String| ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    };
    if argv.get(1).is_some_and(|arg| arg == "terraform_preflight") {
        fake_check(argv[2] == "file", "preflight reads the listed files")?;
        let mut problems = Vec::new();
        for path in &argv[4..] {
            if std::fs::read_to_string(path)?.contains("git::") {
                let problem = serde_json::json!({
                    "file": path.to_string_lossy(),
                    "line": 4,
                    "column": 3,
                    "message": "remote module source",
                });
                problems.push(problem.to_string());
            }
        }
        return Ok(done(i32::from(!problems.is_empty()), problems.join("\n")));
    }
    let dir = PathBuf::from(last_file(argv));
    fake_check(dir.is_dir(), "trivy scans the module directory")?;
    let text = std::fs::read_to_string(dir.join("main.tf"))?;
    let results = text
        .lines()
        .find_map(|line| line.strip_prefix("# results "))
        .unwrap_or("[]");
    Ok(done(0, format!(r#"{{"Results":{results}}}"#)))
}

fn terraform_result(target: &str, line: u32, occurrences: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({"Target": target, "Misconfigurations": [{
        "ID": "AWS-0092",
        "Title": "Public ACL",
        "Severity": "HIGH",
        "CauseMetadata": {"StartLine": line, "EndLine": line, "Occurrences": occurrences},
    }]})
}

fn module_call(name: &str, file: &str, line: u32) -> serde_json::Value {
    serde_json::json!({
        "Resource": name,
        "Filename": file,
        "Location": {"StartLine": line, "EndLine": line + 2},
    })
}

fn root_module(results: &[serde_json::Value]) -> String {
    format!(
        "# results {}\n# two\n# three\n# four\n# five\n",
        serde_json::Value::from(results.to_vec())
    )
}

fn terraform_findings(
    results: &[serde_json::Value],
    owned: &[(&str, &str)],
    modules: &[(&str, &str)],
) -> Result<Vec<Diagnostic>, RunnerError> {
    module_findings("app/main.tf", results, owned, modules)
}

fn module_findings(
    root: &str,
    results: &[serde_json::Value],
    owned: &[(&str, &str)],
    modules: &[(&str, &str)],
) -> Result<Vec<Diagnostic>, RunnerError> {
    let texts = |entries: &[(&str, &str)]| -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|&(path, text)| (path.to_owned(), text.to_owned()))
            .collect()
    };
    let mut files = texts(owned);
    let _unused = files.insert(root.to_owned(), root_module(results));
    let mut tool = plain_tool();
    tool.path_tools = vec![PathTool {
        args: vec!["terraform_preflight".to_owned()],
        binary: PathBuf::from("dx"),
        name: "terraform_preflight".to_owned(),
    }];
    backend_for("trivy_config", tool, trivy_terraform_tool).diagnose_with_resolve(
        "trivy_config",
        "lint",
        &files,
        &BTreeMap::new(),
        &texts(modules),
    )
}

#[test]
fn trivy_config_scans_a_terraform_module_as_a_whole() {
    let results = [terraform_result("vars.tf", 2, &serde_json::json!([]))];
    let findings =
        terraform_findings(&results, &[("app/vars.tf", "# one\n# two\n")], &[]).expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].path, "app/vars.tf");
    assert_eq!(findings[0].start_byte, Some(6));
}

#[test]
fn trivy_config_reports_a_dependency_module_finding_on_the_module_call() {
    let calls = serde_json::json!([
        module_call("aws_s3_bucket_acl.b", "../bucket/main.tf", 1),
        module_call("module.inner", "../bucket/main.tf", 1),
        module_call("module.site", "main.tf", 3),
    ]);
    let results = [
        terraform_result("../bucket/main.tf", 7, &calls),
        terraform_result("../bucket/main.tf", 7, &calls),
    ];
    let modules = [("bucket/main.tf", "# bucket\n")];
    let findings = terraform_findings(&results, &[], &modules).expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].path, "app/main.tf");
    assert!(
        findings[0].message.contains("bucket/main.tf:7"),
        "{}",
        findings[0].message
    );
    let called = root_module(&results).find("# three").expect("line 3");
    assert_eq!(findings[0].start_byte, u64::try_from(called).ok());
}

#[test]
fn trivy_config_reports_an_owned_module_finding_once_in_the_module() {
    let called = |line| {
        let calls = serde_json::json!([module_call("module.sub", "main.tf", line)]);
        terraform_result("sub/main.tf", 1, &calls)
    };
    let owned = [("app/sub/main.tf", "# sub\n")];
    let findings = terraform_findings(&[called(2), called(3)], &owned, &[]).expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].path, "app/sub/main.tf");
}

#[test]
fn trivy_config_leaves_an_uncalled_dependency_module_to_its_own_target() {
    let results = [terraform_result("sub/main.tf", 1, &serde_json::json!([]))];
    let modules = [("app/sub/main.tf", "# sub\n")];
    let findings = terraform_findings(&results, &[], &modules).expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn trivy_config_reports_a_result_without_a_file_on_the_first_owned_file() {
    let results = [terraform_result("", 1, &serde_json::json!([]))];
    let owned = [("app/sub/main.tf", "# sub\n")];
    let findings = terraform_findings(&results, &owned, &[]).expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "app/main.tf");
    assert_eq!(findings[0].start_byte, Some(0));
    assert_eq!(
        findings[0].message,
        "Public ACL (Trivy names no file in app)"
    );
    let at_root =
        module_findings("main.tf", &results, &[("vars.tf", "# vars\n")], &[]).expect("diagnosed");
    assert_eq!(at_root[0].path, "main.tf");
    assert_eq!(
        at_root[0].message,
        "Public ACL (Trivy names no file in the workspace root)"
    );
    let alone = terraform_findings(&results, &[], &[]).expect("diagnosed");
    assert_eq!(alone[0].message, "Public ACL");
}

#[test]
fn trivy_config_refuses_a_dependency_finding_whose_call_has_no_resource() {
    let calls = serde_json::json!([
        module_call("aws_s3_bucket_acl.b", "../bucket/main.tf", 1),
        {"Filename": "main.tf", "Location": {"StartLine": 3, "EndLine": 5}},
    ]);
    let modules = [("bucket/main.tf", "# bucket\n")];
    let dependency = [terraform_result("../bucket/main.tf", 7, &calls)];
    let err = terraform_findings(&dependency, &[], &modules).expect_err("no resource");
    assert!(err.to_string().contains("missing Resource"), "{err}");
    let mut named = calls.as_array().expect("calls").clone();
    named.insert(0, module_call("module.site", "main.tf", 3));
    let called = [terraform_result("../bucket/main.tf", 7, &named.into())];
    let on_call = terraform_findings(&called, &[], &modules).expect("diagnosed");
    assert_eq!(on_call.len(), 1, "{on_call:?}");
    assert_eq!(on_call[0].path, "app/main.tf");
    let own = [terraform_result("main.tf", 3, &calls)];
    let findings = terraform_findings(&own, &[], &modules).expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
}

#[test]
fn trivy_config_refuses_a_terraform_file_it_was_not_given() {
    let results = [terraform_result(
        "../bucket/main.tf",
        1,
        &serde_json::json!([]),
    )];
    let err = terraform_findings(&results, &[], &[]).expect_err("unknown file");
    assert!(err.to_string().contains("bucket/main.tf"), "{err}");
}

#[test]
fn trivy_config_reports_a_remote_source_below_the_module_instead_of_scanning() {
    let results = [terraform_result("main.tf", 1, &serde_json::json!([]))];
    let remote = "# one\n# two\nmodule \"x\" {\n  source = \"git::https://example.com/x\"\n}\n";
    let owned = [("app/sub/main.tf", remote)];
    let findings = terraform_findings(&results, &owned, &[]).expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].path, "app/sub/main.tf");
    let from_dep = terraform_findings(&results, &[], &owned).expect("diagnosed");
    assert_eq!(from_dep.len(), 1, "{from_dep:?}");
    assert_eq!(from_dep[0].path, "app/main.tf");
    assert!(
        from_dep[0].message.contains("app/sub/main.tf:4"),
        "{}",
        from_dep[0].message
    );
}

fn trivy_image_config_tool(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    assert_eq!(argv[1], "image");
    assert!(argv.contains(&OsString::from("--offline-scan")));
    let layout = argv.last().expect("layout").to_string_lossy().into_owned();
    assert!(!Path::new(&layout).is_absolute(), "{layout}");
    assert!(cwd.join(&layout).join("oci-layout").is_file(), "{layout}");
    let path = argv
        .iter()
        .skip_while(|arg| *arg != "--ignorefile")
        .nth(1)
        .expect("ignorefile path");
    let ignored = read_text(&cwd.join(path));
    let misconfigurations: Vec<_> = [
        ("DS-0002", "Image user should not be 'root'", "HIGH"),
        ("DS-0026", "No HEALTHCHECK defined", "LOW"),
    ]
    .into_iter()
    .filter(|check| !ignored.lines().any(|line| line == check.0))
    .map(|check| serde_json::json!({"ID": check.0, "Title": check.1, "Severity": check.2}))
    .collect();
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{
            "Target": layout,
            "Class": "config",
            "Misconfigurations": misconfigurations,
        }],
    });
    Ok(ChildOutput {
        code: Some(0),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn trivy_image_config_reports_the_image_on_the_build_file() {
    let layout = dx_test_scratch::tempdir("dx-quality-");
    let image = layout.path().join("image");
    std::fs::create_dir_all(image.join("blobs/sha256")).expect("blobs");
    std::fs::write(image.join("oci-layout"), "{}").expect("marker");
    let blob = layout.path().join("real-blob");
    std::fs::write(&blob, "layer").expect("blob");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&blob, image.join("blobs/sha256/abc")).expect("symlink");
    let tool = RealTool {
        args: vec![image.to_string_lossy().into_owned()],
        ..plain_tool()
    };
    let backend = backend_for("trivy_image_config", tool, trivy_image_config_tool);
    let findings = backend
        .diagnose(
            "trivy_image_config",
            "lint",
            &single("BUILD.bazel", "# images\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "trivy_image_config");
    assert_eq!(findings[0].rule_id, "DS-0002");
    assert_eq!(findings[0].path, "BUILD.bazel");
    assert!(findings[0].message.starts_with("image: "));
}

#[test]
fn trivy_image_config_needs_the_layout() {
    let backend = backend_for("trivy_image_config", plain_tool(), trivy_image_config_tool);
    let _unused_70 = backend
        .diagnose(
            "trivy_image_config",
            "lint",
            &single("BUILD.bazel", "# images\n"),
        )
        .expect_err("diagnosis is an error");
}
