use super::*;
#[cfg(unix)]
use crate::test_util::chmod;
use crate::test_util::make_read_only;

fn dir_entries(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .expect("list dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn copy_of_a_directory_names_the_source() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let src = scratch.path().join("tree");
    fs::create_dir_all(&src).expect("dir");
    let dest = scratch.path().join("out").join("copy");
    for result in [copy_atomic(&src, &dest), copy_scratch(&src, &dest)] {
        let error = result.expect_err("a directory is not a file");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("tree"), "{error}");
    }
    assert!(!dest.exists());
}

#[test]
fn a_batch_writes_every_file_and_leaves_no_staging() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let root = scratch.path();
    fs::write(root.join("old.txt"), "before").expect("seed");
    let names: Vec<PathBuf> = (0..40)
        .map(|index| {
            root.join(format!("d{}", index % 3))
                .join(format!("{index}.txt"))
        })
        .chain([root.join("old.txt")])
        .collect();
    let files: Vec<(&Path, &[u8])> = names
        .iter()
        .map(|path| (path.as_path(), path.as_os_str().as_encoded_bytes()))
        .collect();
    write_dx_files(&files).expect("write all");
    for &(path, content) in &files {
        assert_eq!(fs::read(path).expect("read"), content);
    }
    for dir in ["d0", "d1", "d2"] {
        assert!(
            dir_entries(&root.join(dir))
                .iter()
                .all(|name| !name.ends_with(STAGING_SUFFIX)),
            "{dir}"
        );
    }
    write_dx_files(&[]).expect("nothing to write");
}

#[test]
fn a_batch_names_the_file_it_cannot_write() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let blocker = scratch.path().join("file");
    fs::write(&blocker, "x").expect("seed");
    let bad = blocker.join("under");
    let good = scratch.path().join("good");
    let (path, _error) =
        write_dx_files(&[(&good, b"g"), (&bad, b"b")]).expect_err("parent is a file");
    assert_eq!(path, bad);
    assert!(!good.exists(), "nothing lands when staging fails");
}

#[test]
fn a_failed_rename_leaves_the_earlier_files_written_and_holds_tells_them_apart() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let [first, taken, last] = ["first", "taken", "last"].map(|name| scratch.path().join(name));
    fs::create_dir_all(taken.join("kept")).expect("directory in the way");
    let files: [(&Path, &[u8]); 3] = [(&first, b"1"), (&taken, b"2"), (&last, b"3")];
    let (path, _error) = write_dx_files(&files).expect_err("a directory is in the way");
    assert_eq!(path, taken);
    assert_eq!(
        files.map(|(at, content)| holds(at, content)),
        [true, false, false]
    );
    assert!(!holds(&first, b"other"));
}

#[cfg(unix)]
#[test]
fn user_writes_go_through_links_and_name_the_path_the_caller_gave() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let root = scratch.path();
    fs::create_dir_all(root.join("kept")).expect("directory in the way");
    fs::write(root.join("real"), "old").expect("seed");
    let [link, stuck] = ["link", "stuck"].map(|name| root.join(name));
    std::os::unix::fs::symlink("real", &link).expect("link");
    std::os::unix::fs::symlink("kept", &stuck).expect("link");
    write_user_files(&[(&link, b"new")]).expect("write all");
    assert_eq!(fs::read(root.join("real")).expect("read"), b"new");
    write_user_file(&link, b"newer").expect("write");
    assert_eq!(fs::read(root.join("real")).expect("read"), b"newer");
    assert!(fs::symlink_metadata(&link).expect("stat").is_symlink());
    let (path, _error) = write_user_files(&[(&stuck, b"x")]).expect_err("a directory");
    assert_eq!(path, stuck);
}

#[test]
fn bare_file_names_share_a_directory_with_their_staging_files() {
    let target = Path::new("a.txt");
    assert!(is_staging_sibling(target, Path::new("./.a.txt.x1y2z3.tmp")));
    assert!(is_staging_sibling(target, Path::new(".a.txt.x1y2z3.tmp")));
    assert!(is_staging_sibling(
        Path::new("./a.txt"),
        Path::new(".a.txt.x1y2z3.tmp")
    ));
    assert!(!is_staging_sibling(
        target,
        Path::new("sub/.a.txt.x1y2z3.tmp")
    ));
}

