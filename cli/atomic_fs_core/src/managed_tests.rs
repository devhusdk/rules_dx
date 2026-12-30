use super::*;
#[cfg(unix)]
use crate::test_util::chmod;
use crate::test_util::make_read_only;
use dx_test_scratch::tempdir;

fn refuses_link(_target: &Path, _pointer: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "symlink creation needs privileges",
    ))
}

fn assert_file_pointer(pointer: &Path, target: &Path) {
    let expected = if cfg!(windows) {
        EntryKind::File
    } else {
        EntryKind::Link
    };
    assert_eq!(classify(pointer).expect("pointer"), expected);
    if expected == EntryKind::Link {
        assert_eq!(fs::read_link(pointer).expect("identity"), target);
    }
    let resolved = pointer.parent().expect("parent").join(target);
    fs::write(&resolved, b"rewritten\n").expect("rewrite target");
    assert_eq!(
        fs::read(pointer).expect("bytes"),
        b"rewritten\n",
        "the pointer keeps naming the target"
    );
}

#[test]
fn hard_file_pointer_resolves_relative_targets_without_a_symlink() {
    let scratch = tempdir("dx-fs-hard-pointer-");
    fs::write(scratch.path().join("real.txt"), b"payload").expect("write");
    let pointer = scratch.path().join("pointer.txt");
    file_pointer(Path::new("real.txt"), &pointer, true).expect("pointer");
    assert_eq!(classify(&pointer).expect("kind"), EntryKind::File);
    assert_eq!(fs::read(&pointer).expect("read"), b"payload");
    scratch.close().expect("cleanup");
}

#[cfg(windows)]
const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

fn symlink_to_file(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link).or_else(|error| {
        if error.raw_os_error() != Some(ERROR_PRIVILEGE_NOT_HELD) {
            return Err(error);
        }
        let parent = link.parent().ok_or(error)?;
        fs::hard_link(parent.join(target), link)
    });
}

#[test]
fn hard_file_pointer_names_the_file_behind_a_relative_symlink() {
    let scratch = tempdir("dx-fs-hard-behind-link-");
    let tools = scratch.path().join("tools");
    fs::create_dir_all(&tools).expect("tools");
    fs::write(tools.join("multicall"), b"payload").expect("write");
    let alias = tools.join("alias");
    symlink_to_file(Path::new("multicall"), &alias).expect("alias");
    let pointer = scratch.path().join("pointer");
    file_pointer(&alias, &pointer, true).expect("pointer");
    assert_eq!(classify(&pointer).expect("kind"), EntryKind::File);
    assert_eq!(fs::read(&pointer).expect("read"), b"payload");
    scratch.close().expect("cleanup");
}

#[test]
fn soft_file_pointer_is_a_link() {
    let scratch = tempdir("dx-fs-soft-pointer-");
    let real = scratch.path().join("real.txt");
    fs::write(&real, b"payload").expect("write");
    let pointer = scratch.path().join("pointer.txt");
    file_pointer(&real, &pointer, false).expect("pointer");
    assert_file_pointer(&pointer, &real);
    scratch.close().expect("cleanup");
}

#[test]
fn publish_pointer_clears_a_directory_link_before_the_swap() {
    let scratch = tempdir("dx-fs-publish-pointer-");
    let first = scratch.path().join("first");
    let second = scratch.path().join("second");
    fs::create_dir_all(&first).expect("first");
    fs::create_dir_all(&second).expect("second");
    let pointer = scratch.path().join("current");
    create_pointer(&first, &pointer, PointerKind::Directory).expect("create");
    let stage = scratch.path().join("stage");
    create_pointer(&second, &stage, PointerKind::Directory).expect("stage");
    publish_pointer(&stage, &pointer, PointerKind::Directory, true).expect("publish");
    assert_eq!(fs::read_link(&pointer).expect("read"), second);
    assert_eq!(classify(&stage).expect("stage"), EntryKind::Missing);
    scratch.close().expect("cleanup");
}

