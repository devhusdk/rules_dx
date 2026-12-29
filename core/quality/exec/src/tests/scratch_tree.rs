use super::temp;
use crate::engine::without_verbatim;
use crate::scratch::Scratch;
use core::iter;
use std::fs;
use std::io::ErrorKind;
#[cfg(windows)]
use std::io::Read as _;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::{Command, Stdio};

#[test]
fn scratch_resolve_rejects_escapes_and_normalizes_dots() {
    let root = temp("resolve");
    let scratch = Scratch::create(&root).expect("scratch");
    for bad in [
        "",
        "../x",
        "a\\b",
        "/abs",
        "a\0b",
        "..",
        "a/../../x",
        "a/b/../../../x",
    ] {
        assert!(scratch.resolve(Path::new(bad)).is_err(), "{bad:?}");
    }
    for (rel, want) in [
        ("a/b.toml", "a/b.toml"),
        ("a/b/../c.rs", "a/c.rs"),
        ("./a.rs", "a.rs"),
        ("a/b/", "a/b"),
        ("a/..", ""),
    ] {
        assert_eq!(
            scratch.resolve(Path::new(rel)).expect(rel),
            scratch.root().join(want),
            "{rel}"
        );
    }
    scratch.close().expect("close");
}

#[test]
fn scratch_copy_places_a_writable_file_and_rejects_escapes() {
    let root = temp("copy");
    let source = root.join("tool.plt");
    fs::write(&source, "table").expect("source");
    let mut locked = fs::metadata(&source).expect("metadata").permissions();
    locked.set_readonly(true);
    fs::set_permissions(&source, locked).expect("read-only source");
    let scratch = Scratch::create(&root).expect("scratch");
    let staged = scratch.copy("a/b/tool.plt", &source).expect("copy");
    assert_eq!(staged, scratch.root().join("a/b/tool.plt"));
    assert_eq!(fs::read_to_string(&staged).expect("staged"), "table");
    fs::write(&staged, "changed").expect("the copy is writable");
    assert_eq!(fs::read_to_string(&source).expect("source"), "table");
    assert_eq!(
        scratch.copy("../x", &source).expect_err("escape").kind(),
        ErrorKind::InvalidInput
    );
    scratch.close().expect("close");
}

#[test]
fn a_linked_folder_leads_to_the_real_one_and_outlives_the_scratch() {
    let root = temp("package_link");
    let package = root.join("store").join("app");
    fs::create_dir_all(&package).expect("package");
    fs::write(package.join("index.js"), "kept").expect("package file");
    let scratch = Scratch::create(&root).expect("scratch");
    scratch
        .link("web/node_modules/app", &package)
        .expect("link");
    let linked = scratch.root().join("web/node_modules/app");
    assert_eq!(
        linked.canonicalize().expect("linked"),
        package.canonicalize().expect("package")
    );
    assert_eq!(
        scratch.link("../app", &package).expect_err("escape").kind(),
        ErrorKind::InvalidInput
    );
    scratch.close().expect("close");
    assert_eq!(
        fs::read_to_string(package.join("index.js")).expect("package file"),
        "kept"
    );
}

#[test]
fn scratch_names_are_distinct_prefixed_and_under_the_parent() {
    let root = temp("names");
    let canonical = root.canonicalize().expect("canonical parent");
    let scratches: Vec<Scratch> = iter::repeat_with(|| Scratch::create(&root).expect("scratch"))
        .take(64)
        .collect();
    let mut roots: Vec<PathBuf> = scratches
        .iter()
        .map(|scratch| scratch.root().to_owned())
        .collect();
    for scratch_root in &roots {
        let resolved = scratch_root.canonicalize().expect("canonical scratch");
        assert!(
            resolved.starts_with(&canonical),
            "{resolved:?} under {canonical:?}"
        );
        let name = scratch_root.file_name().expect("name").to_string_lossy();
        assert!(
            name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "a linter reads the root as a module name: {name}"
        );
    }
    roots.sort();
    roots.dedup();
    assert_eq!(roots.len(), 64, "every scratch claims a distinct tree");
}

