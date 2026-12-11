use super::support::{impact, packages};
use crate::load_graph::source::{read, read_cached};
use core::time::Duration;
use dx_test_scratch::write;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::time::SystemTime;

#[test]
fn a_settled_file_is_read_once_and_a_fresh_one_every_time() {
    let scratch = dx_test_scratch::scratch("dx-load-graph-read-cached-").unwrap();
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
    let scratch = dx_test_scratch::scratch("dx-load-graph-bzl-dir-").unwrap();
    write(scratch.path(), "patches/tar.bzl/BUILD.bazel", "").unwrap();
    assert_eq!(read(scratch.path(), "patches/tar.bzl").unwrap(), None);
}

#[test]
fn walk_skips_ignored_dirs_and_symlinks() {
    let scratch = dx_test_scratch::scratch("dx-load-skip-").unwrap();
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, ".bazelignore", "# comment\n./node_modules/\n").unwrap();
    write(root, "defs.bzl", "D = 1\n").unwrap();
    write(
        root,
        "node_modules/x/BUILD.bazel",
        "load(\"//:defs.bzl\", \"d\")\n",
    )
    .unwrap();
    write(root, "real/BUILD.bazel", "load(\"//:defs.bzl\", \"d\")\n").unwrap();
    write(root, "nested/MODULE.bazel", "module(name = \"nested\")\n").unwrap();
    write(
        root,
        "nested/BUILD.bazel",
        "load(\"@demo//:defs.bzl\", \"d\")\n",
    )
    .unwrap();
    #[cfg(unix)]
    symlink(root.join("real"), root.join("bazel-out")).expect("symlink");
    assert_eq!(
        impact(root, &["defs.bzl"], &[]),
        [packages("defs.bzl", &["//nested:all", "//real:all"])]
    );
}
