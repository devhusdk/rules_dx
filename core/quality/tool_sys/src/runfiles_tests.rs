use crate::runfiles::{manifest_for, runfiles_dir_beside};
use dx_test_scratch::write_at;
use std::path::Path;

#[test]
fn a_missing_manifest_names_the_one_the_binary_asked_for() {
    let missing = manifest_for(Path::new("/out/bin/prettier.exe"));
    assert!(missing.ends_with("/out/bin/prettier.exe.runfiles_manifest"));
}

#[test]
fn a_suffixless_binary_keeps_its_name() {
    let missing = manifest_for(Path::new("/out/bin/prettier"));
    assert!(missing.ends_with("/out/bin/prettier.runfiles_manifest"));
}

#[test]
fn a_missing_tree_is_not_named() {
    let scratch = dx_test_scratch::tempdir("dx-tool-sys-runfiles-missing-");
    assert_eq!(
        runfiles_dir_beside(&scratch.path().join("rst2html.exe")),
        None
    );
}

#[test]
fn a_bat_launcher_finds_the_tree_without_its_suffix() {
    let scratch = dx_test_scratch::tempdir("dx-tool-sys-runfiles-bat-");
    let dir = scratch.path().to_path_buf();
    drop(write_at(
        &dir,
        "x.runfiles/_main/pkg/tool.txt",
        "from the tree\n",
    ));
    assert_eq!(
        runfiles_dir_beside(&dir.join("x.bat")),
        Some(dir.join("x.runfiles"))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_sibling_tree_and_manifest_are_found_under_a_non_utf8_path() {
    use crate::runfiles::manifest_beside;
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt as _;

    let scratch = dx_test_scratch::tempdir("dx-tool-sys-runfiles-non-utf8-");
    let parent = scratch.path().join(OsStr::from_bytes(b"d\xff"));
    fs::create_dir_all(parent.join("bin.runfiles")).expect("tree");
    let binary = write_at(&parent, "bin", "binary\n");
    let manifest = write_at(&parent, "bin.runfiles_manifest", "");
    assert_eq!(
        runfiles_dir_beside(&binary),
        Some(parent.join("bin.runfiles"))
    );
    assert_eq!(manifest_beside(&binary), Some(manifest.clone()));
    assert_eq!(manifest_for(&binary), manifest);
}
