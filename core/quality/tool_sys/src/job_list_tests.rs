use crate::job_list::complete_len;

#[test]
fn a_list_is_cut_off_only_when_it_fills_the_buffer() {
    for (assigned, listed, want) in [
        (0usize, 0usize, Some(0usize)),
        (3, 3, Some(3)),
        (1, 0, Some(0)),
        (3, 2, Some(2)),
        (4, 4, Some(4)),
        (5, 4, None),
        (9, 4, None),
    ] {
        let header = (listed << 32i32) | assigned;
        assert_eq!(
            complete_len(header, 4),
            want,
            "{listed} listed of {assigned} assigned"
        );
    }
}
