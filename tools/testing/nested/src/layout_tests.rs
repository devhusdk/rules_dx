use crate::layout::{
    OUTPUT_ROOTS, USER_ROOT, install_base, nested_root, output_base_flag, output_user_root,
    remove_entry, resets_home, windows_output_base, windows_root,
};
use dx_path::host::Os;
use std::fs;
use std::path::Path;

#[test]
fn nested_root_is_hashed_only_on_windows() {
    let tmpdir = Path::new("/t/tmp");
    assert_eq!(
        nested_root(Os::Linux, tmpdir, None, &|_| true),
        tmpdir.join("nested")
    );
    assert_eq!(
        nested_root(Os::Macos, tmpdir, None, &|_| true),
        tmpdir.join("nested")
    );
    assert_eq!(
        nested_root(Os::Windows, tmpdir, None, &|_| true),
        windows_root(tmpdir, None)
    );
    assert_ne!(
        nested_root(Os::Windows, tmpdir, None, &|_| true),
        tmpdir.join("nested")
    );
}

#[test]
fn the_windows_root_sits_on_the_shared_drive_when_there_is_one() {
    let tmpdir = Path::new("C:/bz/x/_tmp/abc");
    let shared = Path::new("D:/dx-nested");
    let on_shared = windows_root(tmpdir, Some(shared));
    let on_tmp = windows_root(tmpdir, None);
    assert!(on_shared.starts_with("D:/"), "{on_shared:?}");
    assert!(on_tmp.starts_with("C:/"), "{on_tmp:?}");
    assert_eq!(on_shared.file_name(), on_tmp.file_name());
}

#[test]
fn the_windows_root_leaves_the_shared_drive_when_it_cannot_be_made_there() {
    let tmpdir = Path::new("C:/bz/x/_tmp/abc");
    let shared = Path::new("D:/dx-nested");
    let on_shared = windows_root(tmpdir, Some(shared));
    let on_tmp = windows_root(tmpdir, None);
    assert_ne!(on_shared, on_tmp);
    let root =
        |refused: &Path| nested_root(Os::Windows, tmpdir, Some(shared), &|dir| dir != refused);
    assert_eq!(root(shared), on_shared);
    assert_eq!(root(&on_shared), on_tmp);
}

#[test]
fn only_windows_resets_the_home() {
    assert!(!resets_home(Os::Linux));
    assert!(!resets_home(Os::Macos));
    assert!(resets_home(Os::Windows));
}

#[test]
fn only_windows_pins_the_output_base_and_every_directory_of_a_workspace_shares_it() {
    let home = Path::new("/h");
    let dir = dx_test_scratch::tempdir("nested-output-base-");
    let outer = dir.path().join("outer");
    let inner = outer.join("inner");
    let package = inner.join("pkg");
    fs::create_dir_all(&package).expect("mkdir");
    for root in [&outer, &inner] {
        fs::write(root.join("MODULE.bazel"), "").expect("write");
    }
    for (from, root) in [(&outer, &outer), (&inner, &inner), (&package, &inner)] {
        assert_eq!(output_base_flag(Os::Linux, home, from), None);
        assert_eq!(output_base_flag(Os::Macos, home, from), None);
        assert_eq!(
            output_base_flag(Os::Windows, home, from),
            Some(windows_output_base(home, root))
        );
    }
}

#[test]
fn a_verbatim_workspace_path_has_the_same_output_base() {
    let home = Path::new(r"D:\n1");
    assert_eq!(
        windows_output_base(home, Path::new(r"\\?\D:\n1\w\ws")),
        windows_output_base(home, Path::new(r"D:\n1\w\ws"))
    );
}

#[test]
fn the_output_user_root_is_shared_except_on_windows() {
    let home = Path::new("/h");
    let shared = Path::new("/s");
    for os in [Os::Linux, Os::Macos] {
        let root = output_user_root(os, Some(shared), home);
        assert!(root.starts_with(shared.join(OUTPUT_ROOTS)), "{root:?}");
        assert_eq!(output_user_root(os, None, home), home.join(USER_ROOT));
    }
    assert_eq!(
        output_user_root(Os::Windows, Some(shared), home),
        home.join(USER_ROOT)
    );
    assert_eq!(
        output_user_root(Os::Windows, None, home),
        home.join(USER_ROOT)
    );
}

#[test]
fn only_windows_falls_back_to_remove_dir_for_an_entry() {
    let dir = dx_test_scratch::tempdir("nested-remove-entry-");
    let sub = dir.path().join("sub");
    fs::create_dir_all(&sub).expect("mkdir");
    assert!(remove_entry(Os::Linux, &sub).is_err());
    assert!(remove_entry(Os::Macos, &sub).is_err());
    assert!(sub.exists());
    remove_entry(Os::Windows, &sub).expect("remove dir");
    assert!(!sub.exists());
    let file = dir.path().join("f");
    fs::write(&file, "x").expect("write");
    remove_entry(Os::Linux, &file).expect("remove file");
    assert!(!file.exists());
}

#[test]
fn the_install_base_is_keyed_by_the_bazel_binary_contents() {
    let dir = dx_test_scratch::tempdir("nested-install-");
    let one = dir.path().join("a").join("bazel");
    let copy = dir.path().join("b").join("bazel");
    let two = dir.path().join("c").join("bazel");
    for (path, text) in [(&one, "bazel 1"), (&copy, "bazel 1"), (&two, "bazel 2")] {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    let shared = Path::new("/s");
    let base = install_base(shared, &one);
    assert_eq!(base, install_base(shared, &copy));
    assert_ne!(base, install_base(shared, &two));
    assert_eq!(base.parent(), Some(Path::new("/s/install")));
}
