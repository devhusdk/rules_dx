unsafe extern "C" {
    fn dx_read_stamp() -> i32;
}

#[test]
fn links_the_linkstamp_of_a_cc_dependency() {
    // SAFETY: the function takes no arguments and only returns a constant.
    assert_eq!(unsafe { dx_read_stamp() }, 42);
}