#[test]
fn discard_removes_present_and_accepts_missing_paths() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let file = scratch.path().join("a.bin");
    let dir = scratch.path().join("tree");
    fs::write(&file, b"x").expect("seed file");
    fs::create_dir_all(dir.join("nested")).expect("seed dir");
    fs::write(dir.join("nested").join("b.bin"), b"y").expect("seed nested");
    discard_file(&file);
    discard_dir(&dir);
    assert!(!file.exists());
    assert!(!dir.exists());
    discard_file(&file);
    discard_dir(&dir);
}

#[test]
fn write_hint_writes_and_tolerates_a_missing_parent() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let file = scratch.path().join("holder");
    write_hint(&file, "label");
    assert_eq!(fs::read_to_string(&file).expect("read hint"), "label");
    let orphan = scratch.path().join("missing").join("holder");
    write_hint(&orphan, "label");
    assert!(!orphan.exists());
}

#[test]
fn staged_file_commit_replaces_dest() {
    use std::io::Write as _;
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let dest = scratch.path().join("out").join("a.bin");
    write_dx_file(&dest, b"old").expect("seed");
    let mut staged = StagedFile::create(&dest).expect("stage");
    staged.file_mut().write_all(b"new").expect("write");
    assert_eq!(fs::read(&dest).expect("read"), b"old");
    staged.commit().expect("commit");
    assert_eq!(fs::read(&dest).expect("read"), b"new");
    assert_eq!(
        dir_entries(&scratch.path().join("out")),
        vec!["a.bin".to_owned()]
    );
}

#[test]
fn staged_file_commit_as_names_dest_after_writing() {
    use std::io::Write as _;
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let first = StagedFile::create(&scratch.path().join(".layer")).expect("stage");
    let mut second = StagedFile::create(&scratch.path().join(".layer")).expect("stage");
    assert_ne!(first.path(), second.path());
    assert_eq!(
        first.path().parent(),
        Some(dx_path_core::verbatim(scratch.path()).as_path())
    );
    drop(first);
    second.file_mut().write_all(b"blob").expect("write");
    let dest = scratch.path().join("abc");
    second.commit_as(&dest).expect("commit");
    assert_eq!(fs::read(&dest).expect("read"), b"blob");
    assert_eq!(dir_entries(scratch.path()), vec!["abc".to_owned()]);
}

#[test]
fn staged_file_commit_new_keeps_a_file_that_is_already_there() {
    use std::io::Write as _;
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let dest = scratch.path().join("a.txt");
    for (text, created) in [("first", true), ("second", false)] {
        let mut staged = StagedFile::create(&dest).expect("stage");
        staged.file_mut().write_all(text.as_bytes()).expect("write");
        assert_eq!(dest.exists(), !created, "{text}");
        assert_eq!(staged.commit_new().expect("commit"), created, "{text}");
        assert_eq!(fs::read_to_string(&dest).expect("read"), "first");
        assert_eq!(dir_entries(scratch.path()), vec!["a.txt".to_owned()]);
    }
}

#[test]
fn seal_closes_the_write_handle_before_the_rename() {
    use std::io::Write as _;
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    for durability in [Durability::Synced, Durability::Unsynced] {
        let mut staging = staging_for(&scratch.path().join("tool")).expect("stage");
        staging.write_all(b"tool bytes\n").expect("write");
        staging.as_file().lock().expect("lock the write handle");
        let sealed = seal(staging, durability).expect("seal");
        dx_test_wait::lock_free(&sealed, dx_test_wait::time_left())
            .expect("closing the write handle frees its lock");
        assert_eq!(fs::read(&sealed).expect("read"), b"tool bytes\n");
    }
}

#[test]
fn staged_file_drop_leaves_no_sibling() {
    use std::io::Write as _;
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let dest = scratch.path().join("a.bin");
    let mut staged = StagedFile::create(&dest).expect("stage");
    staged.file_mut().write_all(b"partial").expect("write");
    drop(staged);
    assert_eq!(dir_entries(scratch.path()), Vec::<String>::new());
}

