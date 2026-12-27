#[test]
fn the_program_of_the_package_exists() {
    assert!(cargo_bin!().exists());
}
