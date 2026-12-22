use crate::fs::{make_writable, remove_tree};
use dx_os_sys_core::fs::link_dir;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

#[test]
fn make_writable_clears_read_only_entries_but_not_through_links() {
    let scratch = dx_test_scratch::tempdir("dx-writable-tree-");
    let tree = scratch.path().join("tree");
    let outside = scratch.path().join("outside");
    let kept = outside.join("kept.txt");
    fs::create_dir_all(&tree).expect("tree");
    fs::create_dir_all(&outside).expect("outside");
    let read_only = |path: &Path| fs::metadata(path).expect("entry").permissions().readonly();
    let set_read_only = |path: &Path| {
        fs::write(path, "x").expect("file");
        let mut permissions = fs::metadata(path).expect("file").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    };
    set_read_only(&tree.join("f"));
    set_read_only(&kept);
    link_dir(&outside, &tree.join("link")).expect("link");
    make_writable(&tree);
    assert!(!read_only(&tree.join("f")));
    assert!(read_only(&kept), "a link target keeps its mode");
    make_writable(&outside);
    fs::remove_dir_all(&tree).expect("remove");
    scratch.close().expect("cleanup");
}

#[test]
fn make_writable_ignores_a_missing_path() {
    let scratch = dx_test_scratch::tempdir("dx-writable-missing-");
    make_writable(&scratch.path().join("absent"));
}

#[test]
fn remove_tree_takes_read_only_trees_and_missing_paths() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-");
    let read_only = |path: &Path| {
        let mut permissions = fs::metadata(path).expect("entry").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    };
    for (name, locked) in [
        ("open", vec![]),
        ("nested", vec!["a/b/file", "a/b"]),
        ("root", vec!["a/b/file", "a/b", "a", ""]),
    ] {
        let tree = scratch.path().join(name);
        fs::create_dir_all(tree.join("a/b")).expect("dirs");
        fs::write(tree.join("a/b/file"), "x").expect("file");
        for entry in locked {
            read_only(&tree.join(entry));
        }
        for state in ["present", "missing"] {
            remove_tree(&tree).unwrap_or_else(|error| panic!("{name} {state}: {error}"));
            assert!(!tree.exists(), "{name} {state}");
        }
    }
    scratch.close().expect("cleanup");
}

#[test]
fn remove_tree_keeps_what_a_link_points_to() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-link-");
    let outside = scratch.path().join("outside");
    let kept = outside.join("kept.txt");
    let tree = scratch.path().join("tree");
    fs::create_dir_all(&outside).expect("outside");
    fs::create_dir_all(&tree).expect("tree");
    fs::write(&kept, "x").expect("file");
    let mut permissions = fs::metadata(&kept).expect("file").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&kept, permissions).expect("read-only");
    link_dir(&outside, &tree.join("link")).expect("link");
    remove_tree(&tree).expect("remove");
    assert!(!tree.exists());
    let left = fs::metadata(&kept).expect("the linked file stays");
    assert!(left.permissions().readonly(), "and keeps its mode");
    make_writable(&outside);
    scratch.close().expect("cleanup");
}

#[test]
fn remove_tree_leaves_a_file_alone_and_names_it() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-file-");
    let file = scratch.path().join("file");
    fs::write(&file, "x").expect("file");
    let mut permissions = fs::metadata(&file).expect("file").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).expect("read-only");
    let error = remove_tree(&file).expect_err("a file is not a tree");
    assert_eq!(error.kind(), ErrorKind::NotADirectory);
    assert!(
        error
            .to_string()
            .starts_with(&format!("remove {}: ", file.display())),
        "{error}"
    );
    let left = fs::metadata(&file).expect("the file stays");
    assert!(left.permissions().readonly(), "and keeps its mode");
    make_writable(&file);
    scratch.close().expect("cleanup");
}

#[cfg(windows)]
#[test]
fn remove_tree_reports_a_tree_held_open() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-held-");
    let tree = scratch.path().join("tree");
    fs::create_dir_all(&tree).expect("tree");
    let held = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(tree.join("f"))
        .expect("hold a file open");
    let _held_open = remove_tree(&tree).expect_err("the file is held open");
    drop(held);
    remove_tree(&tree).expect("remove");
}
