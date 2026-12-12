use dx_os_sys_core::fs::{is_link, link_dir, symlink_file};
use dx_path::host::Os;
use std::fs;
use std::io;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Directory,
    File,
    Link,
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinkPolicy {
    LinkOrCopy,
    RequireLink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mechanism {
    Copied,
    Linked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PointerKind {
    Directory,
    File,
}

#[inline]
pub fn classify(path: &Path) -> io::Result<EntryKind> {
    match fs::symlink_metadata(path) {
        Ok(_) if is_link(path) => Ok(EntryKind::Link),
        Ok(meta) if meta.is_dir() => Ok(EntryKind::Directory),
        Ok(_) => Ok(EntryKind::File),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(EntryKind::Missing),
        Err(err) => Err(err),
    }
}

#[inline]
pub fn materialize_file(
    source: &Path,
    destination: &Path,
    policy: LinkPolicy,
) -> io::Result<Mechanism> {
    materialize_file_with(source, destination, policy, &symlink_file)
}

#[inline]
pub fn materialize_file_with(
    source: &Path,
    destination: &Path,
    policy: LinkPolicy,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<Mechanism> {
    match classify(source)? {
        EntryKind::File | EntryKind::Link => {}
        EntryKind::Missing => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("source {} does not exist", source.display()),
            ));
        }
        EntryKind::Directory => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("source {} is a directory", source.display()),
            ));
        }
    }
    match classify(destination)? {
        EntryKind::Missing | EntryKind::File => {}
        EntryKind::Link => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "destination {} is a link; refusing to write through it",
                    destination.display()
                ),
            ));
        }
        EntryKind::Directory => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "destination {} is a directory; refusing to replace a tree",
                    destination.display()
                ),
            ));
        }
    }
    if matches!(policy, LinkPolicy::LinkOrCopy) {
        match link(source, destination) {
            Ok(()) => return Ok(Mechanism::Linked),
            Err(_) => return copy_file(source, destination),
        }
    }
    link(source, destination)?;
    Ok(Mechanism::Linked)
}

#[inline]
pub fn remove_managed(path: &Path) -> io::Result<()> {
    match classify(path)? {
        EntryKind::Missing => Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} does not exist", path.display()),
        )),
        EntryKind::Directory => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is a directory; remove the tree deliberately instead",
                path.display()
            ),
        )),
        EntryKind::File => fs::remove_file(path),
        EntryKind::Link => unlink_entry(path),
    }
}

fn copy_file(source: &Path, destination: &Path) -> io::Result<Mechanism> {
    let input = crate::open_source(source)?;
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = tempfile::Builder::new()
        .prefix(&crate::staging_prefix(destination))
        .suffix(crate::STAGING_SUFFIX)
        .tempfile_in(parent)?;
    crate::persist_copy(input, staging, destination, crate::Durability::Unsynced)
        .map(|()| Mechanism::Copied)
}

#[inline]
pub fn create_pointer(target: &Path, pointer: &Path, kind: PointerKind) -> io::Result<()> {
    match kind {
        PointerKind::File => file_pointer(target, pointer, cfg!(windows)),
        PointerKind::Directory => link_dir(target, pointer),
    }
}

fn file_pointer(target: &Path, pointer: &Path, hard: bool) -> io::Result<()> {
    if !hard {
        return symlink_file(target, pointer);
    }
    let resolved = pointer
        .parent()
        .map_or_else(|| target.to_path_buf(), |parent| parent.join(target));
    fs::hard_link(&resolved, pointer).or_else(|_| fs::copy(&resolved, pointer).map(drop))
}

#[derive(Debug)]
pub enum LeafError {
    Replace(io::Error),
    Link(io::Error),
}

#[inline]
pub fn link_leaf(artifact: &Path, leaf: &Path, os: Os) -> Result<(), LeafError> {
    if fs::symlink_metadata(leaf).is_ok() {
        if leaf_current(artifact, leaf, os) {
            return Ok(());
        }
        fs::remove_file(leaf).map_err(LeafError::Replace)?;
    }
    file_pointer(artifact, leaf, os == Os::Windows).map_err(LeafError::Link)
}

