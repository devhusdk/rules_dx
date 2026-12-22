use super::tree::run;
use std::fs;

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn copies_files_and_merges_directories() {
    let scratch = dx_test_scratch::tempdir("dx-release-tree-copies-");
    let root = scratch.path().to_path_buf();
    fs::create_dir_all(root.join("beams")).unwrap_or_default();
    fs::write(root.join("beams/a.beam"), "a").unwrap_or_default();
    fs::write(root.join("lib.so"), "so").unwrap_or_default();
    let out = root.join("out");
    let result = run(&args(&[
        out.to_str().unwrap_or_default(),
        "--dir",
        "lib/app/priv",
        "--copy",
        root.join("beams").to_str().unwrap_or_default(),
        "lib/app/ebin",
        "--copy",
        root.join("lib.so").to_str().unwrap_or_default(),
        "lib/app/priv/nested/lib.so",
    ]));
    assert_eq!(result, Ok(()));
    assert_eq!(
        fs::read_to_string(out.join("lib/app/ebin/a.beam")).unwrap_or_default(),
        "a"
    );
    assert_eq!(
        fs::read_to_string(out.join("lib/app/priv/nested/lib.so")).unwrap_or_default(),
        "so"
    );
}

#[test]
fn rejects_paths_outside_the_output() {
    let scratch = dx_test_scratch::tempdir("dx-release-tree-escape-");
    let root = scratch.path().to_path_buf();
    let out = root.join("out");
    for rel in ["../x", "a/../../x", "/x", "/"] {
        assert_eq!(
            run(&args(&[out.to_str().unwrap_or_default(), "--dir", rel])),
            Err(format!("{rel} leaves the output directory")),
            "{rel}"
        );
    }
    assert!(!root.join("x").exists());
}

#[test]
fn a_later_copy_replaces_a_read_only_one() {
    let scratch = dx_test_scratch::tempdir("dx-release-tree-overwrite-");
    let root = scratch.path().to_path_buf();
    let first = root.join("first.so");
    let second = root.join("second.so");
    fs::write(&first, "first").expect("write first");
    fs::write(&second, "second").expect("write second");
    let mut read_only = fs::metadata(&first).expect("stat first").permissions();
    read_only.set_readonly(true);
    fs::set_permissions(&first, read_only).expect("make first read-only");
    dx_test_scratch::obey_permissions();
    let out = root.join("out");
    let result = run(&args(&[
        out.to_str().unwrap_or_default(),
        "--copy",
        first.to_str().unwrap_or_default(),
        "lib/app/priv/lib.so",
        "--copy",
        second.to_str().unwrap_or_default(),
        "lib/app/priv/lib.so",
    ]));
    dx_os_sys_core::fs::make_writable(&root);
    assert_eq!(result, Ok(()));
    assert_eq!(
        fs::read_to_string(out.join("lib/app/priv/lib.so")).expect("read copy"),
        "second"
    );
}

#[test]
fn rejects_unknown_steps() {
    let scratch = dx_test_scratch::tempdir("dx-release-tree-unknown-");
    let root = scratch.path().to_path_buf();
    let out = root.join("out");
    assert!(run(&args(&[out.to_str().unwrap_or_default(), "--bogus"])).is_err());
}
