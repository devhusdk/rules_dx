use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

#[test]
#[cfg(unix)]
fn qmllint_settings_replace_read_only_copies_and_links() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dx_test_scratch::scratch("dx-quality-").expect("scratch");
    let config = dir.path().join("qmllint.ini");
    std::fs::write(&config, b"[General]\n").expect("config");
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    let source = dir.path().join("app").join("Main.qml");
    std::fs::create_dir_all(source.parent().expect("parent")).expect("mkdir");
    let sources = vec![("app/Main.qml".to_owned(), source)];
    let target = dir.path().join("app").join(".qmllint.ini");
    for _ in 0..2 {
        staging::place_qmllint_settings("qmllint", &config, &sources).expect("place");
        let mode = std::fs::metadata(&target)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
    }
    let outside = dir.path().join("outside.ini");
    std::fs::write(&outside, b"keep\n").expect("outside");
    std::fs::remove_file(&target).expect("remove");
    std::os::unix::fs::symlink(&outside, &target).expect("plant link");
    staging::place_qmllint_settings("qmllint", &config, &sources).expect("place over link");
    assert_eq!(std::fs::read(&outside).expect("outside"), b"keep\n");
    assert!(
        !std::fs::symlink_metadata(&target)
            .expect("target")
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read(&target).expect("target"), b"[General]\n");
}

#[test]
fn qml_import_roots_come_from_declared_module_uris() {
    let dir = dx_test_scratch::scratch("dx-quality-").expect("scratch");
    let write = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, text).expect("write");
        (rel.to_owned(), path)
    };
    let context = vec![
        write("mods/Foo/qmldir", "module Foo\nBar 1.0 Bar.qml\n"),
        write("mods/Foo/Bar.qml", "import QtQuick\nItem {}\n"),
        write("libs/Acme/Ui/qmldir", "# comment\nmodule Acme.Ui\n"),
        write("plain/qmldir", "Thing 1.0 Thing.qml\n"),
    ];
    let roots = staging::qml_import_roots("qmllint", &context).expect("roots");
    assert_eq!(
        roots,
        vec![dir.path().join("mods"), dir.path().join("libs")]
    );
    let unmatched = vec![
        write("app/qmldir", "module App\n"),
        write("elsewhere/qmldir", "module Foo.Bar\n"),
    ];
    let skipped = staging::qml_import_roots("qmllint", &unmatched).expect("roots");
    assert!(skipped.is_empty(), "{skipped:?}");
}

