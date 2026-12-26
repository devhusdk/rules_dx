#[cfg(test)]
mod tests {
    use dx_testing::contains_bytes;
    use std::{env, fs};

    const TABLE_AND_CODE: &[u8] = &[
        0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0x15, 0xff, 0xee, 0xdd, 0xcc, 0xbb, 0xaa,
        0x99, 0x40, 0x05, 0x80, 0x52, 0xc0, 0x03, 0x5f, 0xd6,
    ];
    const STUB: &[u8] = &[0xe0, 0x00, 0x80, 0x52, 0xc0, 0x03, 0x5f, 0xd6];
    const UNUSED_STUB: &[u8] = &[0x80, 0x46, 0x82, 0x52, 0xc0, 0x03, 0x5f, 0xd6];

    fn linked(variable: &str) -> Vec<u8> {
        fs::read(env::var_os(variable).unwrap()).unwrap()
    }

    #[test]
    fn a_table_stays_before_its_code_when_one_input_must_stay_whole() {
        let program = linked("ONE_WHOLE");
        assert!(contains_bytes(&program, STUB));
        assert!(contains_bytes(&program, TABLE_AND_CODE));
    }

    #[test]
    fn unused_code_is_stripped_when_every_input_can_be_split() {
        let program = linked("ALL_SPLIT");
        assert!(contains_bytes(&program, STUB));
        assert!(!contains_bytes(&program, UNUSED_STUB));
    }
}
