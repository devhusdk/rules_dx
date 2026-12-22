use crate::tree::copy;
use dx_os_sys_core::fs::{is_executable, is_link, link_entry, link_file, set_executable};
use dx_test_scratch::{read_file, tempdir, write_file};
use std::fs;
use std::io::ErrorKind;

#[test]
fn a_copy_stands_alone_and_keeps_executable_files() {
    let scratch = tempdir("dx-tree-copy-");
    let root = scratch.path();
    write_file(root, "real/deep/tool", "body");
    let tool = root.join("real/deep/tool");
    set_executable(&tool).expect("executable");
    let executable = is_executable(&fs::metadata(&tool).expect("tool"));
    write_file(root, "from/plain.txt", "plain");
    link_entry(&root.join("real"), &root.join("from/dir")).expect("directory link");
    link_entry(&tool, &root.join("from/tool")).expect("file link");
    copy(&root.join("from"), &root.join("made/on/demand")).expect("copy a tree");
    copy(&root.join("from/tool"), &root.join("one/file/tool")).expect("copy a file");
    fs::remove_dir_all(root.join("real")).expect("remove the link targets");
    for (rel, body) in [
        ("made/on/demand/plain.txt", "plain"),
        ("made/on/demand/tool", "body"),
        ("made/on/demand/dir/deep/tool", "body"),
        ("one/file/tool", "body"),
    ] {
        assert_eq!(read_file(root, rel), body, "{rel}");
        assert!(!is_link(&root.join(rel)), "{rel}");
    }
    let copied = fs::metadata(root.join("made/on/demand/tool")).expect("copied tool");
    assert_eq!(is_executable(&copied), executable);
}

#[test]
fn a_copy_replaces_links_and_read_only_files() {
    let scratch = tempdir("dx-tree-replace-");
    let root = scratch.path();
    for name in ["dangling", "linked", "locked"] {
        write_file(root, &format!("from/{name}"), "new");
    }
    write_file(root, "outside", "outside");
    write_file(root, "to/locked", "old");
    let locked = root.join("to/locked");
    let mut permissions = fs::metadata(&locked).expect("locked").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&locked, permissions).expect("read-only");
    link_file(&root.join("outside"), &root.join("to/linked")).expect("link");
    #[cfg(unix)]
    link_file(&root.join("missing"), &root.join("to/dangling")).expect("dangling link");
    dx_test_scratch::obey_permissions();
    copy(&root.join("from"), &root.join("to")).expect("copy over");
    for name in ["dangling", "linked", "locked"] {
        assert_eq!(read_file(root, &format!("to/{name}")), "new", "{name}");
    }
    assert_eq!(read_file(root, "outside"), "outside");
    assert!(!root.join("missing").exists());
}

#[test]
fn an_error_names_the_entry_that_failed() {
    let scratch = tempdir("dx-tree-error-");
    let root = scratch.path();
    let (from, to) = (root.join("from"), root.join("to"));
    let (file, taken) = (from.join("deep").join("file"), to.join("deep").join("file"));
    write_file(root, "from/deep/file", "file");
    fs::create_dir_all(&taken).expect("a directory in the way");
    let (missing, below) = (root.join("missing"), file.join("below"));
    for ((source, target), (failed_source, failed_target)) in [
        ((&missing, &to), (&missing, &to)),
        ((&from, &below), (&from, &below)),
        ((&from, &to), (&file, &taken)),
    ] {
        let error = copy(source, target).expect_err("a failed copy").to_string();
        let named = format!(
            "copy {} to {}: ",
            failed_source.display(),
            failed_target.display()
        );
        assert!(error.starts_with(&named), "{error}");
    }
    let error = copy(&missing, &to).expect_err("a missing source");
    assert_eq!(error.kind(), ErrorKind::NotFound);
}