fn buf_broken_import(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let root = PathBuf::from(
        argv.last()
            .ok_or_else(|| io::Error::other("buf got no root"))?,
    );
    let item = root.join("item").join("v1").join("item.proto");
    let record = format!(
        "{{\"path\":{},\"start_line\":5,\"start_column\":19,\"type\":\"COMPILE\",\"message\":\"syntax error: unexpected '{{'\"}}\n",
        serde_json::to_string(&item.display().to_string())?
    );
    Ok(ChildOutput {
        code: Some(100),
        stdout: record.into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn buf_lint_names_a_broken_import() {
    const ORDER: &str =
        "syntax = \"proto3\";\n\npackage order.v1;\n\nimport \"item/v1/item.proto\";\n";
    const BROKEN: &str = "syntax = \"proto3\";\n\npackage item.v1;\n\nmessage Item {\n";
    let backend = backend_for("buf", plain_tool(), buf_broken_import);
    let resolve = single("item/v1/item.proto", BROKEN);
    let err = backend
        .diagnose_with_resolve(
            "buf",
            "lint",
            &single("order/v1/order.proto", ORDER),
            &BTreeMap::new(),
            &resolve,
        )
        .expect_err("broken import fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    let text = err.to_string();
    assert!(!text.contains("invalid tool output"), "{text}");
    assert!(text.contains("item/v1/item.proto:5:19"), "{text}");
    assert!(!text.contains("unchecked file"), "{text}");
}

#[test]
fn buf_refuses_bsr_deps_before_spawning() {
    const PROTO: &str = "syntax = \"proto3\";\n\npackage a.v1;\n";
    for capability in ["format", "lint", "typecheck"] {
        let tool = bound_tool(
            "buf.yaml",
            b"version: v2\ndeps:\n  - buf.build/googleapis/googleapis\n",
        );
        let backend = backend_for("buf", tool, |_, _, _| {
            Err(io::Error::other("buf must not be spawned"))
        });
        let err = backend
            .diagnose("buf", capability, &single("a/v1/a.proto", PROTO))
            .expect_err("deps are refused");
        assert!(err.to_string().contains("proto_library deps"), "{err}");
    }
}

fn buf_format_in_scratch_cache(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let cache = env
        .iter()
        .find(|entry| {
            let key = &entry.0;
            key == "BUF_CACHE_DIR"
        })
        .map(|entry| {
            let value = &entry.1;
            PathBuf::from(value)
        })
        .ok_or_else(|| io::Error::other("BUF_CACHE_DIR is not set"))?;
    fake_check(cache.is_dir(), &cache.display().to_string())?;
    fake_check(
        cache.ends_with("dx-buf/cache"),
        &cache.display().to_string(),
    )?;
    let file = argv
        .iter()
        .position(|arg| arg == "--path")
        .and_then(|at| argv.get(at + 1))
        .ok_or_else(|| io::Error::other("buf format got no --path"))?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: std::fs::read(file)?,
        stderr: Vec::new(),
    })
}

#[test]
fn buf_runs_with_a_scratch_cache_dir() {
    let backend = backend_for("buf", plain_tool(), buf_format_in_scratch_cache);
    let findings = backend
        .diagnose(
            "buf",
            "format",
            &single("a/v1/a.proto", "syntax = \"proto3\";\n"),
        )
        .expect("formatted file passes");
    assert!(findings.is_empty(), "{findings:?}");
}

fn buf_breaking_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let clean = ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let Some(at) = argv.iter().position(|arg| arg == "--against") else {
        return Ok(clean);
    };
    fake_check(Path::new(&argv[at + 1]).is_absolute(), &format!("{argv:?}"))?;
    let base = std::fs::read_to_string(&argv[at + 1])?;
    let head_path = PathBuf::from(
        argv.last()
            .ok_or_else(|| io::Error::other("buf got no root"))?,
    )
    .join("hello")
    .join("v1")
    .join("hello.proto");
    let head = std::fs::read_to_string(&head_path)?;
    if !base.contains("string name = 2;") || head.contains("name") {
        return Ok(clean);
    }
    let record = format!(
        "{{\"path\":{},\"start_line\":5,\"start_column\":1,\"type\":\"FIELD_NO_DELETE\",\"message\":\"Previously present field \\\"2\\\" with name \\\"name\\\" was deleted.\"}}\n",
        serde_json::to_string(&head_path.display().to_string())?
    );
    Ok(ChildOutput {
        code: Some(100),
        stdout: record.into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn buf_breaking_runs_only_with_a_base_image_and_honours_reserved() {
    const BASE: &str =
        "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n  string name = 2;\n}\n";
    const REMOVED: &str = "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n}\n";
    const RESERVED: &str = "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n  reserved 2;\n  reserved \"name\";\n}\n";
    let image = dx_test_scratch::scratch("dx-quality-").expect("scratch");
    let image = image.path().join("base.binpb");
    std::fs::write(&image, BASE).expect("write base image");
    let run = |head: &str, base: Option<&Path>| {
        let mut tool = plain_tool();
        if let Some(base) = base {
            tool.extra_env = vec![(
                "DX_BUF_BREAKING_AGAINST".to_owned(),
                base.to_string_lossy().into_owned(),
            )];
        }
        backend_for("buf", tool, buf_breaking_fake)
            .diagnose("buf", "lint", &single("hello/v1/hello.proto", head))
            .expect("diagnosed")
    };
    let found = run(REMOVED, Some(&image));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "FIELD_NO_DELETE");
    assert_eq!(run(RESERVED, Some(&image)), []);
    assert_eq!(run(REMOVED, None), []);
}
