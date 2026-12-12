use crate::maven::coordinates::{maven_central_completeness_error, maven_group_path};
use crate::maven::repo::{MavenFiles, maven_build_file_repo};
use crate::test_support::scratch_dir;
use std::fs;
use std::io;

#[test]
fn maven_group_path_maps_dots() {
    assert_eq!(maven_group_path("com.example.demo"), "com/example/demo");
}

#[test]
fn maven_central_completeness_cases() {
    assert_eq!(
        maven_central_completeness_error(&["javadoc", "sources"]),
        None
    );
    let one = maven_central_completeness_error(&["sources"]).expect("error");
    assert!(one.contains("missing: javadoc"), "{one}");
    let both = maven_central_completeness_error(&[]).expect("error");
    assert!(both.contains("missing: sources, javadoc"), "{both}");
}

#[test]
fn maven_file_repo_rejects_empty_coordinates() {
    let scratch = scratch_dir();
    let jar = scratch.path().join("demo.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let pom = scratch.path().join("demo.pom");
    fs::write(&pom, b"pom").expect("write pom");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    for (group, artifact, version) in [("", "a", "1"), ("g", "", "1"), ("g", "a", "")] {
        let error = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            &outdir,
            group,
            artifact,
            version,
            None,
        )
        .expect_err("empty coordinate");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}

#[test]
fn maven_file_repo_rejects_escaping_coordinates() {
    let scratch = scratch_dir();
    let jar = scratch.path().join("demo.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let pom = scratch.path().join("demo.pom");
    fs::write(&pom, b"pom").expect("write pom");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let before = fs::read_dir(scratch.path()).expect("list").count();
    for (group, artifact, version) in [
        (".example", "a", "1"),
        ("com.", "a", "1"),
        ("com..x", "a", "1"),
        ("com/x", "a", "1"),
        ("com\\x", "a", "1"),
        ("g", ".", "1"),
        ("g", "..", "1"),
        ("g", "a/b", "1"),
        ("g", "a", "."),
        ("g", "a", ".."),
        ("g", "a", "../x"),
    ] {
        let error = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            &outdir,
            group,
            artifact,
            version,
            None,
        )
        .expect_err("escaping coordinate");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
    assert_eq!(fs::read_dir(scratch.path()).expect("list").count(), before);
    assert_eq!(fs::read_dir(&outdir).expect("list").count(), 0);
}

#[test]
fn maven_file_repo_rejects_symlinked_parents() {
    let scratch = scratch_dir();
    let jar = scratch.path().join("demo.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let pom = scratch.path().join("demo.pom");
    fs::write(&pom, b"pom").expect("write pom");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let outside = scratch.path().join("outside");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("sentinel"), b"keep").expect("sentinel");
    dx_os_sys_core::fs::link_dir(&outside, &outdir.join("demo-repo")).expect("link");
    let error = maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        &outdir,
        "com.example",
        "demo",
        "1",
        None,
    )
    .expect_err("symlinked repo");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(fs::read_dir(&outside).expect("list").count(), 1);
    assert_eq!(fs::read(outside.join("sentinel")).expect("read"), b"keep");
}
