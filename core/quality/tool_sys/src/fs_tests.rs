use crate::fs::{create_unique_dir, make_writable, remove_tree};
use dx_os_sys_core::fs::link_dir;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

fn make_read_only(path: &Path) {
    let mut permissions = fs::metadata(path).expect("entry").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).expect("read-only");
}

#[test]
fn create_unique_dir_never_reuses_an_existing_directory() {
    let scratch = dx_test_scratch::tempdir("dx-unique-dir-");
    let create = || create_unique_dir(scratch.path(), "d", &fs::DirBuilder::new()).expect("dir");
    let first = create();
    let name = first
        .file_name()
        .and_then(|name| name.to_str())
        .expect("name");
    let (process, serial) = name.rsplit_once('-').expect("serial");
    let next = serial.parse::<u64>().expect("number") + 1;
    let leftover = scratch.path().join(format!("{process}-{next}"));
    fs::create_dir_all(&leftover).expect("leftover");
    fs::write(leftover.join("stale"), "x").expect("stale file");
    let fresh = create();
    assert_ne!(fresh, leftover);
    assert_eq!(fs::read_dir(&fresh).expect("fresh").count(), 0);
    assert!(leftover.join("stale").is_file());
}

#[test]
fn make_writable_clears_read_only_entries_but_not_through_links() {
    let scratch = dx_test_scratch::tempdir("dx-writable-tree-");
    let tree = scratch.path().join("tree");
    let outside = scratch.path().join("outside");
    let kept = outside.join("kept.txt");
    fs::create_dir_all(&tree).expect("tree");
    fs::create_dir_all(&outside).expect("outside");
    let read_only = |path: &Path| fs::metadata(path).expect("entry").permissions().readonly();
    for file in [&tree.join("f"), &kept] {
        fs::write(file, "x").expect("file");
        make_read_only(file);
    }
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
    dx_test_scratch::obey_permissions();
    for (name, locked) in [
        ("open", vec![]),
        ("nested", vec!["a/b/file", "a/b"]),
        ("root", vec!["a/b/file", "a/b", "a", ""]),
    ] {
        let tree = scratch.path().join(name);
        fs::create_dir_all(tree.join("a/b")).expect("dirs");
        fs::write(tree.join("a/b/file"), "x").expect("file");
        for entry in locked {
            make_read_only(&tree.join(entry));
        }
        #[cfg(unix)]
        if name != "open" {
            let blocked = fs::remove_dir_all(&tree).expect_err("the mode forbids deleting");
            assert_eq!(blocked.kind(), ErrorKind::PermissionDenied, "{name}");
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
    link_dir(&outside, &tree.join("link")).expect("link");
    for entry in [&kept, &outside, &tree] {
        make_read_only(entry);
    }
    let modes = || {
        [&outside, &kept].map(|path| {
            fs::metadata(path)
                .expect("linked entry stays")
                .permissions()
        })
    };
    let before = modes();
    dx_test_scratch::obey_permissions();
    remove_tree(&tree).expect("remove");
    assert!(!tree.exists());
    assert_eq!(modes(), before, "what a link points to keeps its mode");
    make_writable(&outside);
    scratch.close().expect("cleanup");
}

#[test]
fn remove_tree_leaves_a_file_alone_and_names_it() {
    let scratch = dx_test_scratch::tempdir("dx-remove-tree-file-");
    let file = scratch.path().join("file");
    fs::write(&file, "x").expect("file");
    make_read_only(&file);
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
