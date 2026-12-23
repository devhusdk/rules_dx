use crate::args::expand_arguments;

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn an_argument_file_stands_for_its_lines() {
    let dir = dx_test_scratch::tempdir("arguments");
    dx_test_scratch::write_file(dir.path(), "args", "--name\n\n@literal\n");
    let file = format!("@{}", dir.path().join("args").display());
    assert_eq!(
        expand_arguments(&argv(&["first", &file, "last"])),
        Ok(argv(&["first", "--name", "", "@literal", "last"]))
    );
}

#[test]
fn an_argument_file_that_cannot_be_read_is_named() {
    let dir = dx_test_scratch::tempdir("no-arguments");
    let absent = dir.path().join("absent").display().to_string();
    let message = expand_arguments(&argv(&[&format!("@{absent}")])).expect_err("absent");
    assert!(message.contains(&absent), "{message}");
}
