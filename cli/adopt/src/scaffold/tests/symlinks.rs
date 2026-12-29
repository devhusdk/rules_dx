use crate::scaffold::tests::apply_init;
#[cfg(unix)]
use crate::scaffold::{FileKind, ScaffoldFile, apply_scaffold};
use crate::scaffold::{entries as applied, scaffold_dest_within_root};
use dx_os_sys_core::fs::link_dir;
use std::fs;
use std::path::Path;

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read")
        .map(|res| {
            res.expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn init_refuses_external_symlinked_ancestor_and_writes_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-symlink-out-");
    let root = scratch.path().join("root");
    let outside = scratch.path().join("outside");
    fs::create_dir_all(&root).expect("root");
    fs::create_dir_all(&outside).expect("outside");
    link_dir(&outside, &root.join(".github")).expect("symlink");
    let err = applied(|sink| apply_init(&root, "demo", sink)).expect_err("escape refused");
    assert!(
        err.to_string().contains(".github/workflows/ci.yml"),
        "{err}"
    );
    assert_eq!(entries(&outside), Vec::<String>::new());
    assert_eq!(entries(&root), vec![".github".to_owned()]);
    scratch.close().expect("cleanup");
}

#[test]
fn dangling_symlink_is_refused() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-symlink-dangling-");
    let root = scratch.path().join("root");
    fs::create_dir_all(&root).expect("root");
    let missing = scratch.path().join("missing");
    fs::create_dir_all(&missing).expect("missing");
    link_dir(&missing, &root.join(".github")).expect("symlink");
    fs::remove_dir(&missing).expect("remove");
    drop(scaffold_dest_within_root(&root, ".github/workflows/ci.yml").unwrap_err());
    scratch.close().expect("cleanup");
}

#[test]
fn internal_symlink_is_allowed() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-symlink-in-");
    let root = scratch.path().join("root");
    fs::create_dir_all(root.join("real")).expect("real");
    link_dir(&root.join("real"), &root.join(".github")).expect("symlink");
    let written = applied(|sink| apply_init(&root, "demo", sink)).expect("internal link allowed");
    assert!(written.contains(&".github/workflows/ci.yml".to_owned()));
    assert!(root.join("real/workflows/ci.yml").is_file());
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
#[test]
fn a_symlinked_file_stays_a_symlink_when_refreshed() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-symlink-file-");
    let root = scratch.path();
    fs::write(root.join("real"), "old\n").expect("real");
    std::os::unix::fs::symlink("real", root.join("owned")).expect("link");
    let files = [ScaffoldFile {
        content: "new\n".to_owned(),
        kind: FileKind::Generated,
        path: "owned".to_owned(),
    }];
    let written = applied(|sink| apply_scaffold(root, &files, sink)).expect("apply");
    assert_eq!(written, vec!["owned".to_owned()]);
    assert!(
        fs::symlink_metadata(root.join("owned"))
            .expect("meta")
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(root.join("real")).expect("read"),
        "new\n"
    );
    scratch.close().expect("cleanup");
}