fn leaf_current(artifact: &Path, leaf: &Path, os: Os) -> bool {
    if os == Os::Windows {
        matches!((fs::read(leaf), fs::read(artifact)), (Ok(left), Ok(right)) if left == right)
    } else {
        fs::read_link(leaf).is_ok_and(|current| current == artifact)
    }
}

#[inline]
pub fn replace_pointer(target: &Path, pointer: &Path, kind: PointerKind) -> io::Result<()> {
    let parent = pointer
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(crate::long_path(parent)?)?;
    let ((), stage) = tempfile::Builder::new()
        .prefix(&crate::staging_prefix(pointer))
        .suffix(crate::STAGING_SUFFIX)
        .make_in(crate::long_path(parent)?, |path| {
            create_pointer(target, path, kind)
        })?
        .keep()?;
    publish_pointer(&stage, pointer, kind, cfg!(windows))
}

pub(crate) fn publish_pointer(
    stage: &Path,
    pointer: &Path,
    kind: PointerKind,
    clear_directory_link: bool,
) -> io::Result<()> {
    let cleared = if clear_directory_link && kind == PointerKind::Directory {
        match classify(pointer)? {
            EntryKind::Link => unlink_entry(pointer),
            EntryKind::Directory | EntryKind::File | EntryKind::Missing => Ok(()),
        }
    } else {
        Ok(())
    };
    cleared
        .and_then(|()| fs::rename(stage, pointer))
        .inspect_err(|_| {
            drop(remove_managed(stage));
        })
}

