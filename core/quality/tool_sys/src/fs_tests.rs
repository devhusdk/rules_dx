use crate::fs::make_writable;
use dx_os_sys_core::fs::link_dir;
use std::fs;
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