#[test]
fn writes_and_overwrites_without_stray_staging_files() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-");
    let dir = scratch.path().to_path_buf();
    let nested = dir.join("sub").join("a.txt");
    assert_eq!(
        fs::read(&nested).map_err(|error| error.kind()),
        Err(io::ErrorKind::NotFound)
    );
    write_dx_file(&nested, b"hello\n").expect("write");
    assert_eq!(fs::read(&nested).expect("read back"), b"hello\n");
    let entries: Vec<_> = fs::read_dir(dir.join("sub"))
        .expect("list target dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(entries, vec!["a.txt".to_owned()]);
    write_dx_file(&nested, b"updated\n").expect("overwrite");
    assert_eq!(fs::read(&nested).expect("read overwrite"), b"updated\n");
    let after: Vec<_> = fs::read_dir(dir.join("sub"))
        .expect("list target dir after overwrite")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(after, vec!["a.txt".to_owned()]);
    scratch.close().expect("cleanup");
}

#[test]
fn creates_parent_directories() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-parents-");
    let nested = scratch.path().join("a").join("b").join("c.txt");
    write_dx_file(&nested, b"deep\n").expect("deep write");
    assert_eq!(fs::read(&nested).expect("deep read"), b"deep\n");
    scratch.close().expect("cleanup");
}

#[test]
fn bare_name_stages_in_current_directory() {
    if env::var_os("DX_ATOMIC_FS_BARE_CHILD").is_some() {
        let bare = PathBuf::from("dx-atomic-fs-bare-tmp.txt");
        write_dx_file(&bare, b"bare\n").expect("bare write");
        assert_eq!(fs::read(&bare).expect("bare read"), b"bare\n");
        fs::remove_file(&bare).expect("bare cleanup");
        fs::write("dx-atomic-fs-bare-child-ok", b"ok").expect("sentinel");
        return;
    }
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-bare-");
    let original = env::current_dir().expect("cwd");
    let spawn = || {
        process::Command::new(env::current_exe().expect("test binary"))
            .args(["tests::bare_name_stages_in_current_directory", "--exact"])
            .current_dir(scratch.path())
            .env("DX_ATOMIC_FS_BARE_CHILD", "run")
            .run_output()
            .expect("spawn bare-path child")
    };
    let ok = spawn();
    dx_testing::assert_success(&ok);
    assert!(
        scratch.path().join("dx-atomic-fs-bare-child-ok").exists(),
        "child ran the assertions"
    );
    assert_eq!(env::current_dir().expect("cwd"), original);
    scratch.close().expect("cleanup");
}

#[test]
#[cfg(unix)]
fn preserves_existing_mode_on_overwrite() {
    {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("dx-atomic-fs-mode-");
        let executable = scratch.path().join("run.sh");
        write_dx_file(&executable, b"echo hi\n").expect("create executable");
        chmod(&executable, 0o755);
        write_dx_file(&executable, b"echo updated\n").expect("overwrite executable");
        assert_eq!(fs::read(&executable).expect("read back"), b"echo updated\n");
        assert_eq!(
            fs::metadata(&executable)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        let private = scratch.path().join("secret.txt");
        write_dx_file(&private, b"secret\n").expect("create private");
        chmod(&private, 0o600);
        write_dx_file(&private, b"rotated\n").expect("overwrite private");
        assert_eq!(fs::read(&private).expect("read back"), b"rotated\n");
        assert_eq!(
            fs::metadata(&private)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let crlf = scratch.path().join("crlf.txt");
        write_dx_file(&crlf, b"line\r\n").expect("create crlf");
        write_dx_file(&crlf, b"updated\r\n").expect("overwrite crlf");
        assert_eq!(fs::read(&crlf).expect("read back"), b"updated\r\n");
        scratch.close().expect("cleanup");
    }
}

#[test]
fn copies_replace_the_destination() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-bytes-");
    let src = scratch.path().join("src.bin");
    fs::write(&src, b"payload\n").expect("write src");
    let dest = scratch.path().join("dest.bin");
    copy_atomic(&src, &dest).expect("copy");
    copy_atomic(&src, &dest).expect("copy over");
    assert_eq!(fs::read(&dest).expect("read dest"), b"payload\n");
    scratch.close().expect("cleanup");
}

#[test]
fn round_trips_bytes() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-bytes-");
    let target = scratch.path().join("roundtrip.txt");
    write_dx_file(&target, b"hello\n").expect("write");
    assert_eq!(fs::read(&target).expect("read back"), b"hello\n");
    write_dx_file(&target, b"updated\r\n").expect("overwrite crlf");
    assert_eq!(fs::read(&target).expect("read back"), b"updated\r\n");
    write_dx_file(&target, b"no-newline").expect("overwrite bare");
    assert_eq!(fs::read(&target).expect("read back"), b"no-newline");
    scratch.close().expect("cleanup");
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

#[test]
#[cfg(unix)]
fn a_file_staged_like_a_private_one_is_private_from_the_start() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-like-");
    let source = scratch.path().join("source");
    fs::write(&source, "source\n").expect("source");
    chmod(&source, 0o600);
    let dest = scratch.path().join("dest");
    let like = fs::metadata(&source).expect("metadata").permissions();
    let staged = StagedFile::create_with(&dest, &like).expect("stage");
    assert_eq!(mode_of(staged.path()), 0o600);
    assert!(staged.commit_new().expect("commit"));
    assert_eq!(mode_of(&dest), 0o600);
}