#[test]
fn publish_pointer_drops_the_stage_when_the_swap_fails() {
    let scratch = tempdir("dx-fs-publish-fail-");
    let real = scratch.path().join("real");
    fs::create_dir_all(real.join("occupied")).expect("occupied");
    let stage = scratch.path().join("stage");
    create_pointer(&real, &stage, PointerKind::Directory).expect("stage");
    assert!(publish_pointer(&stage, &real.join("occupied"), PointerKind::Directory, true).is_err());
    assert_eq!(classify(&stage).expect("stage"), EntryKind::Missing);
    scratch.close().expect("cleanup");
}

#[test]
fn classifies_regular_entries_without_following_links() {
    let scratch = tempdir("dx-fs-classify-");
    let file = scratch.path().join("a.txt");
    fs::write(&file, b"a\n").expect("write file");
    let dir = scratch.path().join("d");
    fs::create_dir_all(&dir).expect("create dir");
    assert_eq!(classify(&file).expect("file"), EntryKind::File);
    assert_eq!(classify(&dir).expect("dir"), EntryKind::Directory);
    assert_eq!(
        classify(&scratch.path().join("absent")).expect("missing"),
        EntryKind::Missing
    );
    assert_eq!(
        classify(scratch.path()).expect("root"),
        EntryKind::Directory
    );
    scratch.close().expect("cleanup");
}

#[test]
fn classifies_links_and_dangling_links() {
    let scratch = tempdir("dx-fs-classify-link-");
    let outside = scratch.path().join("outside");
    fs::create_dir_all(&outside).expect("outside dir");
    let dir_link = scratch.path().join("dir-link");
    let dangling = scratch.path().join("dangling");
    link_dir(&outside, &dir_link).expect("dir link");
    link_dir(&scratch.path().join("gone"), &dangling).expect("dangling");
    assert_eq!(
        classify(&dir_link).expect("dir link"),
        EntryKind::Link,
        "a directory link is a link, not a directory"
    );
    assert_eq!(classify(&dangling).expect("dangling"), EntryKind::Link);
    assert!(!scratch.path().join("gone").exists());
    scratch.close().expect("cleanup");
}

#[test]
fn classify_reports_a_path_under_a_file() {
    let scratch = tempdir("dx-fs-classify-under-file-");
    let file = scratch.path().join("file.txt");
    fs::write(&file, b"x\n").expect("file");
    let expected = if cfg!(windows) {
        Ok(EntryKind::Missing)
    } else {
        Err(io::ErrorKind::NotADirectory)
    };
    assert_eq!(
        classify(&file.join("child.txt")).map_err(|error| error.kind()),
        expected
    );
    scratch.close().expect("cleanup");
}

