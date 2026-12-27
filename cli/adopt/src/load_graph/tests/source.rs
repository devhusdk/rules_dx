use crate::load_graph::build_files::build_file_labels;
use crate::load_graph::source::{read, read_cached};
use alloc::collections::BTreeSet;
use core::time::Duration;
use dx_os_sys_core::fs::link_dir;
use dx_test_scratch::write;
use std::fs;
use std::time::SystemTime;

#[test]
fn a_settled_file_is_read_once_and_a_fresh_one_every_time() {
    let scratch = dx_test_scratch::tempdir("dx-load-graph-read-cached-");
    let path = scratch.path().join("a.bzl");
    let stamped = |text: &str, at: SystemTime| {
        fs::write(&path, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    let old = SystemTime::now() - Duration::from_secs(3600);
    stamped("a\n", old);
    assert_eq!(&*read_cached(&path).unwrap(), b"a\n");
    stamped("b\n", old);
    assert_eq!(&*read_cached(&path).unwrap(), b"a\n");
    stamped("bb\n", old);
    assert_eq!(&*read_cached(&path).unwrap(), b"bb\n");

    let now = SystemTime::now();
    stamped("c\n", now);
    assert_eq!(&*read_cached(&path).unwrap(), b"c\n");
    stamped("d\n", now);
    assert_eq!(&*read_cached(&path).unwrap(), b"d\n");
}

#[test]
fn a_directory_named_like_a_bzl_file_reads_as_absent() {
    let scratch = dx_test_scratch::tempdir("dx-load-graph-bzl-dir-");
    write(scratch.path(), "patches/tar.bzl/BUILD.bazel", "").unwrap();
    assert_eq!(read(scratch.path(), "patches/tar.bzl").unwrap(), None);
}

#[test]
fn walk_skips_ignored_dirs_and_symlinks() {
    let scratch = dx_test_scratch::tempdir("dx-load-skip-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        "REPO.bazel",
        "ignore_directories([\"**/node_modules\"])\n",
    )
    .unwrap();
    write(
        root,
        "node_modules/x/BUILD.bazel",
        "load(\"@ignored//:defs.bzl\", \"d\")\n",
    )
    .unwrap();
    write(
        root,
        "real/BUILD.bazel",
        "load(\"@real//:defs.bzl\", \"d\")\n",
    )
    .unwrap();
    write(root, "nested/MODULE.bazel", "module(name = \"nested\")\n").unwrap();
    write(
        root,
        "nested/BUILD.bazel",
        "load(\"@nested_dep//:defs.bzl\", \"d\")\n",
    )
    .unwrap();
    let outside = dx_test_scratch::tempdir("dx-load-skip-linked-");
    write(
        outside.path(),
        "BUILD.bazel",
        "load(\"@linked//:defs.bzl\", \"d\")\n",
    )
    .unwrap();
    link_dir(outside.path(), &root.join("bazel-out")).expect("symlink");
    assert_eq!(
        build_file_labels(&crate::SourceTree::changing(root))
            .unwrap()
            .loads,
        BTreeSet::from([
            "@nested_dep//:defs.bzl".to_owned(),
            "@real//:defs.bzl".to_owned(),
        ])
    );
}