#[test]
#[cfg(unix)]
fn writes_into_a_directory_it_cannot_read() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-write-only-dir-");
    let dir = scratch.path().join("drop");
    fs::create_dir_all(&dir).expect("mkdir");
    chmod(&dir, 0o300);
    dx_test_scratch::obey_permissions();
    let target = dir.join("out.txt");
    let first = write_dx_file(&target, b"first\n");
    let second = write_dx_file(&target, b"second\n");
    chmod(&dir, 0o755);
    first.expect("create in write-only dir");
    second.expect("replace in write-only dir");
    assert_eq!(fs::read(&target).expect("read back"), b"second\n");
    scratch.close().expect("cleanup");
}

#[test]
fn a_filesystem_that_cannot_sync_counts_as_synced() {
    sync_outcome(Ok(())).expect("sync outcome is ok");
    sync_outcome(Err(io::ErrorKind::Unsupported.into())).expect("sync outcome is ok");
    let failed = sync_outcome(Err(io::ErrorKind::Other.into())).expect_err("other errors stay");
    assert_eq!(failed.kind(), io::ErrorKind::Other);
    assert_eq!(
        cannot_sync(&io::Error::from_raw_os_error(45)),
        cfg!(target_vendor = "apple")
    );
}

#[test]
#[cfg(unix)]
fn a_directory_that_cannot_sync_counts_as_synced() {
    dir_sync_outcome(Ok(())).expect("sync outcome is ok");
    dir_sync_outcome(Err(io::ErrorKind::InvalidInput.into())).expect("sync outcome is ok");
    dir_sync_outcome(Err(io::ErrorKind::Unsupported.into())).expect("sync outcome is ok");
    let failed = dir_sync_outcome(Err(io::ErrorKind::Other.into())).expect_err("other errors stay");
    assert_eq!(failed.kind(), io::ErrorKind::Other);
}

#[test]
fn write_scratch_replaces_and_keeps_the_mode() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-scratch-");
    let target = scratch.path().join("mirror").join("a.txt");
    write_scratch(&target, b"first\n").expect("create");
    write_scratch(&target, b"second\n").expect("replace");
    assert_eq!(fs::read(&target).expect("read back"), b"second\n");
    assert_eq!(names_in(&scratch.path().join("mirror")), ["a.txt"]);
    #[cfg(unix)]
    assert_eq!(mode_of(&target), 0o644);
    scratch.close().expect("cleanup");
}

#[test]
fn staging_file_is_a_staging_sibling() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-staging-sibling-");
    let dir = scratch.path().to_path_buf();
    let target = long_path(&dir.join("out.sarif")).expect("long path");
    let staging = staging_for(&target).expect("staging");
    assert!(is_staging_sibling(&target, staging.path()));
}

#[test]
fn is_staging_sibling_rejects_other_files() {
    let target = Path::new("/w/out.sarif");
    assert!(!is_staging_sibling(target, target));
    assert!(!is_staging_sibling(
        target,
        Path::new("/w/sub/.out.sarif.abc.tmp")
    ));
    assert!(!is_staging_sibling(target, Path::new("/w/.other.x.tmp")));
    assert!(!is_staging_sibling(target, Path::new("/w/.tmpabc")));
    assert!(is_staging_sibling(
        target,
        Path::new("/w/.out.sarif.abc.tmp")
    ));
}

#[test]
fn truncated_name_cuts_on_a_char_boundary() {
    let name = format!("a{}", "\u{e9}".repeat(150));
    let cut = truncated_name(Path::new(&name));
    assert_eq!(cut.len(), STAGING_NAME_MAX - 1);
    assert!(name.starts_with(&cut));
}