#[test]
fn scratch_create_reports_an_unusable_parent() {
    let root = temp("missing_parent");
    let err = Scratch::create(&root.join("absent").join("child")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[test]
fn scratch_close_removes_the_tree_and_surfaces_errors() {
    let root = temp("close");
    let scratch = Scratch::create(&root).expect("scratch");
    let tree = scratch.root().to_owned();
    scratch.close().expect("close removes the tree");
    assert!(!tree.exists());
    let missing = Scratch::create(&root).expect("scratch");
    fs::remove_dir_all(missing.root()).expect("pre-remove");
    let err = missing.close().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

// Why: a virus scanner or another service can be listed next to the holder.
#[cfg(windows)]
fn names_the_holder(message: &str, path: &Path, pid: u32) -> bool {
    let start = format!("{} is in use by ", path.display());
    let holder = format!("holder.exe (pid {pid})");
    message
        .split("; ")
        .filter_map(|cause| cause.strip_prefix(&start))
        .any(|users| users.split(", ").any(|user| user == holder))
}

#[cfg(windows)]
#[test]
fn scratch_close_names_the_file_and_the_process_that_holds_it() {
    let root = temp("held");
    let scratch = Scratch::create(&root).expect("scratch");
    let program = scratch
        .copy("sub/holder.exe", &dx_testing::process_probe())
        .expect("copy the probe");
    let mut holder = Command::new(&program)
        .arg("--hold")
        .spawn()
        .expect("holder");
    let message = scratch.close().expect_err("a program runs").to_string();
    holder.kill().expect("kill");
    let _status = holder.wait().expect("wait");
    assert!(
        names_the_holder(&message, &program, holder.id()),
        "{message}"
    );
}

#[cfg(windows)]
#[test]
fn scratch_close_names_the_process_that_works_in_an_empty_directory() {
    let root = temp("cwd");
    let program = root.join("holder.exe");
    let probe = fs::read(dx_testing::process_probe()).expect("probe");
    fs::write(&program, probe).expect("copy the probe");
    let scratch = Scratch::create(&root).expect("scratch");
    let busy = scratch.root().join("busy");
    fs::create_dir_all(&busy).expect("busy");
    let mut holder = Command::new(&program)
        .args(["--stdout-text=r", "--hold"])
        .current_dir(&busy)
        .stdout(Stdio::piped())
        .spawn()
        .expect("holder");
    let mut ready = [0u8];
    holder
        .stdout
        .as_mut()
        .expect("stdout")
        .read_exact(&mut ready)
        .expect("the holder runs");
    let message = scratch
        .close()
        .expect_err("a directory is in use")
        .to_string();
    holder.kill().expect("kill");
    let _status = holder.wait().expect("wait");
    assert!(names_the_holder(&message, &busy, holder.id()), "{message}");
}

#[cfg(unix)]
#[test]
fn scratch_close_names_what_it_cannot_remove() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = temp("stuck");
    let scratch = Scratch::create(&root).expect("scratch");
    let tree = scratch.root().to_owned();
    dx_test_scratch::obey_permissions();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o500)).expect("lock the parent");
    let err = scratch.close().expect_err("the parent is read-only");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).expect("unlock the parent");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    let message = err.to_string();
    assert!(
        message.contains(&format!("still there: {} (1 of 1)", tree.display())),
        "{message}"
    );
}

#[cfg(unix)]
#[test]
fn scratch_close_removes_a_read_only_tree() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = temp("read_only");
    let scratch = Scratch::create(&root).expect("scratch");
    let tree = scratch.root().to_owned();
    let locked = tree.join("locked");
    fs::create_dir_all(&locked).expect("locked dir");
    fs::write(locked.join("file"), b"x").expect("file");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("chmod");
    dx_test_scratch::obey_permissions();
    scratch.close().expect("close clears read-only entries");
    assert!(!tree.exists());
}

