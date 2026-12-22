use super::two_uv;
use crate::dependency_sets::{DependencySetsError, MODULE_BAZEL, ResolvedSet, check_files, load};
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};

fn setup() -> (dx_test_scratch::TempDir, PathBuf, ResolvedSet) {
    let outer = dx_test_scratch::tempdir("dx-linkconf-");
    let workspace = outer.path().join("ws");
    fs::create_dir_all(&workspace).expect("ws");
    let registry = two_uv();
    let set = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    (outer, workspace, set)
}

fn link_out(outer: &Path, workspace: &Path, rel: &str) -> PathBuf {
    let outside = outer.join("outside.txt");
    fs::write(&outside, "x").expect("outside");
    let at = workspace.join(rel);
    fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
    unix_fs::symlink(&outside, at).expect("link");
    outside
}

fn is_outside(result: &Result<(), DependencySetsError>) -> bool {
    matches!(
        result,
        Err(DependencySetsError::OutsideWorkspace {
            name: _name,
            path: _path,
            rel: _rel
        })
    )
}

#[test]
fn manifest_linking_outside_is_rejected() {
    let (outer, workspace, set) = setup();
    let _output_2 = link_out(outer.path(), &workspace, &set.manifests[0]);
    assert!(is_outside(&check_files(&workspace, &set, false)));
}

#[test]
fn lock_linking_outside_is_rejected_with_and_without_need_lock() {
    let (outer, workspace, set) = setup();
    for manifest in &set.manifests {
        let at = workspace.join(manifest);
        fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
        fs::write(at, "").expect("manifest");
    }
    let _output = link_out(outer.path(), &workspace, &set.locks[0]);
    assert!(is_outside(&check_files(&workspace, &set, false)));
    assert!(is_outside(&check_files(&workspace, &set, true)));
}

#[test]
fn dangling_lock_link_is_rejected_without_need_lock() {
    let (outer, workspace, set) = setup();
    for manifest in &set.manifests {
        let at = workspace.join(manifest);
        fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
        fs::write(at, "").expect("manifest");
    }
    let at = workspace.join(&set.locks[0]);
    fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
    unix_fs::symlink(outer.path().join("nope"), at).expect("link");
    assert!(is_outside(&check_files(&workspace, &set, false)));
}

#[test]
fn lock_linking_inside_is_accepted() {
    let (_outer, workspace, set) = setup();
    for manifest in &set.manifests {
        let at = workspace.join(manifest);
        fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
        fs::write(at, "").expect("manifest");
    }
    let real = workspace.join("real.lock");
    fs::write(&real, "x").expect("real");
    let at = workspace.join(&set.locks[0]);
    fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
    unix_fs::symlink(&real, at).expect("link");
    assert_eq!(check_files(&workspace, &set, true), Ok(()));
}

#[test]
fn an_opam_directory_that_cannot_be_listed_is_reported() {
    let scratch = dx_test_scratch::tempdir("dx-linkconf-opam-");
    let root = scratch.path();
    unix_fs::symlink("app", root.join("app")).expect("link to itself");
    fs::write(
        root.join(MODULE_BAZEL),
        "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"app_opam\", lock = \"//app:opam.lock.json\")\n",
    )
    .expect("module");
    let error = load(root).expect_err("app cannot be listed");
    assert!(
        matches!(error, DependencySetsError::Read { ref rel, .. } if rel == "app"),
        "{error}"
    );
}
