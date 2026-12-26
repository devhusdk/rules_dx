use super::*;

#[test]
fn errors_name_the_path_and_the_cause() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let missing = dir.path().join("missing.txt");
    let file = dir.path().join("file");
    write_scratch(&file, b"x").expect("write file");
    let under_file = file.join("sub");
    let os_error = |result: io::Result<()>| result.expect_err("std refuses too").to_string();
    let failures = [
        read_to_string(&missing).map(drop),
        read_dir(&missing).map(drop),
        create_dir_all(&under_file),
        write_scratch(&under_file.join("out.txt"), b"x"),
    ]
    .map(|outcome| {
        let error = outcome.expect_err("the call must fail");
        (error.path().to_owned(), error.to_string())
    });
    assert_eq!(
        failures,
        [
            (
                missing.clone(),
                format!(
                    "cannot read {}: {}",
                    missing.display(),
                    os_error(fs::read_to_string(&missing).map(drop))
                ),
            ),
            (
                missing.clone(),
                format!(
                    "cannot list {}: {}",
                    missing.display(),
                    os_error(fs::read_dir(&missing).map(drop))
                ),
            ),
            (
                under_file.clone(),
                format!(
                    "cannot create {}: {}",
                    under_file.display(),
                    os_error(fs::create_dir_all(&under_file))
                ),
            ),
            (
                under_file.join("out.txt"),
                format!(
                    "cannot write {}: {} is not a directory",
                    under_file.join("out.txt").display(),
                    file.display()
                ),
            ),
        ]
    );
}

#[cfg(unix)]
fn deny_read(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("deny");
    fs::File::open(path).is_err()
}

#[cfg(not(unix))]
const fn deny_read(_path: &Path) -> bool {
    false
}

#[test]
fn only_an_absent_file_reads_as_none() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let at = |name: &str| dir.path().join(name);
    write_scratch(&at("text"), b"x").expect("write text");
    write_scratch(&at("latin1"), b"caf\xe9").expect("write latin1");
    write_scratch(&at("denied"), b"x").expect("write denied");
    create_dir_all(&at("dir")).expect("create dir");
    let cases = [
        ("text", Some(Some("x")), Some(Some(b"x".as_slice()))),
        ("missing", Some(None), Some(None)),
        ("text/below", Some(None), Some(None)),
        ("latin1", None, Some(Some(b"caf\xe9".as_slice()))),
        ("dir", None, None),
    ];
    let denied = deny_read(&at("denied")).then_some(("denied", None, None));
    for (name, text, bytes) in cases.into_iter().chain(denied) {
        let path = at(name);
        let named = |error: PathIoError| {
            assert_eq!(error.path(), path, "{name}");
            let shown = error.to_string();
            let start = format!("cannot read {}: ", path.display());
            assert!(shown.starts_with(&start), "{name}: {shown}");
            let source_kind = fs::read_to_string(&path)
                .expect_err("std refuses too")
                .kind();
            let converted = io::Error::from(error);
            assert_eq!(converted.kind(), source_kind, "{name}");
            assert_eq!(converted.to_string(), shown, "{name}");
        };
        let read_text = read_to_string_if_exists(&path).map_err(named).ok();
        assert_eq!(
            read_text,
            text.map(|found| found.map(str::to_owned)),
            "{name}"
        );
        let read_bytes = read_if_exists(&path).map_err(named).ok();
        assert_eq!(
            read_bytes,
            bytes.map(|found| found.map(<[u8]>::to_vec)),
            "{name}"
        );
    }
    for kind in [
        io::ErrorKind::PermissionDenied,
        io::ErrorKind::Interrupted,
        io::ErrorKind::Other,
    ] {
        let error = if_exists::<()>(Err(kind.into())).expect_err("not a missing file");
        assert_eq!(error.kind(), kind);
    }
}

#[test]
fn a_folder_in_the_place_of_a_file_counts_as_no_file() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let at = |name: &str| dir.path().join(name);
    write_scratch(&at("latin1"), b"caf\xe9").expect("write latin1");
    create_dir_all(&at("dir")).expect("create dir");
    for (name, want) in [
        ("latin1", Some(b"caf\xe9".to_vec())),
        ("missing", None),
        ("latin1/below", None),
        ("dir", None),
    ] {
        assert_eq!(read_file_if_exists(&at(name)).expect(name), want, "{name}");
    }
    if deny_read(&at("latin1")) {
        let error = read_file_if_exists(&at("latin1")).expect_err("denied");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
}

#[test]
fn a_read_error_says_what_to_do_when_the_reader_can_fix_it() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let latin1 = dir.path().join("latin1");
    write_scratch(&latin1, b"caf\xe9").expect("write latin1");
    for (kind, action) in [
        (
            io::ErrorKind::PermissionDenied,
            "; give your user permission to read it",
        ),
        (
            io::ErrorKind::IsADirectory,
            "; rename or remove the folder with this name",
        ),
        (io::ErrorKind::InvalidData, "; save it as UTF-8"),
        (io::ErrorKind::NotFound, ""),
        (io::ErrorKind::Interrupted, ""),
    ] {
        let bare = io::Error::from(kind);
        assert_eq!(read_reason(&latin1, &bare), format!("{bare}{action}"));
        let explained = io::Error::new(kind, "resolve the conflict first");
        assert_eq!(
            read_reason(&latin1, &explained),
            "resolve the conflict first"
        );
        assert_eq!(list_reason(&explained), "resolve the conflict first");
    }
    let shown = read_to_string(&latin1).expect_err("latin1").to_string();
    assert!(shown.ends_with("; save it as UTF-8"), "{shown}");
}

#[test]
fn a_folder_is_named_as_the_cause_only_when_a_file_was_wanted() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let denied = io::Error::from(io::ErrorKind::PermissionDenied);
    for error in [
        read(dir.path()).expect_err("a folder"),
        PathIoError::Read {
            path: dir.path().to_owned(),
            source: io::ErrorKind::PermissionDenied.into(),
        },
    ] {
        let shown = error.to_string();
        assert!(
            shown.ends_with("; rename or remove the folder with this name"),
            "{shown}"
        );
    }
    let unlisted = PathIoError::List {
        path: dir.path().to_owned(),
        source: io::ErrorKind::PermissionDenied.into(),
    };
    assert_eq!(
        unlisted.to_string(),
        format!(
            "cannot list {}: {denied}; give your user permission to read it",
            dir.path().display()
        )
    );
}

#[test]
fn write_then_read_round_trips_and_lists_sorted() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    write_scratch(&dir.path().join("b"), b"two").expect("write b");
    write_scratch(&dir.path().join("a"), b"one").expect("write a");
    assert_eq!(read(&dir.path().join("b")).expect("read"), b"two");
    let names: Vec<_> = read_dir(dir.path())
        .expect("list")
        .iter()
        .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
        .collect();
    assert_eq!(names, ["a", "b"]);
}
