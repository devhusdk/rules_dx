use super::super::real_fixtures::*;
use super::super::*;
use super::common::*;
use super::shared::fake_check;

const KUBECONFORM_CONFIG_REL: &str = "k8s/schemas.kubeconform.json";
const KUBECONFORM_MANIFEST: &str = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: a\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: \"2\"\n";

static KUBECONFORM_SPAWNS: SpawnCount = SpawnCount::new();

fn kubeconform_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some(KUBECONFORM_CONFIG_REL.to_owned()),
        tool_files: vec![
            (
                KUBECONFORM_CONFIG_REL.to_owned(),
                config.as_bytes().to_vec(),
            ),
            (
                "k8s/schemas.kubeconform/core/pod-v1.json".to_owned(),
                b"{}".to_vec(),
            ),
        ],
        ..plain_tool()
    }
}

fn kubeconform_bound() -> RealTool {
    kubeconform_tool(
        r#"{"kubernetes_version":"1.31.0","skip_kinds":[],"core_dir":"schemas.kubeconform/core","crd_dir":"schemas.kubeconform/crd"}"#,
    )
}

fn kubeconform_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused_6 = KUBECONFORM_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        words[..4] == ["-output", "json", "-summary=false", "-kubernetes-version"],
        "kubeconform argv has the wrong shape",
    )?;
    fake_check(
        !words
            .iter()
            .any(|arg| arg.contains("ignore-missing-schemas")),
        "kubeconform must not ignore missing schemas",
    )?;
    let locations: Vec<&String> = words
        .iter()
        .zip(words.iter().skip(1))
        .filter(|entry| {
            let flag = &entry.0;
            *flag == "-schema-location"
        })
        .map(|(_, value)| value)
        .collect();
    fake_check(
        locations.len() == 2,
        "kubeconform must pass two schema locations",
    )?;
    let core = locations[0]
        .strip_suffix("/{{.ResourceKind}}{{.KindSuffix}}.json")
        .ok_or_else(|| io::Error::other("kubeconform core location is not a template"))?;
    fake_check(
        Path::new(core).join("pod-v1.json").is_file(),
        &format!("schemas are staged beside the config: {core}"),
    )?;
    let docs: Vec<&String> = words
        .iter()
        .filter(|arg| arg.contains("dx-kubeconform"))
        .collect();
    fake_check(!docs.is_empty(), "kubeconform got no documents")?;
    let mut resources = Vec::new();
    for doc in docs {
        let body = std::fs::read_to_string(doc)?;
        fake_check(
            !body.contains("\n---"),
            &format!("one document per file: {body:?}"),
        )?;
        if body.contains("replicas: \"2\"") {
            resources.push(serde_json::json!({
                "filename": doc,
                "kind": "Deployment",
                "name": "web",
                "version": "apps/v1",
                "status": "statusInvalid",
                "msg": format!("jsonschema: does not validate with file://{core}/deployment-apps-v1.json"),
                "validationErrors": [{"path": "/spec/replicas", "msg": "expected integer, but got string"}],
            }));
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!resources.is_empty())),
        stdout: serde_json::json!({ "resources": resources })
            .to_string()
            .into_bytes(),
        stderr: Vec::new(),
    })
}

fn kubeconform_exit_zero_with_failures(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let mut out = kubeconform_fake(argv, cwd, env)?;
    out.code = Some(0);
    Ok(out)
}

#[test]
fn kubeconform_validates_every_document_in_one_run() {
    let backend = backend_for("kubeconform", kubeconform_bound(), kubeconform_fake);
    let mut files = single("k8s/app.yaml", KUBECONFORM_MANIFEST);
    let _unused_7 = files.insert("k8s/notes.yaml".to_owned(), "title: hi\n".to_owned());
    let _unused_8 = files.insert(
        "k8s/broken.yaml".to_owned(),
        "apiVersion: v1\nkind: [\n".to_owned(),
    );
    let before = KUBECONFORM_SPAWNS.get();
    let mut findings = backend
        .diagnose("kubeconform", "lint", &files)
        .expect("diagnosed");
    assert_eq!(KUBECONFORM_SPAWNS.get() - before, 1);
    findings.sort_by(|item, right| item.path.cmp(&right.path));
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|found| (found.path.as_str(), found.rule_id.as_str()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("k8s/app.yaml", "invalid"),
            ("k8s/broken.yaml", "dx/kubernetes-syntax"),
            ("k8s/notes.yaml", "dx/kubernetes-not-manifest"),
        ]
    );
    let invalid = &findings[0];
    assert_eq!(invalid.tool_id, "kubeconform");
    let replicas = KUBECONFORM_MANIFEST.find("replicas").expect("key") as u64;
    assert_eq!(invalid.start_byte, Some(replicas));
    assert!(!invalid.message.contains("file://"), "{}", invalid.message);
    assert_eq!(
        backend
            .apply_fix("kubeconform", "k8s/app.yaml", KUBECONFORM_MANIFEST, "lint")
            .expect("check-only"),
        KUBECONFORM_MANIFEST
    );
}

#[test]
fn kubeconform_clean_manifests_are_clean() {
    let backend = backend_for("kubeconform", kubeconform_bound(), kubeconform_fake);
    let findings = backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/pod.yaml", "apiVersion: v1\nkind: Pod\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn kubeconform_needs_a_local_config() {
    let backend = backend_for("kubeconform", plain_tool(), kubeconform_fake);
    let err = backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/pod.yaml", "kind: Pod\n"),
        )
        .expect_err("no config");
    assert!(err.to_string().contains("kubernetes_schemas"), "{err}");
    let remote =
        kubeconform_tool(r#"{"kubernetes_version":"1.31.0","core_dir":"default","crd_dir":"c"}"#);
    let remote_backend = backend_for("kubeconform", remote, kubeconform_fake);
    let remote_err = remote_backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/pod.yaml", "kind: Pod\n"),
        )
        .expect_err("remote schemas");
    assert!(
        remote_err.to_string().contains("local directory"),
        "{remote_err}"
    );
}

#[test]
fn kubeconform_exit_zero_with_failures_fails_the_action() {
    let backend = backend_for(
        "kubeconform",
        kubeconform_bound(),
        kubeconform_exit_zero_with_failures,
    );
    let _unused_9 = backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/app.yaml", KUBECONFORM_MANIFEST),
        )
        .expect_err("exit 0 with failures is never clean");
}
