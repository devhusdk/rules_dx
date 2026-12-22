use super::super::real_fixtures::*;
use super::super::*;
use super::shared::{fake_check, ok_output, read_text};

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

fn trivy_chart_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let dir = last_file(argv);
    fake_check(
        Path::new(&dir).ends_with("chart"),
        "trivy scans the chart directory",
    )?;
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{"Target": "templates/pod.yaml", "Misconfigurations": [{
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

#[test]
fn trivy_config_scans_a_helm_chart_directory() {
    let tool = RealTool {
        tool_files: vec![(
            "dx-helm/context.json".to_owned(),
            br#"{"chart_root":"chart","schema_version":1}"#.to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("trivy_config", tool, trivy_chart_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("chart/templates/pod.yaml", "kind: Pod\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "KSV-0017");
    assert_eq!(findings[0].path, "chart/templates/pod.yaml");
}

fn trivy_bicep_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    if argv[1] == "build" {
        assert_hermetic_scratch_home(env);
        let template = serde_json::json!({
            "languageVersion": "2.0",
            "resources": {"account": {"type": "Microsoft.Storage/storageAccounts"}},
        });
        return ok_output(0, template.to_string());
    }
    assert_hermetic(env);
    let template = read_text(&Path::new(&last_file(argv)).join("0.json"));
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
