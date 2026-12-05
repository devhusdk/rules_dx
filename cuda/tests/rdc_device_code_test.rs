//! Checks the rdc fixture is device-linked.

#[cfg(test)]
mod tests {
    use dx_testing_image::fatbin::{self, Entry, Kind};

    fn expected() -> Vec<Entry> {
        vec![
            Entry {
                arch: 89,
                kind: Kind::Elf,
            },
            Entry {
                arch: 120,
                kind: Kind::Elf,
            },
        ]
    }

    #[test]
    fn archives_hold_relocatable_sass_for_each_sm() {
        fatbin::assert_archives_hold(&expected(), &[".a", ".lib"]);
    }

    #[test]
    fn binary_is_device_linked() {
        let binary = fatbin::binary_with_device_code(&expected());
        assert!(
            cfg!(windows) || dx_testing::contains_bytes(&binary, b"__cudaRegisterLinkedBinary"),
            "binary has no device-link registration"
        );
    }
}
