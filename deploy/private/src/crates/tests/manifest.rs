use crate::crates::CratesError;
use crate::crates::crates_version;
use crate::crates::manifest::manifest_version;
use crate::crates::manifest_name;
use crate::test_support::{package_files, scratch_dir};
use core::slice;

#[test]
fn manifest_must_match_target() {
    let ok =
        "[package]\nname = \"demo\"\nversion = \"1.2.3\" # x\n[dependencies]\nname = \"other\"\n";
    assert_eq!(
        manifest_version(ok, "demo", "1.2.3").expect("matches"),
        "1.2.3"
    );
    assert_eq!(manifest_version(ok, "demo", "").expect("reads"), "1.2.3");
    let wrong_name = manifest_version(ok, "other", "").expect_err("name refused");
    assert!(
        matches!(&wrong_name, CratesError::NameMismatch { found: Some(found), target }
        if found == "demo" && target == "other")
    );
    assert_eq!(
        wrong_name.to_string(),
        format!(
            "crates_deploy: {} is demo, target is other; refusing",
            manifest_name()
        )
    );
    let mismatch = manifest_version(ok, "demo", "2.0.0").expect_err("version refused");
    assert!(matches!(mismatch, CratesError::Refused(_)));
    assert!(
        mismatch
            .to_string()
            .contains("declares version 1.2.3, BUILD declares 2.0.0")
    );
    let workspace = "[package]\nname = \"demo\"\nversion.workspace = true\n";
    let _failure = manifest_version(workspace, "demo", "").expect_err("expected an error");
    let _failure_1012 = manifest_version("", "demo", "").expect_err("expected an error");
}

#[test]
fn crates_version_reports_an_unreadable_manifest() {
    let scratch = scratch_dir();
    let manifest = scratch.path().join(format!("pkg/{}", manifest_name()));
    let error = crates_version(
        &package_files(slice::from_ref(&manifest)),
        "crates_demo",
        "",
    )
    .expect_err("unreadable");
    assert!(matches!(&error, CratesError::Io(source) if source.path() == manifest));
    assert!(
        error.to_string().starts_with(&format!(
            "crates_deploy: cannot read {}",
            manifest.display()
        )),
        "{error}"
    );
}