#[test]
fn classify_reports_an_invalid_path() {
    let err = classify(Path::new("bad\0name")).expect_err("a NUL byte is not a path");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn materializes_by_copy_when_the_link_fails() {
    let scratch = tempdir("dx-fs-link-fallback-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("current.toml");
    assert_eq!(
        materialize_file_with(&source, &destination, LinkPolicy::LinkOrCopy, &refuses_link)
            .expect("copy fallback"),
        Mechanism::Copied
    );
    assert_eq!(classify(&destination).expect("copy"), EntryKind::File);
    scratch.close().expect("cleanup");
}

#[test]
fn materializes_bytes_and_reports_the_mechanism() {
    let scratch = tempdir("dx-fs-materialize-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("nested").join("copy.toml");
    fs::create_dir_all(destination.parent().expect("parent")).expect("parent");
    assert_eq!(
        materialize_file_with(&source, &destination, LinkPolicy::LinkOrCopy, &refuses_link)
            .expect("copy fallback"),
        Mechanism::Copied
    );
    assert_eq!(
        fs::read(&destination).expect("copied bytes"),
        b"config = true\n"
    );
    assert_eq!(classify(&destination).expect("copy"), EntryKind::File);
    scratch.close().expect("cleanup");
}

#[test]
fn prefers_a_link_and_keeps_its_identity() {
    let scratch = tempdir("dx-fs-materialize-link-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("linked.toml");
    assert_eq!(
        materialize_file(&source, &destination, LinkPolicy::LinkOrCopy).expect("link"),
        Mechanism::Linked
    );
    assert_file_pointer(&destination, &source);
    scratch.close().expect("cleanup");
}

#[test]
#[cfg(unix)]
fn copied_executables_stay_executable() {
    use dx_testing::CommandExt as _;
    use std::process;

    let scratch = tempdir("dx-fs-materialize-exec-");
    let source = scratch.path().join("run.sh");
    fs::write(&source, b"#!/bin/sh\necho dx\n").expect("source");
    chmod(&source, 0o755);
    let destination = scratch.path().join("copied.sh");
    assert_eq!(
        materialize_file_with(&source, &destination, LinkPolicy::LinkOrCopy, &refuses_link)
            .expect("copy fallback"),
        Mechanism::Copied
    );
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            fs::metadata(&destination)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777,
            0o755,
            "the fallback keeps the executable mode"
        );
    }
    let output = process::Command::new(&destination)
        .run_output()
        .expect("run the copied script");
    assert!(output.status.success(), "copied script runs");
    assert_eq!(output.stdout, b"dx\n");
    scratch.close().expect("cleanup");
}

#[test]
fn rejects_a_refused_link_when_identity_is_required() {
    let scratch = tempdir("dx-fs-require-link-");
    let source = scratch.path().join("pointer.bin");
    fs::write(&source, b"tool\n").expect("source");
    let destination = scratch.path().join("current");
    let err = materialize_file_with(
        &source,
        &destination,
        LinkPolicy::RequireLink,
        &refuses_link,
    )
    .expect_err("no copy may stand in for a link");
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(err.to_string(), "symlink creation needs privileges");
    assert_eq!(
        classify(&destination).expect("destination"),
        EntryKind::Missing,
        "a required link never leaves a copy behind"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn materialize_required_link_keeps_its_identity() {
    let scratch = tempdir("dx-fs-require-link-ok-");
    let source = scratch.path().join("pointer.bin");
    fs::write(&source, b"tool\n").expect("source");
    let destination = scratch.path().join("current");
    assert_eq!(
        materialize_file(&source, &destination, LinkPolicy::RequireLink).expect("required link"),
        Mechanism::Linked
    );
    assert_file_pointer(&destination, &source);
    scratch.close().expect("cleanup");
}

#[test]
fn replaces_an_existing_destination_with_a_copy() {
    let scratch = tempdir("dx-fs-replace-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("existing.toml");
    fs::write(&destination, b"stale\n").expect("existing");
    assert_eq!(
        materialize_file(&source, &destination, LinkPolicy::LinkOrCopy).expect("replace"),
        Mechanism::Copied,
        "an occupied name cannot become a link, so the fallback copies"
    );
    assert_eq!(
        fs::read(&destination).expect("replaced bytes"),
        b"config = true\n"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn refuses_a_directory_destination_and_keeps_the_tree() {
    let scratch = tempdir("dx-fs-dir-dest-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("kept");
    fs::create_dir_all(&destination).expect("destination dir");
    fs::write(destination.join("inner.toml"), b"inner\n").expect("inner");
    let err = materialize_file(&source, &destination, LinkPolicy::LinkOrCopy)
        .expect_err("a tree is never replaced");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        fs::read(destination.join("inner.toml")).expect("inner kept"),
        b"inner\n"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn refuses_a_link_destination_and_keeps_the_target() {
    let scratch = tempdir("dx-fs-link-dest-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let outside = scratch.path().join("outside");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("inner.toml"), b"secret\n").expect("inner");
    let destination = scratch.path().join("current.toml");
    link_dir(&outside, &destination).expect("link");
    let err = materialize_file(&source, &destination, LinkPolicy::LinkOrCopy)
        .expect_err("a managed link is never written through");
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        fs::read(outside.join("inner.toml")).expect("inner"),
        b"secret\n",
        "the link target keeps its bytes"
    );
    assert_eq!(fs::read_link(&destination).expect("link survives"), outside);
    scratch.close().expect("cleanup");
}

#[test]
fn rejects_a_missing_source_and_a_directory_source() {
    let scratch = tempdir("dx-fs-source-");
    let destination = scratch.path().join("out.toml");
    let err = materialize_file(
        &scratch.path().join("absent"),
        &destination,
        LinkPolicy::LinkOrCopy,
    )
    .expect_err("missing source");
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    assert_eq!(
        classify(&destination).expect("destination"),
        EntryKind::Missing
    );
    let dir_err = materialize_file(scratch.path(), &destination, LinkPolicy::LinkOrCopy)
        .expect_err("directory source");
    assert_eq!(dir_err.kind(), io::ErrorKind::InvalidInput);
    scratch.close().expect("cleanup");
}

#[test]
fn reports_a_missing_destination_parent() {
    let scratch = tempdir("dx-fs-parent-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("absent").join("out.toml");
    for policy in [LinkPolicy::LinkOrCopy, LinkPolicy::RequireLink] {
        let err = materialize_file(&source, &destination, policy).expect_err("no parent");
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{policy:?}");
    }
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

#[test]
fn replaces_a_read_only_destination() {
    let scratch = tempdir("dx-fs-readonly-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let destination = scratch.path().join("locked.toml");
    fs::write(&destination, b"stale\n").expect("existing");
    make_read_only(&destination);
    let mechanism = materialize_file(&source, &destination, LinkPolicy::LinkOrCopy)
        .expect("a read-only destination is replaced");
    assert_eq!(mechanism, Mechanism::Copied);
    assert_eq!(fs::read(&destination).expect("bytes"), b"config = true\n");
    #[cfg(unix)]
    assert_eq!(mode_of(&destination), 0o644);
    let mut names: Vec<_> = fs::read_dir(scratch.path())
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["locked.toml", "source.toml"]);
    scratch.close().expect("cleanup");
}

#[test]
fn copied_read_only_sources_can_be_restaged() {
    let scratch = tempdir("dx-fs-readonly-source-");
    for (name, executable) in [("data", false), ("tool", true)] {
        let source = scratch.path().join(name);
        fs::write(&source, b"x\n").expect("source");
        let opened = fs::File::open(&source).expect("open source");
        dx_os_sys_core::fs::set_file_executable(&opened, executable).expect("mode");
        make_read_only(&source);
        let destination = scratch.path().join(format!("{name}-copy"));
        for _ in 0u8..2u8 {
            let mechanism =
                materialize_file_with(&source, &destination, LinkPolicy::LinkOrCopy, &refuses_link)
                    .expect("copy");
            assert_eq!(mechanism, Mechanism::Copied);
            let copied = fs::metadata(&destination).expect("copy");
            assert!(!copied.permissions().readonly(), "{name}");
            #[cfg(unix)]
            assert_eq!(
                mode_of(&destination),
                if executable { 0o755 } else { 0o644 }
            );
        }
    }
    scratch.close().expect("cleanup");
}

#[test]
#[cfg(unix)]
fn preserves_the_error_of_a_read_only_destination_parent() {
    let scratch = tempdir("dx-fs-readonly-parent-");
    let source = scratch.path().join("source.toml");
    fs::write(&source, b"config = true\n").expect("source");
    let parent = scratch.path().join("locked");
    fs::create_dir_all(&parent).expect("parent");
    chmod(&parent, 0o555);
    dx_test_scratch::obey_permissions();
    let result = materialize_file(&source, &parent.join("out.toml"), LinkPolicy::LinkOrCopy);
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&parent).expect("parent").permissions().mode();
        assert_eq!(mode & 0o777, 0o555, "the parent mode is not forced");
        chmod(&parent, 0o755);
    }
    let err = result.expect_err("a read-only parent is not forced");
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    scratch.close().expect("cleanup");
}

#[test]
fn removes_a_file_and_reports_missing_paths_and_trees() {
    let scratch = tempdir("dx-fs-remove-");
    let file = scratch.path().join("plain.txt");
    fs::write(&file, b"x\n").expect("write");
    remove_managed(&file).expect("remove file");
    assert_eq!(classify(&file).expect("gone"), EntryKind::Missing);
    let err = remove_managed(&file).expect_err("missing is not a removal");
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    let dir = scratch.path().join("tree");
    fs::create_dir_all(&dir).expect("tree");
    fs::write(dir.join("inner"), b"x\n").expect("inner");
    let tree_err = remove_managed(&dir).expect_err("a tree is never removed");
    assert_eq!(tree_err.kind(), io::ErrorKind::InvalidInput);
    assert!(dir.join("inner").exists(), "the tree survives");
    scratch.close().expect("cleanup");
}

#[test]
fn removes_links_without_following_them() {
    let scratch = tempdir("dx-fs-remove-link-");
    let outside_dir = scratch.path().join("outside-dir");
    fs::create_dir_all(&outside_dir).expect("outside dir");
    fs::write(outside_dir.join("inner.txt"), b"inner\n").expect("inner");
    let dir_link = scratch.path().join("dir-link");
    let dangling = scratch.path().join("dangling");
    link_dir(&outside_dir, &dir_link).expect("dir link");
    link_dir(&scratch.path().join("gone"), &dangling).expect("dangling");
    for link in [&dir_link, &dangling] {
        remove_managed(link).expect("remove link");
        assert_eq!(classify(link).expect("link gone"), EntryKind::Missing);
    }
    assert_eq!(
        fs::read(outside_dir.join("inner.txt")).expect("dir target"),
        b"inner\n"
    );
    assert!(outside_dir.is_dir(), "the directory target survives");
    scratch.close().expect("cleanup");
}

#[test]
fn a_link_is_removed_as_the_kind_of_entry_it_is() {
    let scratch = tempdir("dx-fs-remove-kind-");
    let file = scratch.path().join("file");
    let dir = scratch.path().join("dir");
    fs::write(&file, b"x\n").expect("file");
    fs::create_dir_all(&dir).expect("dir");
    drop(remove_link(&dir, false).expect_err("a directory entry is not a file"));
    drop(remove_link(&file, true).expect_err("a file entry is not a directory"));
    remove_link(&file, is_directory_entry(&file).expect("file kind")).expect("file entry");
    remove_link(&dir, is_directory_entry(&dir).expect("dir kind")).expect("directory entry");
    assert_eq!(classify(&file).expect("file gone"), EntryKind::Missing);
    assert_eq!(classify(&dir).expect("dir gone"), EntryKind::Missing);
    scratch.close().expect("cleanup");
}

#[test]
fn removing_a_directory_pointer_keeps_its_target() {
    let scratch = tempdir("dx-fs-dir-pointer-");
    let first = scratch.path().join("first");
    fs::create_dir_all(&first).expect("first dir");
    let pointer = scratch.path().join("current");
    link_dir(&first, &pointer).expect("link");
    assert_eq!(classify(&pointer).expect("pointer"), EntryKind::Link);
    remove_managed(&pointer).expect("remove pointer");
    assert!(first.is_dir(), "the directory target survives removal");
    scratch.close().expect("cleanup");
}

#[test]
fn create_pointer_links_a_file() {
    let scratch = tempdir("dx-fs-file-pointer-");
    let target = scratch.path().join("target.txt");
    fs::write(&target, b"target\n").expect("target");
    let link = scratch.path().join("link");
    create_pointer(&target, &link, PointerKind::File).expect("link");
    assert_file_pointer(&link, &target);
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
#[test]
fn link_leaf_creates_and_keeps_a_current_symlink() {
    let scratch = tempdir("dx-fs-leaf-link-");
    let artifact = scratch.path().join("artifact.txt");
    fs::write(&artifact, b"one").expect("artifact");
    let leaf = scratch.path().join("leaf");
    link_leaf(&artifact, &leaf, Os::Linux).expect("link");
    assert_eq!(fs::read_link(&leaf).expect("link"), artifact);
    link_leaf(&artifact, &leaf, Os::Linux).expect("idempotent");
    assert_eq!(fs::read_link(&leaf).expect("link"), artifact);
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
#[test]
fn link_leaf_replaces_a_stale_symlink() {
    let scratch = tempdir("dx-fs-leaf-stale-");
    let first = scratch.path().join("first.txt");
    let second = scratch.path().join("second.txt");
    fs::write(&first, b"one").expect("first");
    fs::write(&second, b"two").expect("second");
    let leaf = scratch.path().join("leaf");
    link_file(&first, &leaf).expect("stale link");
    link_leaf(&second, &leaf, Os::Linux).expect("replace");
    assert_eq!(fs::read_link(&leaf).expect("link"), second);
    scratch.close().expect("cleanup");
}

#[test]
fn link_leaf_on_windows_hard_links_without_a_symlink() {
    let scratch = tempdir("dx-fs-leaf-hard-");
    let artifact = scratch.path().join("artifact.txt");
    fs::write(&artifact, b"one").expect("artifact");
    let leaf = scratch.path().join("leaf");
    link_leaf(&artifact, &leaf, Os::Windows).expect("link");
    assert_eq!(classify(&leaf).expect("kind"), EntryKind::File);
    assert_eq!(fs::read(&leaf).expect("bytes"), b"one");
    scratch.close().expect("cleanup");
}

#[test]
fn link_leaf_on_windows_keeps_equal_bytes_and_replaces_different_bytes() {
    let scratch = tempdir("dx-fs-leaf-bytes-");
    let artifact = scratch.path().join("artifact.txt");
    fs::write(&artifact, b"one").expect("artifact");
    let leaf = scratch.path().join("leaf");
    fs::write(&leaf, b"one").expect("same copy");
    let before = std::time::SystemTime::UNIX_EPOCH;
    fs::File::options()
        .write(true)
        .open(&leaf)
        .and_then(|file| file.set_modified(before))
        .expect("age the copy");
    link_leaf(&artifact, &leaf, Os::Windows).expect("keep");
    assert_eq!(
        fs::metadata(&leaf)
            .expect("meta")
            .modified()
            .expect("mtime"),
        before
    );
    fs::write(&leaf, b"old").expect("stale copy");
    link_leaf(&artifact, &leaf, Os::Windows).expect("replace");
    assert_eq!(fs::read(&leaf).expect("bytes"), b"one");
    scratch.close().expect("cleanup");
}

#[test]
fn link_leaf_keeps_the_prior_leaf_when_the_new_one_cannot_be_made() {
    let scratch = tempdir("dx-fs-leaf-kept-");
    let leaf = scratch.path().join("leaf");
    fs::write(&leaf, b"old").expect("prior leaf");
    let gone = scratch.path().join("gone");
    assert!(matches!(
        link_leaf(&gone, &leaf, Os::Windows),
        Err(LeafError::Replace(_))
    ));
    assert_eq!(fs::read(&leaf).expect("prior leaf"), b"old");
    assert_eq!(pointer_siblings(scratch.path()), ["leaf"]);
    scratch.close().expect("cleanup");
}

#[test]
fn link_leaf_reports_a_missing_artifact() {
    let scratch = tempdir("dx-fs-leaf-missing-");
    let leaf = scratch.path().join("leaf");
    let gone = scratch.path().join("gone");
    assert!(matches!(
        link_leaf(&gone, &leaf, Os::Windows),
        Err(LeafError::Link(_))
    ));
    scratch.close().expect("cleanup");
}

#[test]
fn create_pointer_refuses_an_existing_entry() {
    let scratch = tempdir("dx-fs-create-pointer-");
    let target = scratch.path().join("target");
    fs::create_dir_all(&target).expect("target dir");
    let other = scratch.path().join("other");
    fs::create_dir_all(&other).expect("other dir");
    let link = scratch.path().join("link");
    link_dir(&target, &link).expect("link");
    let file = scratch.path().join("file");
    fs::write(&file, b"file\n").expect("file");
    drop(
        create_pointer(&other, &file, PointerKind::Directory)
            .expect_err("an existing file is not overwritten"),
    );
    assert_eq!(fs::read(&file).expect("file intact"), b"file\n");
    drop(
        create_pointer(&other, &link, PointerKind::Directory)
            .expect_err("an existing link is not overwritten"),
    );
    assert_eq!(fs::read_link(&link).expect("link intact"), target);
    scratch.close().expect("cleanup");
}

fn pointer_siblings(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn replace_pointer_swaps_file_and_directory_links() {
    let scratch = tempdir("dx-fs-replace-pointer-");
    let targets = scratch.path().join("targets");
    fs::create_dir_all(&targets).expect("targets");
    let first = targets.join("first.txt");
    let second = targets.join("second.txt");
    fs::write(&first, b"first\n").expect("first");
    fs::write(&second, b"second\n").expect("second");
    let first_dir = targets.join("first");
    let second_dir = targets.join("second");
    fs::create_dir_all(&first_dir).expect("first dir");
    fs::create_dir_all(&second_dir).expect("second dir");
    let links = scratch.path().join("links");
    let file_link = links.join("file");
    replace_pointer(&first, &file_link, PointerKind::File).expect("link");
    replace_pointer(&second, &file_link, PointerKind::File).expect("replace file link");
    assert_file_pointer(&file_link, &second);
    let dir_link = links.join("dir");
    replace_pointer(&first_dir, &dir_link, PointerKind::Directory).expect("dir link");
    replace_pointer(&second_dir, &dir_link, PointerKind::Directory).expect("replace dir link");
    assert_eq!(fs::read_link(&dir_link).expect("dir link"), second_dir);
    assert!(first_dir.is_dir(), "the old target survives");
    assert_eq!(pointer_siblings(&links), ["dir", "file"]);
    scratch.close().expect("cleanup");
}

#[test]
fn replace_pointer_keeps_a_real_directory_and_drops_the_stage() {
    let scratch = tempdir("dx-fs-replace-pointer-dir-");
    let target = scratch.path().join("target");
    fs::create_dir_all(&target).expect("target");
    let links = scratch.path().join("links");
    let pointer = links.join("dir");
    fs::create_dir_all(&pointer).expect("real dir");
    fs::write(pointer.join("keep"), b"keep\n").expect("keep");
    drop(
        replace_pointer(&target, &pointer, PointerKind::Directory)
            .expect_err("a non-empty directory is not replaced"),
    );
    assert_eq!(fs::read(pointer.join("keep")).expect("kept"), b"keep\n");
    assert_eq!(pointer_siblings(&links), ["dir"]);
    scratch.close().expect("cleanup");
}

#[test]
fn publish_pointer_restores_the_prior_link_when_the_rename_is_refused() {
    let scratch = tempdir("dx-fs-publish-restore-");
    let first = scratch.path().join("first");
    fs::create_dir_all(&first).expect("first");
    let pointer = scratch.path().join("current");
    create_pointer(&first, &pointer, PointerKind::Directory).expect("create");
    let stage = scratch.path().join("stage");
    create_pointer(&first, &stage, PointerKind::Directory).expect("stage");
    let rename = |from: &Path, to: &Path| {
        if from == stage {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        } else {
            fs::rename(from, to)
        }
    };
    let error = publish_pointer_with(&stage, &pointer, PointerKind::Directory, true, &rename)
        .expect_err("refused");
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read_link(&pointer).expect("read"), first);
    assert_eq!(classify(&stage).expect("stage"), EntryKind::Missing);
    scratch.close().expect("cleanup");
}