fn unlink_entry(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;

        const DIRECTORY_ATTRIBUTE: u32 = 0x10;
        if fs::symlink_metadata(path)?.file_attributes() & DIRECTORY_ATTRIBUTE != 0 {
            return fs::remove_dir(path);
        }
        fs::remove_file(path)
    }

    #[cfg(unix)]
    {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::scratch;

    fn refuses_link(_target: &Path, _pointer: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "symlink creation needs privileges",
        ))
    }

    fn skip_without_link_privileges(result: &io::Result<()>) -> bool {
        if result.is_ok() {
            return false;
        } // LCOV_EXCL_LINE - reason: hosts that refuse links, issue: 8104
        // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
        true
        // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
    }

    #[test]
    fn hard_file_pointer_resolves_relative_targets_without_a_symlink() {
        let scratch = scratch("dx-fs-hard-pointer-").unwrap();
        fs::write(scratch.path().join("real.txt"), b"payload").expect("write");
        let pointer = scratch.path().join("pointer.txt");
        file_pointer(Path::new("real.txt"), &pointer, true).expect("pointer");
        assert_eq!(classify(&pointer).expect("kind"), EntryKind::File);
        assert_eq!(fs::read(&pointer).expect("read"), b"payload");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn soft_file_pointer_is_a_link() {
        let scratch = scratch("dx-fs-soft-pointer-").unwrap();
        fs::write(scratch.path().join("real.txt"), b"payload").expect("write");
        let pointer = scratch.path().join("pointer.txt");
        file_pointer(Path::new("real.txt"), &pointer, false).expect("pointer");
        assert_eq!(classify(&pointer).expect("kind"), EntryKind::Link);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn publish_pointer_clears_a_directory_link_before_the_swap() {
        let scratch = scratch("dx-fs-publish-pointer-").unwrap();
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
        let scratch = scratch("dx-fs-publish-fail-").unwrap();
        let real = scratch.path().join("real");
        fs::create_dir_all(real.join("occupied")).expect("occupied");
        let stage = scratch.path().join("stage");
        create_pointer(&real, &stage, PointerKind::Directory).expect("stage");
        assert!(
            publish_pointer(&stage, &real.join("occupied"), PointerKind::Directory, true).is_err()
        );
        assert_eq!(classify(&stage).expect("stage"), EntryKind::Missing);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn classifies_regular_entries_without_following_links() {
        let scratch = scratch("dx-fs-classify-").unwrap();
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
        let scratch = scratch("dx-fs-classify-link-").unwrap();
        let outside = scratch.path().join("outside");
        fs::create_dir_all(&outside).expect("outside dir");
        let file = scratch.path().join("f.txt");
        fs::write(&file, b"f\n").expect("outside file");
        let file_link = scratch.path().join("file-link");
        let dir_link = scratch.path().join("dir-link");
        let dangling = scratch.path().join("dangling");
        symlink_file(&file, &file_link).expect("file link");
        link_dir(&outside, &dir_link).expect("dir link");
        symlink_file(&scratch.path().join("gone"), &dangling).expect("dangling");
        assert_eq!(classify(&file_link).expect("file link"), EntryKind::Link);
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
    #[cfg(unix)]
    fn classify_reports_a_path_under_a_file() {
        let scratch = scratch("dx-fs-classify-under-file-").unwrap();
        let file = scratch.path().join("file.txt");
        fs::write(&file, b"x\n").expect("file");
        let err = classify(&file.join("child.txt")).expect_err("a file has no children");
        assert_eq!(err.kind(), io::ErrorKind::NotADirectory);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn classify_reports_an_invalid_path() {
        let err = classify(Path::new("bad\0name")).expect_err("a NUL byte is not a path");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn materializes_by_copy_when_the_link_fails() {
        let scratch = scratch("dx-fs-link-fallback-").unwrap();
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
        let scratch = scratch("dx-fs-materialize-").unwrap();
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
        let scratch = scratch("dx-fs-materialize-link-").unwrap();
        let source = scratch.path().join("source.toml");
        fs::write(&source, b"config = true\n").expect("source");
        let destination = scratch.path().join("linked.toml");
        assert_eq!(
            materialize_file(&source, &destination, LinkPolicy::LinkOrCopy).expect("link"),
            Mechanism::Linked
        );
        assert_eq!(fs::read_link(&destination).expect("link identity"), source);
        assert_eq!(classify(&destination).expect("link"), EntryKind::Link);
        fs::write(&source, b"config = false\n").expect("rewrite source");
        assert_eq!(
            fs::read(&destination).expect("linked bytes"),
            b"config = false\n",
            "the link keeps naming the source"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn copied_executables_stay_executable() {
        use dx_testing::CommandExt as _;
        use std::process;

        let scratch = scratch("dx-fs-materialize-exec-").unwrap();
        let source = scratch.path().join("run.sh");
        fs::write(&source, b"#!/bin/sh\necho dx\n").expect("source");
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).expect("chmod source");
        }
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
        let scratch = scratch("dx-fs-require-link-").unwrap();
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
        let scratch = scratch("dx-fs-require-link-ok-").unwrap();
        let probe_source = scratch.path().join("probe.bin");
        fs::write(&probe_source, b"probe\n").expect("probe source");
        let probe_link = scratch.path().join("probe-link");
        if skip_without_link_privileges(&symlink_file(&probe_source, &probe_link)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        remove_managed(&probe_link).expect("remove probe link");
        let source = scratch.path().join("pointer.bin");
        fs::write(&source, b"tool\n").expect("source");
        let destination = scratch.path().join("current");
        assert_eq!(
            materialize_file(&source, &destination, LinkPolicy::RequireLink)
                .expect("required link"),
            Mechanism::Linked
        );
        assert_eq!(fs::read_link(&destination).expect("link identity"), source);
        assert_eq!(classify(&destination).expect("link"), EntryKind::Link);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn replaces_an_existing_destination_with_a_copy() {
        let scratch = scratch("dx-fs-replace-").unwrap();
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
        let scratch = scratch("dx-fs-dir-dest-").unwrap();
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
        let scratch = scratch("dx-fs-link-dest-").unwrap();
        let source = scratch.path().join("source.toml");
        fs::write(&source, b"config = true\n").expect("source");
        let outside = scratch.path().join("outside.toml");
        fs::write(&outside, b"secret\n").expect("outside");
        let destination = scratch.path().join("current.toml");
        if skip_without_link_privileges(&symlink_file(&outside, &destination)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        let err = materialize_file(&source, &destination, LinkPolicy::LinkOrCopy)
            .expect_err("a managed link is never written through");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            fs::read(&outside).expect("outside"),
            b"secret\n",
            "the link target keeps its bytes"
        );
        assert_eq!(fs::read_link(&destination).expect("link survives"), outside);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn rejects_a_missing_source_and_a_directory_source() {
        let scratch = scratch("dx-fs-source-").unwrap();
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
        let scratch = scratch("dx-fs-parent-").unwrap();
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

    #[cfg(unix)]
    fn chmod(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[test]
    #[cfg(unix)]
    fn replaces_a_read_only_destination() {
        let scratch = scratch("dx-fs-readonly-").unwrap();
        let source = scratch.path().join("source.toml");
        fs::write(&source, b"config = true\n").expect("source");
        let destination = scratch.path().join("locked.toml");
        fs::write(&destination, b"stale\n").expect("existing");
        chmod(&destination, 0o444);
        let mechanism = materialize_file(&source, &destination, LinkPolicy::LinkOrCopy)
            .expect("a read-only destination is replaced");
        assert_eq!(mechanism, Mechanism::Copied);
        assert_eq!(fs::read(&destination).expect("bytes"), b"config = true\n");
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
    #[cfg(unix)]
    fn copied_read_only_sources_can_be_restaged() {
        let scratch = scratch("dx-fs-readonly-source-").unwrap();
        let refuse = |_: &Path, _: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
        for (source_mode, expected) in [(0o444, 0o644), (0o555, 0o755)] {
            let source = scratch.path().join(format!("source-{source_mode:o}"));
            fs::write(&source, b"x\n").expect("source");
            chmod(&source, source_mode);
            let destination = scratch.path().join(format!("dest-{source_mode:o}"));
            for _ in 0u8..2u8 {
                let mechanism =
                    materialize_file_with(&source, &destination, LinkPolicy::LinkOrCopy, &refuse)
                        .expect("copy");
                assert_eq!(mechanism, Mechanism::Copied);
                assert_eq!(mode_of(&destination), expected);
            }
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn preserves_the_error_of_a_read_only_destination_parent() {
        let scratch = scratch("dx-fs-readonly-parent-").unwrap();
        let source = scratch.path().join("source.toml");
        fs::write(&source, b"config = true\n").expect("source");
        let parent = scratch.path().join("locked");
        fs::create_dir_all(&parent).expect("parent");
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).expect("chmod 555");
        }
        let result = materialize_file(&source, &parent.join("out.toml"), LinkPolicy::LinkOrCopy);
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&parent).expect("parent").permissions().mode();
            assert_eq!(mode & 0o777, 0o555, "the parent mode is not forced");
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).expect("chmod back");
        }
        if dx_test_scratch::running_as_root() {
            let _unused = result.expect("root writes through the mode");
        } else {
            let err = result.expect_err("a read-only parent is not forced");
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn removes_a_file_and_reports_missing_paths_and_trees() {
        let scratch = scratch("dx-fs-remove-").unwrap();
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
        let scratch = scratch("dx-fs-remove-link-").unwrap();
        let outside_file = scratch.path().join("outside.txt");
        fs::write(&outside_file, b"secret\n").expect("outside file");
        let outside_dir = scratch.path().join("outside-dir");
        fs::create_dir_all(&outside_dir).expect("outside dir");
        fs::write(outside_dir.join("inner.txt"), b"inner\n").expect("inner");
        let file_link = scratch.path().join("file-link");
        let dir_link = scratch.path().join("dir-link");
        let dangling = scratch.path().join("dangling");
        symlink_file(&outside_file, &file_link).expect("file link");
        link_dir(&outside_dir, &dir_link).expect("dir link");
        symlink_file(&scratch.path().join("gone"), &dangling).expect("dangling");
        for link in [&file_link, &dir_link, &dangling] {
            remove_managed(link).expect("remove link");
            assert_eq!(classify(link).expect("link gone"), EntryKind::Missing);
        }
        assert_eq!(fs::read(&outside_file).expect("file target"), b"secret\n");
        assert_eq!(
            fs::read(outside_dir.join("inner.txt")).expect("dir target"),
            b"inner\n"
        );
        assert!(outside_dir.is_dir(), "the directory target survives");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn replaces_directory_pointers_when_the_host_allows_links() {
        let scratch = scratch("dx-fs-dir-pointer-").unwrap();
        let first = scratch.path().join("first");
        fs::create_dir_all(&first).expect("first dir");
        let pointer = scratch.path().join("current");
        if skip_without_link_privileges(&link_dir(&first, &pointer)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        assert_eq!(classify(&pointer).expect("pointer"), EntryKind::Link);
        remove_managed(&pointer).expect("remove pointer");
        assert!(first.is_dir(), "the directory target survives removal");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn create_pointer_links_a_file() {
        let scratch = scratch("dx-fs-file-pointer-").unwrap();
        let target = scratch.path().join("target.txt");
        fs::write(&target, b"target\n").expect("target");
        let link = scratch.path().join("link");
        if skip_without_link_privileges(&create_pointer(&target, &link, PointerKind::File)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        assert_eq!(classify(&link).expect("link"), EntryKind::Link);
        assert_eq!(fs::read_link(&link).expect("identity"), target);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn link_leaf_creates_and_keeps_a_current_symlink() {
        let scratch = scratch("dx-fs-leaf-link-").unwrap();
        let artifact = scratch.path().join("artifact.txt");
        fs::write(&artifact, b"one").expect("artifact");
        let leaf = scratch.path().join("leaf");
        if skip_without_link_privileges(&link_leaf(&artifact, &leaf, Os::Linux).map_err(|error| {
            match error {
                LeafError::Replace(error) | LeafError::Link(error) => error,
            }
        })) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        assert_eq!(fs::read_link(&leaf).expect("link"), artifact);
        link_leaf(&artifact, &leaf, Os::Linux).expect("idempotent");
        assert_eq!(fs::read_link(&leaf).expect("link"), artifact);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn link_leaf_replaces_a_stale_symlink() {
        let scratch = scratch("dx-fs-leaf-stale-").unwrap();
        let first = scratch.path().join("first.txt");
        let second = scratch.path().join("second.txt");
        fs::write(&first, b"one").expect("first");
        fs::write(&second, b"two").expect("second");
        let leaf = scratch.path().join("leaf");
        if skip_without_link_privileges(&symlink_file(&first, &leaf)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        link_leaf(&second, &leaf, Os::Linux).expect("replace");
        assert_eq!(fs::read_link(&leaf).expect("link"), second);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn link_leaf_on_windows_hard_links_without_a_symlink() {
        let scratch = scratch("dx-fs-leaf-hard-").unwrap();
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
        let scratch = scratch("dx-fs-leaf-bytes-").unwrap();
        let artifact = scratch.path().join("artifact.txt");
        fs::write(&artifact, b"one").expect("artifact");
        let leaf = scratch.path().join("leaf");
        fs::write(&leaf, b"one").expect("same copy");
        let before = fs::metadata(&leaf)
            .expect("meta")
            .modified()
            .expect("mtime");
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
    fn link_leaf_reports_a_missing_artifact() {
        let scratch = scratch("dx-fs-leaf-missing-").unwrap();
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
        let scratch = scratch("dx-fs-create-pointer-").unwrap();
        let target = scratch.path().join("target");
        fs::create_dir_all(&target).expect("target dir");
        let other = scratch.path().join("other");
        fs::create_dir_all(&other).expect("other dir");
        let link = scratch.path().join("link");
        if skip_without_link_privileges(&link_dir(&target, &link)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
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
        let scratch = scratch("dx-fs-replace-pointer-").unwrap();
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
        if skip_without_link_privileges(&replace_pointer(&first, &file_link, PointerKind::File)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        replace_pointer(&second, &file_link, PointerKind::File).expect("replace file link");
        assert_eq!(fs::read_link(&file_link).expect("file link"), second);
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
        let scratch = scratch("dx-fs-replace-pointer-dir-").unwrap();
        let target = scratch.path().join("target");
        fs::create_dir_all(&target).expect("target");
        let links = scratch.path().join("links");
        let pointer = links.join("dir");
        fs::create_dir_all(&pointer).expect("real dir");
        fs::write(pointer.join("keep"), b"keep\n").expect("keep");
        let probe = links.join("probe");
        if skip_without_link_privileges(&create_pointer(&target, &probe, PointerKind::Directory)) {
            // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
            scratch.close().expect("cleanup");
            return;
            // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
        }
        remove_managed(&probe).expect("drop probe");
        drop(
            replace_pointer(&target, &pointer, PointerKind::Directory)
                .expect_err("a non-empty directory is not replaced"),
        );
        assert_eq!(fs::read(pointer.join("keep")).expect("kept"), b"keep\n");
        assert_eq!(pointer_siblings(&links), ["dir"]);
        scratch.close().expect("cleanup");
    }
}
