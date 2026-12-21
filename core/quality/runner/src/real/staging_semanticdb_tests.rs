use super::{RealBackend, RealTool, extract_semanticdb, staged_names};

fn jar(dir: &std::path::Path, members: &[&str]) -> std::path::PathBuf {
    let path = dir.join("owned.jar");
    let mut writer = dx_archive_testing::RawZip::new();
    for name in members {
        writer.add_file(name, name.as_bytes()).expect("add");
    }
    std::fs::write(&path, writer.finish().expect("finish")).expect("jar");
    path
}

#[test]
fn only_semanticdb_members_are_extracted_from_a_fat_jar() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let jar = jar(
        dir.path(),
        &[
            "META-INF/LICENSE",
            "META-INF/license/NOTICE",
            "META-INF/semanticdb/src/A.scala.semanticdb",
        ],
    );
    let into = dir.path().join("out");
    extract_semanticdb(&jar, &into).expect("extract");
    assert!(
        into.join("META-INF/semanticdb/src/A.scala.semanticdb")
            .is_file()
    );
    assert!(!into.join("META-INF/LICENSE").exists());
}

#[test]
fn scalafix_classpath_is_repeatable_on_one_scratch() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let scratch = quality_exec_schema::scratch::Scratch::create(dir.path()).expect("scratch");
    let rel = "dx-scalafix/owned/a.jar";
    let source = jar(dir.path(), &["META-INF/semanticdb/src/A.scala.semanticdb"]);
    let target = scratch.root().join(rel);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let _unused = std::fs::copy(&source, &target).expect("copy");
    let tool = RealTool {
        binary: std::path::PathBuf::new(),
        extra_env: Vec::new(),
        config_rel: None,
        dll_dirs: Vec::new(),
        edition: None,
        dialect: None,
        args: Vec::new(),
        tool_files: vec![(rel.to_owned(), Vec::new())],
        upstream_diagnostics: Vec::new(),
        search_paths: Vec::new(),
        path_tools: Vec::new(),
    };
    RealBackend::extract_scalafix_semanticdb("scalafix", &tool, &scratch).expect("first");
    RealBackend::extract_scalafix_semanticdb("scalafix", &tool, &scratch).expect("second");
    let classpath = super::scalafix_classpath(&staged_names(&tool), scratch.root()).classpath;
    assert!(
        classpath[0]
            .join("META-INF/semanticdb/src/A.scala.semanticdb")
            .is_file()
    );
}

#[test]
fn a_dot_dot_member_is_refused() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let jar = jar(dir.path(), &["META-INF/semanticdb/../../../escape"]);
    let err = extract_semanticdb(&jar, &dir.path().join("out")).expect_err("refused");
    assert!(err.contains("'..'"), "{err}");
    assert!(!dir.path().join("escape").exists());
}