#[test]
fn a_path_without_a_file_name_is_not_a_staging_sibling() {
    assert!(!is_staging_sibling(Path::new("/w/out"), Path::new("/w/..")));
}

#[test]
fn remove_stale_staging_ignores_bare_and_missing_parents() {
    remove_stale_staging(Path::new("bare-name-without-parent"));
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-stale-missing-");
    remove_stale_staging(&scratch.path().join("missing").join("file"));
    scratch.close().expect("cleanup");
}

#[test]
fn a_very_long_file_name_still_writes() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-long-name-");
    let dir = scratch.path().to_path_buf();
    let target = dir.join("n".repeat(250));
    write_dx_file(&target, b"x").expect("write");
    assert_eq!(fs::read(&target).expect("read"), b"x");
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("list dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn copy_atomic_restages_a_read_only_source() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-ro-");
    let src = scratch.path().join("src.txt");
    fs::write(&src, b"payload\n").expect("write src");
    make_read_only(&src);
    let out = scratch.path().join("out");
    let dest = out.join("dest.txt");
    copy_atomic(&src, &dest).expect("first copy");
    copy_atomic(&src, &dest).expect("second copy");
    assert_eq!(fs::read(&dest).expect("read dest"), b"payload\n");
    #[cfg(unix)]
    assert_eq!(mode_of(&dest), 0o644);
    assert_eq!(names_in(&out), vec!["dest.txt".to_owned()]);
    scratch.close().expect("cleanup");
}

#[test]
#[cfg(unix)]
fn copy_atomic_keeps_exec_bit_as_0755() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-exec-");
    let src = scratch.path().join("tool");
    fs::write(&src, b"tool bytes\n").expect("write src");
    chmod(&src, 0o555);
    let dest = scratch.path().join("staged-tool");
    copy_atomic(&src, &dest).expect("first copy");
    copy_atomic(&src, &dest).expect("second copy");
    assert_eq!(fs::read(&dest).expect("read dest"), b"tool bytes\n");
    assert_eq!(mode_of(&dest), 0o755);
    scratch.close().expect("cleanup");
}

#[test]
fn copy_atomic_replaces_a_read_only_dest() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-dest-");
    let src = scratch.path().join("src.txt");
    fs::write(&src, b"new\n").expect("write src");
    let dest = scratch.path().join("dest.txt");
    fs::write(&dest, b"old\n").expect("write dest");
    make_read_only(&dest);
    copy_atomic(&src, &dest).expect("replace read-only dest");
    assert_eq!(fs::read(&dest).expect("read dest"), b"new\n");
    #[cfg(unix)]
    assert_eq!(mode_of(&dest), 0o644);
    scratch.close().expect("cleanup");
}

#[test]
fn copy_scratch_replaces_a_read_only_dest_and_keeps_the_exec_bit() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-scratch-");
    let src = scratch.path().join("tool");
    fs::write(&src, b"tool\n").expect("write src");
    #[cfg(unix)]
    chmod(&src, 0o555);
    let out = scratch.path().join("out");
    fs::create_dir_all(&out).expect("mkdir out");
    let dest = out.join("tool");
    fs::write(&dest, b"old\n").expect("write dest");
    make_read_only(&dest);
    copy_scratch(&src, &dest).expect("replace read-only dest");
    assert_eq!(fs::read(&dest).expect("read dest"), b"tool\n");
    #[cfg(unix)]
    assert_eq!(mode_of(&dest), 0o755);
    assert_eq!(names_in(&out), vec!["tool".to_owned()]);
    scratch.close().expect("cleanup");
}

#[test]
fn copy_atomic_missing_source_leaves_no_staging_file() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-missing-");
    let out = scratch.path().join("out");
    fs::create_dir_all(&out).expect("mkdir out");
    let err =
        copy_atomic(&scratch.path().join("absent"), &out.join("dest")).expect_err("missing source");
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    assert_eq!(names_in(&out), Vec::<String>::new());
    scratch.close().expect("cleanup");
}

