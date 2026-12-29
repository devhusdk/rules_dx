#[test]
fn the_build_script_read_a_file_of_its_package() {
    assert_eq!(env!("ANSWER"), "42");
}
