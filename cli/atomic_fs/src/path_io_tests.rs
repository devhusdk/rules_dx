use super::*;

#[test]
fn errors_keep_the_path_and_the_source() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let missing = dir.path().join("missing.txt");
    let error = read_to_string(&missing).expect_err("missing file");
    assert_eq!(error.path(), missing);
    assert!(
        matches!(error, PathIoError::Read { ref source, .. } if source.kind() == io::ErrorKind::NotFound)
    );
    assert!(error.to_string().starts_with("cannot read "), "{error}");
    assert!(error.to_string().contains("missing.txt"), "{error}");
    let list_error = read_dir(&missing).expect_err("missing dir");
    assert!(
        list_error.to_string().starts_with("cannot list "),
        "{list_error}"
    );
    let file = dir.path().join("file");
    write_scratch(&file, b"x").expect("write file");
    let create_error = create_dir_all(&file.join("sub")).expect_err("dir under a file");
    assert_eq!(create_error.path(), file.join("sub"));
    assert!(
        create_error.to_string().starts_with("cannot create "),
        "{create_error}"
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
