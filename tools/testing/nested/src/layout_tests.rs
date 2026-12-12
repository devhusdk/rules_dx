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
    assert_eq!(nested_root(Os::Linux, tmpdir), tmpdir.join("nested"));
    assert_eq!(nested_root(Os::Macos, tmpdir), tmpdir.join("nested"));
    assert_eq!(nested_root(Os::Windows, tmpdir), windows_root(tmpdir));
    assert_ne!(nested_root(Os::Windows, tmpdir), tmpdir.join("nested"));
}

#[test]
fn only_windows_resets_the_home_and_pins_the_output_base() {
    let home = Path::new("/h");
    let root = Path::new("/h/w");
    assert!(!resets_home(Os::Linux));
    assert!(!resets_home(Os::Macos));
    assert!(resets_home(Os::Windows));
    assert_eq!(output_base_flag(Os::Linux, home, root), None);
    assert_eq!(output_base_flag(Os::Macos, home, root), None);
    assert_eq!(
        output_base_flag(Os::Windows, home, root),
        Some(windows_output_base(home, root))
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
fn the_install_base_is_keyed_by_the_bazel_binary() {
    let dir = dx_test_scratch::tempdir("nested-install-");
    let (one, two) = (dir.path().join("one"), dir.path().join("two"));
    fs::write(&one, "bazel 1").expect("write one");
    fs::write(&two, "bazel 2.0").expect("write two");
    let shared = Path::new("/s");
    let base = install_base(shared, &one);
    assert_eq!(base, install_base(shared, &one));
    assert_ne!(base, install_base(shared, &two));
    assert_eq!(base.parent(), Some(Path::new("/s/install")));
}
