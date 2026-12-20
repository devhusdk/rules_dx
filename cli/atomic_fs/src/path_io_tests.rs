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
