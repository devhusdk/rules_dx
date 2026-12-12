use super::paths::normalize;
use super::same_path;
use dx_path::host::Os;
use std::fs;
use std::path::Path;

#[test]
fn paths_compare_across_separators_and_trailing_slashes() {
    assert!(same_path(Path::new("/a/b/"), Path::new("/a/b")));
    assert!(same_path(Path::new("C:\\a\\b"), Path::new("C:/a/b")));
    assert!(!same_path(Path::new("/a/b"), Path::new("/a/c")));
    assert!(same_path(Path::new("\\\\?\\C:\\a\\b"), Path::new("C:/a/b")));
    assert_eq!(
        normalize(Path::new("\\\\?\\UNC\\srv\\s\\x"), Os::host()),
        normalize(Path::new("//srv/s/x"), Os::host())
    );
}

#[test]
fn normalize_folds_case_only_on_windows() {
    let path = Path::new("/A/B/");
    assert_eq!(normalize(path, Os::Windows), "/a/b");
    assert_eq!(normalize(path, Os::Linux), "/A/B");
    assert_eq!(normalize(path, Os::Macos), "/A/B");
}

#[test]
fn paths_compare_through_symlinks_even_when_the_tail_is_gone() {
    let scratch = dx_test_scratch::tempdir("dx-wt-links-");
    let real = scratch.path().join("real");
    let link = scratch.path().join("link");
    fs::create_dir_all(real.join("x")).expect("real");
    dx_os_sys_core::fs::link_dir(&real, &link).expect("link");
    assert!(same_path(&link.join("x"), &real.join("x")));
    fs::remove_dir(real.join("x")).expect("remove");
    assert!(same_path(&link.join("x"), &real.join("x")));
    assert!(same_path(&link.join("x").join("y"), &real.join("x/y")));
    assert!(!same_path(&link.join("x"), &real.join("y")));
    assert!(same_path(Path::new("/gone/a/b"), Path::new("/gone/a/b/")));
    assert!(!same_path(Path::new("/gone/a/b"), Path::new("/gone/a/c")));
}