#[test]
fn remove_stale_staging_keeps_fresh_and_unrelated_files() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-stale-");
    let dir = scratch.path();
    let target = dir.join("bazel");
    let old = dir.join(".bazel.abc.tmp");
    for name in [
        ".bazel.abc.tmp",
        ".bazel.fresh.tmp",
        ".other.abc.tmp",
        ".bashrc",
    ] {
        fs::write(dir.join(name), b"x").expect("write");
    }
    let long_ago = time::SystemTime::now() - Duration::from_hours(2);
    File::options()
        .write(true)
        .open(&old)
        .expect("open old")
        .set_modified(long_ago)
        .expect("age old");
    remove_stale_staging(&target);
    assert_eq!(
        names_in(dir),
        [".bashrc", ".bazel.fresh.tmp", ".other.abc.tmp"]
    );
    scratch.close().expect("cleanup");
}

#[test]
fn copy_errors_name_the_missing_source() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-copy-missing-");
    let missing = scratch.path().join("no-such-source.bin");
    let dest = scratch.path().join("dest.bin");
    for error in [
        copy_atomic(&missing, &dest).expect_err("missing source"),
        copy_scratch(&missing, &dest).expect_err("missing source"),
    ] {
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("no-such-source.bin"), "{error}");
    }
    scratch.close().expect("cleanup");
}

const WRITERS: [&str; 8] = [
    "write_dx_file",
    "write_scratch",
    "copy_atomic",
    "copy_scratch",
    "StagedFile::create",
    "write_dx_files",
    "write_user_file",
    "write_user_files",
];

fn write_failures(source: &Path, target: &Path) -> [io::Error; 8] {
    [
        write_dx_file(target, b"x"),
        write_scratch(target, b"x"),
        copy_atomic(source, target),
        copy_scratch(source, target),
        StagedFile::create(target).map(drop),
        write_dx_files(&[(target, b"x")]).map_err(|(_, error)| error),
        write_user_file(target, b"x"),
        write_user_files(&[(target, b"x")]).map_err(|(_, error)| error),
    ]
    .map(|outcome| outcome.expect_err("the write must fail"))
}

type WriteFailure = (&'static str, PathBuf, (io::ErrorKind, String));

#[cfg(unix)]
fn read_only_case(dir: &Path) -> Option<WriteFailure> {
    fs::create_dir_all(dir).expect("mkdir");
    chmod(dir, 0o500);
    dx_test_scratch::obey_permissions();
    Some((
        "read-only parent",
        dir.join("out.txt"),
        (
            io::ErrorKind::PermissionDenied,
            "Permission denied (os error 13)".to_owned(),
        ),
    ))
}

#[cfg(not(unix))]
fn read_only_case(_dir: &Path) -> Option<WriteFailure> {
    None
}

#[test]
fn write_failures_name_their_cause_without_the_staging_path() {
    let scratch = dx_test_scratch::tempdir("dx-atomic-fs-write-failures-");
    let source = scratch.path().join("source.txt");
    fs::write(&source, "copy me\n").expect("source");
    let blocker = scratch.path().join("blocker");
    fs::write(&blocker, "a file, not a directory\n").expect("blocker");
    let not_a_dir = (
        io::ErrorKind::NotADirectory,
        format!("{} is not a directory", blocker.display()),
    );
    let locked = scratch.path().join("locked");
    let cases: Vec<_> = [
        (
            "parent is a file",
            blocker.join("out.txt"),
            not_a_dir.clone(),
        ),
        (
            "ancestor is a file",
            blocker.join("sub").join("out.txt"),
            not_a_dir,
        ),
    ]
    .into_iter()
    .chain(read_only_case(&locked))
    .collect();
    let actual: Vec<(&str, &str, io::ErrorKind, String)> = cases
        .iter()
        .flat_map(|(case, target, _)| {
            WRITERS
                .into_iter()
                .zip(write_failures(&source, target))
                .map(|(writer, error)| (*case, writer, error.kind(), error.to_string()))
        })
        .collect();
    #[cfg(unix)]
    {
        if locked.exists() {
            chmod(&locked, 0o755);
            assert_eq!(dir_entries(&locked), Vec::<String>::new());
        }
    }
    let expected: Vec<(&str, &str, io::ErrorKind, String)> = cases
        .iter()
        .flat_map(|(case, _, (kind, message))| {
            WRITERS.map(|writer| (*case, writer, *kind, message.clone()))
        })
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(
        fs::read_to_string(&blocker).expect("blocker"),
        "a file, not a directory\n"
    );
    scratch.close().expect("cleanup");
}
