use super::{avdl_imports_outside, declared_input_escape};
use std::fs;

#[test]
fn dependencies_inside_the_root_pass_and_escapes_fail() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let root = fs::canonicalize(dir.path()).expect("root");
    fs::create_dir_all(root.join("root/pkg")).expect("pkg");
    fs::write(root.join("root/pkg/a.fbs"), "table A {}").expect("a");
    fs::write(root.join("outside.fbs"), "table O {}").expect("outside");
    let inner = root.join("root");
    let ok = vec![inner.join("pkg/a.fbs").to_string_lossy().into_owned()];
    declared_input_escape("flatc", "pkg/a.fbs", &inner, &ok).expect("inside");
    let up = vec![
        inner
            .join("pkg/../../outside.fbs")
            .to_string_lossy()
            .into_owned(),
    ];
    let err = declared_input_escape("flatc", "pkg/a.fbs", &inner, &up).expect_err("escape");
    assert!(
        err.to_string()
            .contains("is outside the declared inputs of pkg/a.fbs")
    );
    let missing = vec![inner.join("pkg/none.fbs").to_string_lossy().into_owned()];
    assert!(declared_input_escape("flatc", "pkg/a.fbs", &inner, &missing).is_err());
}

#[test]
fn avdl_imports_outside_the_root_fail() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let root = fs::canonicalize(dir.path()).expect("root");
    fs::create_dir_all(root.join("pkg")).expect("pkg");
    let file = root.join("pkg/a.avdl");
    let source = "protocol P { import schema \"b.avsc\"; import schema \"../../outside.avsc\"; import idl \"/etc/hosts\"; }";
    let outside = avdl_imports_outside(source, &file, &root);
    assert_eq!(outside.len(), 2, "{outside:?}");
    let err =
        declared_input_escape("avro_tools", "pkg/a.avdl", &root, &outside).expect_err("escape");
    assert!(
        err.to_string()
            .contains("is outside the declared inputs of pkg/a.avdl")
    );
    assert_eq!(
        avdl_imports_outside("import schema \"b.avsc\";", &file, &root),
        Vec::<String>::new()
    );
}

#[test]
fn thrift_absolute_and_parent_includes_outside_the_root_fail() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let root = fs::canonicalize(dir.path()).expect("root");
    fs::create_dir_all(root.join("root/pkg")).expect("pkg");
    fs::write(root.join("root/pkg/a.thrift"), "struct A {}").expect("a");
    fs::write(root.join("outside.thrift"), "struct O {}").expect("outside");
    let inner = root.join("root");
    let own = vec![inner.join("pkg/a.thrift").to_string_lossy().into_owned()];
    declared_input_escape("thrift", "pkg/a.thrift", &inner, &own).expect("inside");
    let absolute = vec![root.join("outside.thrift").to_string_lossy().into_owned()];
    let err = declared_input_escape("thrift", "pkg/a.thrift", &inner, &absolute)
        .expect_err("absolute include escapes");
    assert!(
        err.to_string()
            .contains("is outside the declared inputs of pkg/a.thrift")
    );
    let parent = vec![
        inner
            .join("pkg/../../outside.thrift")
            .to_string_lossy()
            .into_owned(),
    ];
    assert!(declared_input_escape("thrift", "pkg/a.thrift", &inner, &parent).is_err());
}