#[test]
fn a_dropped_scratch_takes_its_read_only_tree_along() {
    let root = temp("dropped_read_only");
    let scratch = Scratch::create(&root).expect("scratch");
    let tree = scratch.root().to_owned();
    let locked = tree.join("locked");
    fs::create_dir_all(&locked).expect("locked dir");
    fs::write(locked.join("file"), b"x").expect("file");
    for entry in [locked.join("file"), locked] {
        let mut permissions = fs::metadata(&entry).expect("entry").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&entry, permissions).expect("read-only");
    }
    dx_test_scratch::obey_permissions();
    drop(scratch);
    assert!(!tree.exists());
}

#[test]
fn scratch_root_resolves_a_symlinked_parent() {
    let base = temp("linked");
    let real = base.join("real");
    fs::create_dir_all(&real).expect("real parent");
    let link = base.join("link");
    dx_os_sys_core::fs::link_dir(&real, &link).expect("parent link");
    let scratch = Scratch::create(&link).expect("scratch");
    assert!(scratch.root().starts_with(without_verbatim(
        real.canonicalize().expect("canonical real")
    )));
    scratch.close().expect("close");
}

#[cfg(windows)]
#[test]
fn scratch_root_is_a_drive_path_with_backslashes() {
    let base = temp("drive");
    let forward = PathBuf::from(dx_path_core::posix(&base));
    let scratch = Scratch::create(&forward).expect("scratch");
    let text = scratch.root().to_string_lossy().into_owned();
    assert!(!text.contains('/') && !text.starts_with(r"\\"), "{text}");
    scratch.close().expect("close");
}

#[cfg(unix)]
#[test]
fn scratch_never_writes_through_a_link() {
    let root = temp("write_link");
    let outside = root.join("outside");
    fs::write(&outside, "kept").expect("outside file");
    let scratch = Scratch::create(&root).expect("scratch");
    std::os::unix::fs::symlink(&outside, scratch.root().join("link")).expect("link");
    for refused in [
        scratch.write("link", b"changed"),
        scratch.copy("link", &outside),
    ] {
        assert_eq!(
            refused.expect_err("a link is refused").kind(),
            ErrorKind::InvalidInput
        );
    }
    assert_eq!(fs::read_to_string(&outside).expect("outside"), "kept");
    scratch.close().expect("close");
}

#[test]
fn scratch_never_reaches_through_a_linked_directory() {
    let root = temp("linked_directory");
    let outside = root.join("outside");
    fs::create_dir_all(&outside).expect("outside dir");
    fs::write(outside.join("kept"), "kept").expect("outside file");
    let scratch = Scratch::create(&root).expect("scratch");
    fs::create_dir_all(scratch.root().join("sub")).expect("sub");
    for link in ["evil", "sub/evil"] {
        dx_os_sys_core::fs::link_dir(&outside, &scratch.root().join(link)).expect("link");
        for name in ["pwned", "kept", "made/pwned"] {
            let rel = format!("{link}/{name}");
            for (action, outcome) in [
                ("write", scratch.write(&rel, b"pwned").map(drop)),
                ("copy", scratch.copy(&rel, &outside.join("kept")).map(drop)),
                ("remove", scratch.remove(&rel)),
            ] {
                assert_eq!(
                    outcome.expect_err("a linked directory is refused").kind(),
                    ErrorKind::InvalidInput,
                    "{action} {rel}"
                );
            }
        }
    }
    let names: Vec<_> = fs::read_dir(&outside)
        .expect("outside")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["kept"]);
    assert_eq!(
        fs::read_to_string(outside.join("kept")).expect("kept"),
        "kept"
    );
    scratch.close().expect("close");
}
