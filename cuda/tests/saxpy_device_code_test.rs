//! Checks the saxpy fixture carries device code for each architecture.

#[cfg(test)]
mod tests {
    use dx_testing_image::fatbin::{self, Entry, Kind};

    fn expected() -> Vec<Entry> {
        vec![
            Entry {
                arch: 89,
                kind: Kind::Ptx,
            },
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
    fn archive_holds_sass_for_each_sm_and_ptx_for_each_compute() {
        fatbin::assert_archives_hold(&expected(), &[".a", ".lib"]);
    }

    #[test]
    fn binary_holds_device_code_and_links_the_static_runtime() {
        let binary = fatbin::binary_with_device_code(&expected());
        let _needed = fatbin::static_runtime_needed(&binary, "binary");
    }
}
