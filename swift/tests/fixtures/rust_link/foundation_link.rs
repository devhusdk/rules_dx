unsafe extern "C" {
    safe fn swift_uuid_length_after_true() -> i32;
}

#[test]
fn foundation_starts_a_process_from_another_directory() {
    assert_eq!(swift_uuid_length_after_true(), 36);
}
